# Agent Setup Prompt

Paste this prompt into **Claude Code**, **Codex**, **pi**, or any coding agent (or click **Copy Agent Setup Prompt** directly from SecretAgentPacer's menu bar):

---

Help me configure **SecretAgentPacer** (a macOS menu bar / Windows system tray burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

## Environment
- **macOS Direct build config**: `~/.config/secretagentpacer/config.json`
- **macOS App Store (Sandboxed) config**: click **Copy Agent Setup Prompt** inside the app to get your exact container path and Application Scripts directory.
- **Windows config**: `%APPDATA%\SecretAgentPacer\config.json` (or `%USERPROFILE%\.config\secretagentpacer\config.json` if absent)
- **CLI binary**: `/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer` (macOS) or `pacer.exe` / `SecretAgentPacer.exe` (Windows, installed to `%LOCALAPPDATA%\Programs\SecretAgentPacer` and added to user `PATH` by `SecretAgentPacer-windows-x64.msi`) (`--validate-config`, `--dump`, `--schema`)

## Security Rule (Strictly Enforced)
**NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Always store tokens in `chmod 600` token files referenced by `auth.tokenFile`, in macOS Keychain / Windows Credential Manager (`SecretAgentPacer/<account>` via `auth.keychainAccount`), or read them inside a local collector script. On Mac App Store builds, use `auth.tokenFile` inside the folder you selected (sandbox Keychain ACLs make `security add-generic-password` unreliable).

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
1. Inspect what AI tools, quota APIs, billing endpoints, or local credentials I have available on this Mac (ask me if you need to know which providers/budgets I want to track).
2. Write or update my SecretAgentPacer `config.json` with `"version": 1`, `"enabled": true`, `"demoMode": false`, and one meter entry per quota.
3. Write any needed helper scripts or `chmod 600` token files (outside `config.json`).
4. Validate with `--validate-config` and verify live readings with `--dump` (or test collector scripts directly in sandbox mode).
