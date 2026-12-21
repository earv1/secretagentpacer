# Privacy Policy — SecretAgentPacer

**Effective Date:** December 21, 2026  
**Publisher:** earv1  
**Contact / Support:** https://github.com/earv1/secretagentpacer/issues

## Summary

**SecretAgentPacer does not collect, sell, transmit, or share any personal data, analytics, telemetry, or usage statistics.**

## Data Handled Locally on Your Mac

- **Configuration & History:** Your meter definitions (`config.json`) and local quota history (`history.json`) are stored solely on your Mac (inside your app sandbox container or `~/.config/secretagentpacer` in direct builds).
- **Credentials:** SecretAgentPacer rejects inline secrets inside `config.json`. Any credentials you choose to configure are read locally from your macOS Keychain, user-selected token files, or environment variables solely to authenticate requests to the endpoints you configure.
- **Network Requests:** SecretAgentPacer only connects to endpoints explicitly configured by you (such as your own HTTP JSON endpoints or Grafana instance). In Demo Mode, no external network requests are made at all.
- **No Tracking or Third-Party SDKs:** SecretAgentPacer contains no advertising SDKs, crash reporters, analytics trackers, or third-party data processors.

## Changes to This Policy

Updates to this privacy policy will be published in this repository at `docs/PRIVACY.md`.
