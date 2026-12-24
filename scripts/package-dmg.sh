#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-0.2.0}"
BUILD_NUMBER="${BUILD_NUMBER:-8}"
UNIVERSAL="${UNIVERSAL:-false}"
SIGN_IDENTITY="${SIGN_IDENTITY:-}"
CLOUD_SIGN_TEAM_ID="${CLOUD_SIGN_TEAM_ID:-}"
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
ASC_API_KEY_CONFIG="${ASC_API_KEY_CONFIG:-}"
NOTARY_KEY="${NOTARY_KEY:-}"
NOTARY_KEY_ID="${NOTARY_KEY_ID:-}"
NOTARY_ISSUER="${NOTARY_ISSUER:-}"

BUILD_ARGS=(--mode direct --version "$VERSION" --build-number "$BUILD_NUMBER")
if [[ "$UNIVERSAL" == "true" ]]; then
  BUILD_ARGS+=(--universal)
fi
if [[ -n "$SIGN_IDENTITY" ]]; then
  BUILD_ARGS+=(--sign-identity "$SIGN_IDENTITY")
fi
if [[ -n "$CLOUD_SIGN_TEAM_ID" ]]; then
  BUILD_ARGS+=(--team-id "$CLOUD_SIGN_TEAM_ID")
fi

"$ROOT/scripts/build-app.sh" "${BUILD_ARGS[@]}"

APP_BUNDLE="$ROOT/build/direct/SecretAgentPacer.app"
DIST_DIR="$ROOT/dist"
STAGE_DIR="$ROOT/build/dmg-stage"
DMG_PATH="$DIST_DIR/SecretAgentPacer-${VERSION}.dmg"

rm -rf "$STAGE_DIR" "$DMG_PATH"
mkdir -p "$STAGE_DIR" "$DIST_DIR"

cp -R "$APP_BUNDLE" "$STAGE_DIR/"
ln -s /Applications "$STAGE_DIR/Applications"

hdiutil create \
  -volname "SecretAgentPacer ${VERSION}" \
  -srcfolder "$STAGE_DIR" \
  -ov \
  -format UDZO \
  "$DMG_PATH"

rm -rf "$STAGE_DIR"

if [[ -n "$SIGN_IDENTITY" && "$SIGN_IDENTITY" == *"Developer ID Application"* ]]; then
  codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DMG_PATH"
fi

if [[ -n "$ASC_API_KEY_CONFIG" && -f "$ASC_API_KEY_CONFIG" ]]; then
  eval "$(python3 - "$ASC_API_KEY_CONFIG" <<'PYEOF'
import json, os, shlex, sys
d = json.load(open(sys.argv[1]))
kid = str(d.get("key_id") or "").strip()
iss = str(d.get("issuer_id") or "").strip()
kp = os.path.expanduser(str(d.get("key_path") or "").strip())
print(f"NOTARY_KEY_ID={shlex.quote(kid)}")
print(f"NOTARY_ISSUER={shlex.quote(iss)}")
print(f"NOTARY_KEY={shlex.quote(kp)}")
PYEOF
  )"
fi

if [[ -n "$NOTARY_PROFILE" ]]; then
  echo "Submitting DMG for Apple notarization (profile: $NOTARY_PROFILE)..."
  xcrun notarytool submit "$DMG_PATH" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$DMG_PATH"
  xcrun stapler validate "$DMG_PATH"
elif [[ -n "$NOTARY_KEY" && -n "$NOTARY_KEY_ID" && -n "$NOTARY_ISSUER" ]]; then
  echo "Submitting DMG for Apple notarization (ASC API key: $NOTARY_KEY_ID)..."
  xcrun notarytool submit "$DMG_PATH" \
    --key "$NOTARY_KEY" \
    --key-id "$NOTARY_KEY_ID" \
    --issuer "$NOTARY_ISSUER" \
    --wait
  xcrun stapler staple "$DMG_PATH"
  xcrun stapler validate "$DMG_PATH"
fi

(cd "$DIST_DIR" && shasum -a 256 "$(basename "$DMG_PATH")") | tee "${DMG_PATH}.sha256"
echo "Packaged DMG: $DMG_PATH"
