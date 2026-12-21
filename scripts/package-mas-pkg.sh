#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-0.1.0}"
BUILD_NUMBER="${BUILD_NUMBER:-1}"
APP_SIGN_IDENTITY="${APP_SIGN_IDENTITY:-}"
INSTALLER_SIGN_IDENTITY="${INSTALLER_SIGN_IDENTITY:-}"

BUILD_ARGS=(--mode appstore --universal --version "$VERSION" --build-number "$BUILD_NUMBER")
if [[ -n "$APP_SIGN_IDENTITY" ]]; then
  BUILD_ARGS+=(--sign-identity "$APP_SIGN_IDENTITY")
fi

"$ROOT/scripts/build-app.sh" "${BUILD_ARGS[@]}"

APP_BUNDLE="$ROOT/build/appstore/SecretAgentPacer.app"
DIST_DIR="$ROOT/dist"
PKG_PATH="$DIST_DIR/SecretAgentPacer-${VERSION}-MAS.pkg"
mkdir -p "$DIST_DIR"
rm -f "$PKG_PATH"

if [[ -z "$INSTALLER_SIGN_IDENTITY" ]]; then
  INSTALLER_SIGN_IDENTITY="$(security find-identity -v -p basic 2>/dev/null | awk -F'"' '/3rd Party Mac Developer Installer:|Mac Installer Distribution:/ {print $2; exit}' || true)"
fi

if [[ -n "$INSTALLER_SIGN_IDENTITY" ]]; then
  productbuild \
    --component "$APP_BUNDLE" /Applications \
    --sign "$INSTALLER_SIGN_IDENTITY" \
    "$PKG_PATH"
  echo "Signed Mac App Store installer package: $PKG_PATH"
else
  echo "No Mac Installer Distribution certificate found; creating unsigned pkg for local verification."
  productbuild \
    --component "$APP_BUNDLE" /Applications \
    "$PKG_PATH"
  echo "Created unsigned package: $PKG_PATH"
fi
