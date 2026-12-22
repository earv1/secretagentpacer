# Troubleshooting SecretAgentPacer

This guide is designed for both **humans** and **AI assistants** (web-browser chats and local coding agents) to diagnose missing, stale, or failing meters quickly and safely.

---

## Fastest Way to Get Help from Any AI (Including Web Browsers)

If you are asking an AI in a web browser (**claude.ai**, **chatgpt.com**, **Gemini**, etc.) or pasting context into a local agent:

1. Click the **SecretAgentPacer** icon in your macOS menu bar or Windows system tray.
2. Click **Copy Troubleshooting Info**.
3. Paste the copied bundle into your AI chat.

**Copy Troubleshooting Info** automatically creates a **secret-redacted diagnostic bundle** containing:
- App version, OS, and build mode (**Direct** vs **Mac App Store Sandbox**)
- Active `config.json` path (and whether it exists/loads)
- Any JSON parse, schema validation, or zero-secrets guard errors
- A redacted copy of `config.json`
- Per-meter status, last observation time, and error messages

No raw API keys, tokens, cookies, or Keychain values are ever included.

---

## For Local Coding Agents (Claude Code, Codex, `pi`, Cursor, etc.)

1. **Read `last-status.json` first** — located in the same folder as the active `config.json`. SecretAgentPacer automatically writes `last-status.json` on every config load/reload and meter refresh. Because it is written by the **running GUI app itself**, it captures issues that a terminal shell might not reproduce (such as a minimal GUI `PATH`, App Sandbox restrictions, or a stale config reload).
2. **Run the built-in CLI diagnostics**:
   ```bash
   pacer --diagnose              # Human-readable diagnostic summary
   pacer --diagnose-json         # Machine-readable JSON diagnostic report
   pacer --validate-config       # Validate JSON syntax, schema, and zero-secrets policy
   pacer --dump                  # Fetch all enabled meters live and print pace/projections
   ```
   - To test Mac App Store sandbox rules on a Direct build, add `--sandbox-sim`:
     ```bash
     pacer --sandbox-sim --validate-config
     ```
   - On macOS without Homebrew's `pacer` symlink on `PATH`, invoke `/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer` with the same flags.

---

## Where `config.json` and `last-status.json` Live

`last-status.json` is always written next to the active `config.json`.

| Platform / Build | Active `config.json` Path |
| --- | --- |
| **macOS (Direct / Homebrew / DMG)** | `~/.config/secretagentpacer/config.json` |
| **macOS (App Store Sandbox — default)** | `~/Library/Containers/com.earv1.SecretAgentPacer/Data/Library/Application Support/SecretAgentPacer/config.json` |
| **macOS (App Store Sandbox — custom folder)** | `<selected-folder>/config.json` (set via **Choose Config Folder…** in the menu) |
| **Windows** | `%APPDATA%\SecretAgentPacer\config.json` *(falls back to `%USERPROFILE%\.config\secretagentpacer\config.json` if the `%APPDATA%` file does not exist yet)* |
| **Linux** | `~/.config/secretagentpacer/config.json` |

**Overrides (all platforms):**
- CLI flag: `--config /path/to/config.json`
- Environment variable: `SECRETAGENTPACER_CONFIG=/path/to/config.json`

---

## Common "Why Isn't My Meter Showing Up?" Causes & Fixes

### 1. Widget or Meter Is Disabled (`"enabled": false`)
- **Symptom**: No bars appear in the menu bar/tray, or one specific meter is missing.
- **Fix**: Check top-level `"enabled": true` and each meter's `"enabled": true` in `config.json` (or toggle it in the app menu).

### 2. Demo Mode Is Turned On (`"demoMode": true`)
- **Symptom**: You only see the built-in `(Demo)` meters instead of your real configured meters.
- **Fix**: Turn off **Demo Mode** in the **Meters** submenu, or set `"demoMode": false` in `config.json`.

