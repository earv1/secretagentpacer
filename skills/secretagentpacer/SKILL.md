---
name: secretagentpacer
description: Diagnose, troubleshoot, validate, and configure SecretAgentPacer meters (missing/stale/broken meters, config.json edits, last-status.json inspection, pacer --diagnose, and safe credential setup on macOS Direct, Mac App Store Sandbox, Windows, and Linux).
---

# SecretAgentPacer Runbook

Use this skill whenever the user asks to troubleshoot missing or failing meters, set up a new meter, validate `config.json`, or diagnose SecretAgentPacer.

## 1. Inspect GUI State First

Always check what the **running GUI app** actually saw before assuming terminal behavior matches the GUI:

1. Read `last-status.json` right next to the active `config.json` (written automatically on every config load/reload and refresh).
2. Run built-in CLI diagnostics:
   ```bash
   pacer --diagnose          # Human-readable report
   pacer --diagnose-json     # Structured JSON report
   ```
   *(If `pacer` is not on `PATH` on macOS, use `/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer`.)*
3. If the user is troubleshooting without local shell access, ask them to click **Copy Troubleshooting Info** in the SecretAgentPacer menu bar / system tray dropdown and paste the secret-redacted bundle.

## 2. Locate the Active `config.json`

Check overrides first: `--config <path>` or `SECRETAGENTPACER_CONFIG`.

| Platform / Build | Active `config.json` (and sibling `last-status.json`) |
| --- | --- |
| **macOS (Direct / Homebrew / DMG)** | `~/.config/secretagentpacer/config.json` |
| **macOS (App Store Sandbox — default)** | `~/Library/Containers/com.earv1.SecretAgentPacer/Data/Library/Application Support/SecretAgentPacer/config.json` |
| **macOS (App Store Sandbox — custom)** | `<selected-folder>/config.json` (set via **Choose Config Folder…**) |
| **Windows** | `%APPDATA%\SecretAgentPacer\config.json` (falls back to `%USERPROFILE%\.config\secretagentpacer\config.json` if absent) |
| **Linux** | `~/.config/secretagentpacer/config.json` |

## 3. Validate & Test Live Fetch

```bash
pacer --validate-config                  # Schema + zero-secrets guard
pacer --sandbox-sim --validate-config    # Test Mac App Store sandbox rules
pacer --dump                             # Live fetch all enabled meters
```

## 4. Common Fixes

- **Missing meters**: Check top-level `"enabled": true`, meter `"enabled": true`, and `"demoMode": false` (Demo Mode hides real meters).
- **Parse / version errors**: Ensure valid JSON and `"version": 1`.
- **Zero-secrets rejection**: Move raw keys, `Authorization` headers, URL userinfo, or secret query params out of `config.json` into `auth.tokenFile` (`chmod 600`), `auth.env`, or `auth.keychainAccount`.
- **Mac App Store sandbox**: `command`, `claude`, and `codex` presets are blocked. Use `http`, `file` (within container or chosen folder), or `script` (plain filename in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/`).
- **GUI `PATH` mismatch**: GUI apps do not load shell profiles. Use absolute executable paths or set `PATH` inside scripts; ensure stdout is only valid `PacerPayload` JSON.
- **Stale/missing `file` meter**: Relative `source.path` resolves against `config.json`'s folder.
- **401 Unauthorized**: Have the user re-authenticate via the provider's official CLI.

## 5. Safety & Privacy Rules (Strict)

- **Never put raw secrets in `config.json`** and **never print/echo secret values** into chat or logs.
- **Never scrape browser cookies or Electron/desktop app credential databases.**
- **Never extract or read another tool's local credentials, OAuth tokens, or Keychain items.**
- **Prefer official provider CLIs** (where permitted by ToS). If a required CLI is not installed, **ask the user first** before installing anything.

## 6. Verify After Fixing

Always run both commands after any edit to confirm a clean fix:

```bash
pacer --validate-config && pacer --dump
```

Then confirm the running GUI app updates `last-status.json` cleanly (live reload requires no restart).

## Installing This Skill

Copy or symlink `skills/secretagentpacer/` into your agent's skills directory (e.g., `~/.claude/skills/secretagentpacer`, `~/.codex/skills/secretagentpacer`, `~/.pi/agent/skills/secretagentpacer`, or `.cursor/skills/secretagentpacer`).
