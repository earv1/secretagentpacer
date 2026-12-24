#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE="direct"      # direct | appstore
UNIVERSAL="false"
VERSION="${VERSION:-0.2.0}"
BUILD_NUMBER="${BUILD_NUMBER:-8}"
SIGN_IDENTITY="${SIGN_IDENTITY:-}"
PROVISIONING_PROFILE="${PROVISIONING_PROFILE:-}"
CLOUD_SIGN_TEAM_ID="${CLOUD_SIGN_TEAM_ID:-}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --mode) MODE="$2"; shift 2 ;;
    --universal) UNIVERSAL="true"; shift ;;
    --version) VERSION="$2"; shift 2 ;;
    --build-number) BUILD_NUMBER="$2"; shift 2 ;;
    --sign-identity) SIGN_IDENTITY="$2"; shift 2 ;;
    --provisioning-profile) PROVISIONING_PROFILE="$2"; shift 2 ;;
    --team-id) CLOUD_SIGN_TEAM_ID="$2"; shift 2 ;;
    *) echo "Unknown arg: $1" >&2; exit 2 ;;
  esac
done

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

ICON_FILE="$ROOT/Sources/SecretAgentPacer/Resources/AppIcon.icns"
if [[ ! -f "$ICON_FILE" ]]; then
  swift "$ROOT/scripts/generate-icon.swift" "$ROOT/Sources/SecretAgentPacer/Resources"
fi

BUILD_DIR="$ROOT/build/$MODE"
APP_BUNDLE="$BUILD_DIR/SecretAgentPacer.app"
rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

if [[ "$UNIVERSAL" == "true" ]]; then
  "$ROOT/scripts/build-rust-macos.sh" --universal
  echo "Building universal binary (arm64 + x86_64)..."
  swift build --package-path "$ROOT" -c release --arch arm64 --arch x86_64
  BIN_DIR="$(swift build --package-path "$ROOT" -c release --arch arm64 --arch x86_64 --show-bin-path)"
  BIN="$BIN_DIR/SecretAgentPacer"
else
  "$ROOT/scripts/build-rust-macos.sh" --host-only
  echo "Building release binary..."
  swift build --package-path "$ROOT" -c release
  BIN_DIR="$(swift build --package-path "$ROOT" -c release --show-bin-path)"
  BIN="$BIN_DIR/SecretAgentPacer"
fi

cp "$BIN" "$APP_BUNDLE/Contents/MacOS/SecretAgentPacer"
cp "$ICON_FILE" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"
cp "$ROOT/Sources/SecretAgentPacer/Resources/Info.plist" "$APP_BUNDLE/Contents/Info.plist"

PLIST="$APP_BUNDLE/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$PLIST"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $BUILD_NUMBER" "$PLIST"

# Populate Xcode/SDK build metadata keys required by Mac App Store validation and helpful for direct builds.
set_plist_str() {
  local key="$1"
  local val="$2"
  if [[ -n "$val" ]]; then
    /usr/libexec/PlistBuddy -c "Set :$key $val" "$PLIST" 2>/dev/null \
      || /usr/libexec/PlistBuddy -c "Add :$key string $val" "$PLIST"
  fi
}

if [[ "$MODE" == "appstore" ]]; then
  SDK_VER="$(xcrun --show-sdk-version --sdk macosx 2>/dev/null || true)"
  SDK_BUILD="$(xcrun --show-sdk-build-version --sdk macosx 2>/dev/null || true)"
  OS_BUILD="$(sw_vers -buildVersion 2>/dev/null || true)"
  XCODE_APP="$(cd "${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}/../.." && pwd)"
  XCODE_SHORT_VER="$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$XCODE_APP/Contents/version.plist" 2>/dev/null || true)"
  DT_XCODE="$(python3 - "$XCODE_SHORT_VER" <<'PYEOF'
import sys
v = (sys.argv[1] if len(sys.argv) > 1 else "").strip()
parts = [int(p) for p in v.split(".") if p.isdigit()]
if len(parts) >= 2:
    major, minor = parts[0], parts[1]
    patch = parts[2] if len(parts) >= 3 else 0
    print(f"{major:02d}{minor}{patch}")
