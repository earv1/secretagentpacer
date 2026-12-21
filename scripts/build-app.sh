#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE="direct"      # direct | appstore
UNIVERSAL="false"
VERSION="${VERSION:-0.1.0}"
BUILD_NUMBER="${BUILD_NUMBER:-1}"
SIGN_IDENTITY="${SIGN_IDENTITY:-}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --mode) MODE="$2"; shift 2 ;;
    --universal) UNIVERSAL="true"; shift ;;
    --version) VERSION="$2"; shift 2 ;;
    --build-number) BUILD_NUMBER="$2"; shift 2 ;;
    --sign-identity) SIGN_IDENTITY="$2"; shift 2 ;;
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
  echo "Building universal binary (arm64 + x86_64)..."
  swift build --package-path "$ROOT" -c release --arch arm64 --arch x86_64
  BIN_DIR="$(swift build --package-path "$ROOT" -c release --arch arm64 --arch x86_64 --show-bin-path)"
  BIN="$BIN_DIR/SecretAgentPacer"
else
  echo "Building release binary..."
  swift build --package-path "$ROOT" -c release
  BIN_DIR="$(swift build --package-path "$ROOT" -c release --show-bin-path)"
  BIN="$BIN_DIR/SecretAgentPacer"
fi

cp "$BIN" "$APP_BUNDLE/Contents/MacOS/SecretAgentPacer"
cp "$ICON_FILE" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"
cp "$ROOT/Sources/SecretAgentPacer/Resources/Info.plist" "$APP_BUNDLE/Contents/Info.plist"

/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$APP_BUNDLE/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $BUILD_NUMBER" "$APP_BUNDLE/Contents/Info.plist"

ENTITLEMENTS="$ROOT/Sources/SecretAgentPacer/Entitlements/Direct.entitlements"
SIGN_OPTS=(--force --deep --entitlements "$ENTITLEMENTS")
if [[ "$MODE" == "appstore" ]]; then
  ENTITLEMENTS="$ROOT/Sources/SecretAgentPacer/Entitlements/AppStore.entitlements"
  SIGN_OPTS=(--force --deep --entitlements "$ENTITLEMENTS")
fi

if [[ -n "$SIGN_IDENTITY" ]]; then
  if [[ "$SIGN_IDENTITY" == *"Developer ID Application"* ]]; then
    SIGN_OPTS+=(--options runtime --timestamp)
  fi
  echo "Signing ($MODE) with identity: $SIGN_IDENTITY"
  codesign "${SIGN_OPTS[@]}" --sign "$SIGN_IDENTITY" "$APP_BUNDLE"
else
  # Auto-detect Developer ID Application for direct mode if present, else ad-hoc sign.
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
  else
    echo "Signing ($MODE) ad-hoc (no Distribution/Developer ID cert found in Keychain)"
    codesign "${SIGN_OPTS[@]}" --sign - "$APP_BUNDLE"
  fi
fi

codesign --verify --deep --strict "$APP_BUNDLE"
echo "Built: $APP_BUNDLE"
