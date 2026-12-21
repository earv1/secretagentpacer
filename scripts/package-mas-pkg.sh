#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-0.1.2}"
BUILD_NUMBER="${BUILD_NUMBER:-4}"
APP_SIGN_IDENTITY="${APP_SIGN_IDENTITY:-}"
INSTALLER_SIGN_IDENTITY="${INSTALLER_SIGN_IDENTITY:-}"
PROVISIONING_PROFILE="${PROVISIONING_PROFILE:-}"
ASC_API_KEY_CONFIG="${ASC_API_KEY_CONFIG:-}"
VALIDATE_WITH_ALTOOL="${VALIDATE_WITH_ALTOOL:-false}"
UPLOAD_WITH_ALTOOL="${UPLOAD_WITH_ALTOOL:-false}"

BUILD_ARGS=(--mode appstore --universal --version "$VERSION" --build-number "$BUILD_NUMBER")
if [[ -n "$APP_SIGN_IDENTITY" ]]; then
  BUILD_ARGS+=(--sign-identity "$APP_SIGN_IDENTITY")
fi
if [[ -n "$PROVISIONING_PROFILE" ]]; then
  BUILD_ARGS+=(--provisioning-profile "$PROVISIONING_PROFILE")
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
  pkgutil --check-signature "$PKG_PATH"
  echo "Signed Mac App Store installer package: $PKG_PATH"
else
  echo "No Mac Installer Distribution certificate found; creating unsigned pkg for local verification."
  productbuild \
    --component "$APP_BUNDLE" /Applications \
    "$PKG_PATH"
  echo "Created unsigned package: $PKG_PATH"
fi

if [[ "$VALIDATE_WITH_ALTOOL" == "true" || "$UPLOAD_WITH_ALTOOL" == "true" ]]; then
  if [[ -z "$ASC_API_KEY_CONFIG" || ! -f "$ASC_API_KEY_CONFIG" ]]; then
    echo "ASC_API_KEY_CONFIG is required for altool validation/upload." >&2
    exit 1
  fi
  eval "$(python3 - "$ASC_API_KEY_CONFIG" <<'PYEOF'
import json, os, shlex, sys
d = json.load(open(sys.argv[1]))
kid = str(d.get("key_id") or "").strip()
iss = str(d.get("issuer_id") or "").strip()
kp = os.path.expanduser(str(d.get("key_path") or "").strip())
print(f"ALTOOL_KEY_ID={shlex.quote(kid)}")
print(f"ALTOOL_ISSUER={shlex.quote(iss)}")
print(f"ALTOOL_KEY_PATH={shlex.quote(kp)}")
PYEOF
  )"
  if [[ "$VALIDATE_WITH_ALTOOL" == "true" ]]; then
    echo "Validating MAS package with xcrun altool..."
    xcrun altool --validate-app -f "$PKG_PATH" -t macos \
      --apiKey "$ALTOOL_KEY_ID" --apiIssuer "$ALTOOL_ISSUER" --p8-file-path "$ALTOOL_KEY_PATH"
  fi
  if [[ "$UPLOAD_WITH_ALTOOL" == "true" ]]; then
    echo "Uploading MAS package to App Store Connect via xcrun altool..."
    xcrun altool --upload-app -f "$PKG_PATH" -t macos \
      --apiKey "$ALTOOL_KEY_ID" --apiIssuer "$ALTOOL_ISSUER" --p8-file-path "$ALTOOL_KEY_PATH"
  fi
fi