PYEOF
  )"
  if [[ -z "$DT_XCODE" ]]; then
    DT_XCODE="$(defaults read "$XCODE_APP/Contents/Info.plist" DTXcode 2>/dev/null || true)"
  fi
  DT_XCODE_BUILD="$(/usr/libexec/PlistBuddy -c "Print :ProductBuildVersion" "$XCODE_APP/Contents/version.plist" 2>/dev/null || true)"
  if [[ -z "$DT_XCODE_BUILD" ]]; then
    DT_XCODE_BUILD="$(defaults read "$XCODE_APP/Contents/Info.plist" DTXcodeBuild 2>/dev/null || true)"
  fi

  set_plist_str "DTPlatformName" "macosx"
  set_plist_str "DTPlatformVersion" "$SDK_VER"
  set_plist_str "DTPlatformBuild" "$SDK_BUILD"
  set_plist_str "DTSDKName" "macosx${SDK_VER}"
  set_plist_str "DTSDKBuild" "$SDK_BUILD"
  set_plist_str "DTXcode" "$DT_XCODE"
  set_plist_str "DTXcodeBuild" "$DT_XCODE_BUILD"
  set_plist_str "BuildMachineOSBuild" "$OS_BUILD"
  set_plist_str "DTCompiler" "com.apple.compilers.llvm.clang.1_0"
  /usr/libexec/PlistBuddy -c "Delete :CFBundleSupportedPlatforms" "$PLIST" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c "Add :CFBundleSupportedPlatforms array" "$PLIST"
  /usr/libexec/PlistBuddy -c "Add :CFBundleSupportedPlatforms:0 string MacOSX" "$PLIST"
fi

ENTITLEMENTS="$ROOT/Sources/SecretAgentPacer/Entitlements/Direct.entitlements"
TEMP_ENTITLEMENTS=""
cleanup() {
  if [[ -n "$TEMP_ENTITLEMENTS" ]]; then
    rm -f "$TEMP_ENTITLEMENTS"
  fi
}
trap cleanup EXIT

SIGN_OPTS=(--force --deep --entitlements "$ENTITLEMENTS")
if [[ "$MODE" == "appstore" ]]; then
  ENTITLEMENTS="$ROOT/Sources/SecretAgentPacer/Entitlements/AppStore.entitlements"
  if [[ -z "$PROVISIONING_PROFILE" && -f "$HOME/.config/secretagentpacer/provisioning/SecretAgentPacer_Mac_App_Store.provisionprofile" ]]; then
    PROVISIONING_PROFILE="$HOME/.config/secretagentpacer/provisioning/SecretAgentPacer_Mac_App_Store.provisionprofile"
  fi
  if [[ -n "$PROVISIONING_PROFILE" && -f "$PROVISIONING_PROFILE" ]]; then
    echo "Embedding Mac App Store provisioning profile: $PROVISIONING_PROFILE"
    cp "$PROVISIONING_PROFILE" "$APP_BUNDLE/Contents/embedded.provisionprofile"
    chmod 644 "$APP_BUNDLE/Contents/embedded.provisionprofile"
    TEMP_ENTITLEMENTS="$(mktemp /tmp/sap-entitlements-XXXXXX.plist)"
    python3 - "$ENTITLEMENTS" "$PROVISIONING_PROFILE" "$TEMP_ENTITLEMENTS" <<'PYEOF'
import plistlib, subprocess, sys
base_path, prof_path, out_path = sys.argv[1:4]
with open(base_path, "rb") as f:
    ent = plistlib.load(f)
cms = subprocess.check_output(["security", "cms", "-D", "-i", prof_path])
prof = plistlib.loads(cms)
prof_ent = prof.get("Entitlements", {})
for key in ("com.apple.application-identifier", "com.apple.developer.team-identifier"):
    if key in prof_ent:
        ent[key] = prof_ent[key]
with open(out_path, "wb") as f:
    plistlib.dump(ent, f)
PYEOF
    ENTITLEMENTS="$TEMP_ENTITLEMENTS"
  fi
  SIGN_OPTS=(--force --deep --timestamp --entitlements "$ENTITLEMENTS")
fi

