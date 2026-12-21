#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-0.1.0}"
UNIVERSAL="${UNIVERSAL:-false}"
SIGN_IDENTITY="${SIGN_IDENTITY:-}"
NOTARY_PROFILE="${NOTARY_PROFILE:-}"

BUILD_ARGS=(--mode direct --version "$VERSION")
if [[ "$UNIVERSAL" == "true" ]]; then
  BUILD_ARGS+=(--universal)
fi
if [[ -n "$SIGN_IDENTITY" ]]; then
  BUILD_ARGS+=(--sign-identity "$SIGN_IDENTITY")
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

if [[ -n "$NOTARY_PROFILE" ]]; then
  echo "Submitting DMG for Apple notarization (profile: $NOTARY_PROFILE)..."
  xcrun notarytool submit "$DMG_PATH" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$DMG_PATH"
  xcrun stapler validate "$DMG_PATH"
fi

(cd "$DIST_DIR" && shasum -a 256 "$(basename "$DMG_PATH")") | tee "${DMG_PATH}.sha256"
echo "Packaged DMG: $DMG_PATH"
