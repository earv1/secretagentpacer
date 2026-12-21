#!/usr/bin/env bash
# Example SecretAgentPacer collector script (works with both `command` and Mac App Store `script`).
# Prints a single PacerPayload JSON object to stdout.
set -euo pipefail

RESET_ISO="$(date -u -v+3d +"%Y-%m-%dT00:00:00Z" 2>/dev/null || date -u -d "+3 days" +"%Y-%m-%dT00:00:00Z")"

cat <<JSON
{
  "usedPercent": 38.4,
  "windowSeconds": 604800,
  "resetsAt": "${RESET_ISO}",
  "detail": "Example Collector",
  "source": "sample-script",
  "others": [
    { "label": "5h", "usedPercent": 14.0 }
  ]
}
JSON