cloud_sign_developer_id() {
  local team_id="$1"
  local tmp_dir
  tmp_dir="$(mktemp -d /tmp/sap-cloudsign-XXXXXX)"
  local archive="$tmp_dir/SecretAgentPacer.xcarchive"
  local export_dir="$tmp_dir/export"
  local export_plist="$tmp_dir/ExportOptions.plist"
  mkdir -p "$archive/Products/Applications"
  cp -R "$APP_BUNDLE" "$archive/Products/Applications/SecretAgentPacer.app"
  # Ensure inner bundle is pre-signed with hardened runtime & Direct.entitlements before archive export
  codesign --force --deep --options runtime --entitlements "$ENTITLEMENTS" --sign - "$archive/Products/Applications/SecretAgentPacer.app"

  cat > "$archive/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>ApplicationProperties</key>
  <dict>
    <key>ApplicationPath</key><string>Applications/SecretAgentPacer.app</string>
    <key>CFBundleIdentifier</key><string>com.earv1.SecretAgentPacer</string>
    <key>CFBundleShortVersionString</key><string>${VERSION}</string>
    <key>CFBundleVersion</key><string>${BUILD_NUMBER}</string>
    <key>SigningIdentity</key><string>-</string>
    <key>Team</key><string>${team_id}</string>
  </dict>
  <key>ArchiveVersion</key><integer>2</integer>
  <key>Name</key><string>SecretAgentPacer</string>
  <key>SchemeName</key><string>SecretAgentPacer</string>
</dict>
</plist>
EOF

  cat > "$export_plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>developer-id</string>
  <key>teamID</key><string>${team_id}</string>
  <key>signingStyle</key><string>automatic</string>
</dict>
</plist>
EOF

  echo "Cloud-signing ($MODE) with Xcode Developer ID (team: $team_id)..."
  local attempt ok=0
  for attempt in 1 2 3; do
    rm -rf "$export_dir"
    if xcodebuild -exportArchive \
      -archivePath "$archive" \
      -exportPath "$export_dir" \
      -exportOptionsPlist "$export_plist" \
      -allowProvisioningUpdates; then
      ok=1
      break
    fi
    echo "Cloud signing attempt $attempt failed; retrying..." >&2
    sleep 2
  done

  if [[ "$ok" != "1" || ! -d "$export_dir/SecretAgentPacer.app" ]]; then
    rm -rf "$tmp_dir"
    echo "Cloud Developer ID signing failed." >&2
    exit 1
  fi

  rm -rf "$APP_BUNDLE"
  cp -R "$export_dir/SecretAgentPacer.app" "$APP_BUNDLE"
  rm -rf "$tmp_dir"
}

# Ensure every file inside the bundle is world-readable so productbuild/App Store validation
# never rejects the installer package with ITMS-90255 (root-only readable files).
chmod -R a+rX "$APP_BUNDLE"

if [[ -n "$SIGN_IDENTITY" ]]; then
  if [[ "$SIGN_IDENTITY" == *"Developer ID Application"* ]]; then
    SIGN_OPTS+=(--options runtime --timestamp)
  fi
  echo "Signing ($MODE) with identity: $SIGN_IDENTITY"
  codesign "${SIGN_OPTS[@]}" --sign "$SIGN_IDENTITY" "$APP_BUNDLE"
else
  AUTO_ID=""
  if [[ "$MODE" == "direct" ]]; then
    AUTO_ID="$(security find-identity -v -p codesigning 2>/dev/null | awk -F'"' '/Developer ID Application:/ {print $2; exit}' || true)"
  elif [[ "$MODE" == "appstore" ]]; then
    AUTO_ID="$(security find-identity -v -p codesigning 2>/dev/null | awk -F'"' '/Apple Distribution:|3rd Party Mac Developer Application:/ {print $2; exit}' || true)"
  fi
  if [[ -n "$AUTO_ID" ]]; then
    if [[ "$AUTO_ID" == *"Developer ID Application"* ]]; then
      SIGN_OPTS+=(--options runtime --timestamp)
    fi
    echo "Signing ($MODE) with auto-detected identity: $AUTO_ID"
    codesign "${SIGN_OPTS[@]}" --sign "$AUTO_ID" "$APP_BUNDLE"
  elif [[ "$MODE" == "direct" && -n "$CLOUD_SIGN_TEAM_ID" ]]; then
    cloud_sign_developer_id "$CLOUD_SIGN_TEAM_ID"
  else
    echo "Signing ($MODE) ad-hoc (no Distribution/Developer ID cert found in Keychain)"
    codesign "${SIGN_OPTS[@]}" --sign - "$APP_BUNDLE"
  fi
fi

codesign --verify --deep --strict "$APP_BUNDLE"
echo "Built: $APP_BUNDLE"
