#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
INSTALL_DIR="${INSTALL_DIR:-/Applications}"

if [[ ! -w "$INSTALL_DIR" ]]; then
  INSTALL_DIR="$HOME/Applications"
  mkdir -p "$INSTALL_DIR"
fi

"$ROOT/scripts/build-app.sh" --mode direct

APP_SRC="$ROOT/build/direct/SecretAgentPacer.app"
APP_DST="$INSTALL_DIR/SecretAgentPacer.app"

pkill -x SecretAgentPacer 2>/dev/null || true
rm -rf "$APP_DST"
cp -R "$APP_SRC" "$APP_DST"

echo "Installed: $APP_DST"
open "$APP_DST"
