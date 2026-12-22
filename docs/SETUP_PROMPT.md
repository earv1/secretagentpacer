# Agent Setup Prompt

Paste this prompt into **Claude Code**, **Codex**, **pi**, or any coding agent (or click **Copy Agent Setup Prompt** directly from SecretAgentPacer's menu bar):

---

Help me configure **SecretAgentPacer** (a macOS menu bar, Windows system tray, and Linux CLI burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

## Environment
- **macOS Direct build config**: `~/.config/secretagentpacer/config.json`
- **macOS App Store (Sandboxed) config**: click **Copy Agent Setup Prompt** inside the app to get your exact container path and Application Scripts directory.
- **Windows config**: `%APPDATA%\SecretAgentPacer\config.json` (or `%USERPROFILE%\.config\secretagentpacer\config.json` if absent)
- **Linux config**: `~/.config/secretagentpacer/config.json`
- **CLI binary**: `/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer` (macOS), `pacer.exe` / `SecretAgentPacer.exe` (Windows, installed to `%LOCALAPPDATA%\Programs\SecretAgentPacer` and added to user `PATH` by `SecretAgentPacer-windows-x64.msi`), or `pacer` (Linux) (`--validate-config`, `--dump`, `--schema`)

## Security Rule (Strictly Enforced)
- **NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Only use credential references (`auth.tokenFile` pointing to a `chmod 600` file, `auth.env`, or macOS Keychain / Windows Credential Manager via `auth.keychainAccount`), or let a local collector script invoke a supported CLI. On Mac App Store builds, use `auth.tokenFile` inside the folder you selected (sandbox Keychain ACLs make `security add-generic-password` unreliable).
- **Never scan unrelated credential stores or print/echo raw secret values into chat.** Only inspect the specific tools or config paths I confirm.
- **Prefer supported provider usage CLI commands (where permitted by the provider's ToS)** so each tool handles its own credentials, rather than reading, extracting, or reusing its internal tokens directly.
- **Never scrape browser cookies or Electron/desktop app credential databases.** If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and do not have the provider's CLI installed locally, **ask first** before installing anything, then guide me step-by-step through installing and signing into the provider's official CLI — or configure an official API-key `http` meter where available.

## Universal `PacerPayload` JSON Contract
Any `file`, `command`, `script`, or direct `http` meter only needs to output:
```json
{
  "usedPercent": 42.5,
  "windowSeconds": 604800,
  "resetsAt": "2026-12-28T00:00:00Z",
  "detail": "Pro Weekly",
  "source": "my-collector",
  "others": [
    { "label": "5h", "usedPercent": 18.0, "resetsAt": "2026-12-21T15:00:00Z" }
  ],
  "history": [
    { "timestamp": "2026-12-20T00:00:00Z", "usedPercent": 22.0 },
    { "timestamp": "2026-12-21T10:30:00Z", "usedPercent": 42.5 }
  ]
}
```
You may supply `usedPercent`, OR `remainingPercent`, OR `used` + `limit`.

## Supported Connectors
`http`, `file`, `command`, `script`, and (Direct installs only) the built-in `claude` / `codex` presets. Mac App Store builds support `http`, `file`, and `script`.

## Steps to Perform
1. Ask me first which AI tools, quota APIs, or usage budgets I want to track on this computer, and only inspect the specific tools or config paths I confirm. Prefer supported provider usage CLI commands (where permitted by the provider's ToS) so each tool handles its own credentials instead of reading or extracting its tokens directly, and never scan unrelated credentials or print/echo secret values.
2. If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and don't have the provider's CLI installed locally, **ask first** whether I want to install the provider's official CLI (never install anything without asking) and guide me step-by-step through installing and signing into it — or use an official API-key `http` meter where available. Never scrape browser cookies or Electron/desktop app credential databases.
3. Write or update my SecretAgentPacer `config.json` with `"version": 1`, `"enabled": true`, `"demoMode": false`, and one meter entry per quota.
4. Write any needed helper scripts or `chmod 600` token files (outside `config.json`).
5. Validate with `--validate-config` and verify live readings with `--dump` (or test collector scripts directly in sandbox mode).