### 3. Invalid JSON Syntax or Unsupported Config `version`
- **Symptom**: App falls back to an error state or ignores recent edits.
- **Fix**: Check `last-status.json` or run `pacer --validate-config`. Ensure valid JSON (no trailing commas or comments) and top-level `"version": 1`.

### 4. Zero-Secrets Guard Rejection
- **Symptom**: Config load fails with `Config must not contain raw API keys, tokens, or secrets`.
- **Cause**: SecretAgentPacer strictly rejects raw API keys/tokens, `Authorization`/auth headers, URL userinfo (`https://user:pass@...`), or secret query parameters (`?api_key=...`, `?token=...`) inside `config.json`.
- **Fix**: Move the credential out of `config.json` and reference it via `source.auth`:
  - `auth.tokenFile`: path to a `chmod 600` file containing only the raw secret (recommended for Mac App Store builds inside your chosen config folder)
  - `auth.env`: name of an environment variable holding the secret (Direct build)
  - `auth.keychainAccount`: account name in macOS Keychain (`com.earv1.SecretAgentPacer`) or Windows Credential Manager (`SecretAgentPacer/<account>`)

### 5. Mac App Store Sandbox Restrictions
- **Symptom**: `command`, `claude`, or `codex` meters fail validation in the Mac App Store build.
- **Cause**: Apple's App Sandbox prohibits spawning arbitrary external CLIs or reading outside authorized folders.
- **Fix**: In Mac App Store builds, use:
  - `http` (HTTPS JSON endpoints with optional `extract` JSONPath mapping)
  - `file` (JSON feed inside the app container or a folder authorized via **Choose Config Folder…**)
  - `script` (executable placed in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/`, executed via `NSUserUnixTask`; `source.script` must be a plain filename with no path separators)
  - Or switch to the Direct / Homebrew build if you need `command`, `claude`, or `codex` presets.

### 6. GUI `PATH` vs Shell `PATH` (or `command` / `script` Output Errors)
- **Symptom**: `pacer --dump` works in your terminal, but the same `command` or `script` meter errors in the running GUI app.
- **Cause**: macOS/Windows GUI apps launch with a minimal `PATH` and do not load `~/.zshrc` or `~/.bashrc`.
- **Fix**:
  - Check `last-status.json` to see the exact error and stderr captured by the GUI app.
  - Use absolute paths to binaries (e.g. `/opt/homebrew/bin/node`, `/usr/bin/python3`) or set `PATH` explicitly inside your script.
  - Run the command/script directly and verify stdout is a single valid [`PacerPayload`](CONNECTORS.md#universal-pacerpayload-json) JSON object (no stray logs on stdout).

### 7. `file` Meter Missing or Stale Feed JSON
- **Symptom**: Meter shows grey/stale or file-not-found error.
- **Cause**: Relative `source.path` values resolve relative to the directory containing `config.json` (not your current working directory), or the background job writing the feed stopped running.
- **Fix**: Confirm the resolved path exists, is readable by the app (and inside the authorized folder on Mac App Store builds), contains valid `PacerPayload` JSON, and has a fresh `observedAt` / file modification time.

### 8. Expired Provider CLI Login (`401 Unauthorized`)
- **Symptom**: A provider meter (`claude`, `codex`, or a CLI-backed collector) returns `401 Unauthorized` or authentication errors.
- **Fix**: Re-authenticate using the provider's official CLI login flow, then re-test with `pacer --dump`. Never attempt to scrape browser cookies or copy another app's session database.

---

## Privacy & ToS Guardrails

When troubleshooting (manually or with an AI assistant):
- **Never put raw secrets in `config.json`** — always use `auth.tokenFile`, `auth.env`, or `auth.keychainAccount`.
- **Never scrape browser cookies or Electron/desktop app credential databases.**
- **Never extract or read another tool's local credentials, OAuth tokens, or Keychain items.**
- **Never print or echo raw secret values into chat, logs, or issue reports.**
- **Ask before installing CLIs** — coding agents must ask the user before installing any provider CLI.
