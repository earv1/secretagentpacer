# SecretAgentPacer

A free, open-source macOS menu bar app that turns any resetting AI coding quota, API budget, or rate limit into a crisp **break-even burn-down pace graph**.

Unlike single-vendor trackers that hardcode fragile scrapers, **SecretAgentPacer** is a universal JSON-driven pacing engine with a built-in **Agent Setup Prompt** — click **Copy Agent Setup Prompt** in the menu bar, paste it into Claude Code, Codex, or `pi`, and let your coding agent wire up your meters automatically.

![SecretAgentPacer Dark Mode Preview](docs/preview-dark.png)

## Supported Agents *(more coming soon)*

- **Claude Code** — built-in `claude` preset (7-day, 5-hour, and per-model quotas; Direct / Homebrew build)
- **OpenAI Codex / ChatGPT** — built-in `codex` preset (weekly and 5-hour usage limits; Direct / Homebrew build)
- **Antigravity (`agy`) / Gemini** — via `grafana`, `http`, `command`, or sandboxed `script` connectors
- **`pi` coding agent** — native `grafana` (`pi-metrics-tsdb`) or local `file` / `script` connectors
- **Any Custom AI Agent or API Budget** — connect any resetting quota or rate limit via `http`, `grafana`, `file`, `command`, or `script` using **Copy Agent Setup Prompt** (`⌘P`)
- ***More built-in agent presets coming soon*** *(Cursor, GitHub Copilot, Windsurf, OpenRouter, and more — PRs welcome!)*

## Highlights

- **Break-even burn-down graphs**: See 100% -> 0% remaining quota against the dashed even-pace diagonal, actual 30-minute measurement dots, least-squares average burn trend line, and projected remaining quota (stopping cleanly once depleted or window ends).
- **Menu bar micro-bars**: Color-coded vertical bars in the macOS menu bar (`green` comfortable, `amber` on pace up to 100% projected, `red` projected > 100% or used >= 90%, `grey` stale/error).
- **Universal JSON connectors**:
  - `http` — Poll any HTTP/HTTPS JSON endpoint with optional JSONPath `extract` mapping and parallel history arrays.
  - `grafana` — Native Grafana `/api/ds/query` consumer for PostgreSQL/TimescaleDB `quota_snapshots` tables with automatic request coalescing across meters (works in both Direct and App Store Sandbox).
  - `file` — Read any local `PacerPayload` JSON file written by cron/launchd/background jobs.
  - `command` — Run any local CLI or script (Direct build) that prints a `PacerPayload` JSON object.
  - `script` — Run user-installed executable scripts via `NSUserUnixTask` inside `~/Library/Application Scripts/com.earv1.SecretAgentPacer/` (works inside the Mac App Store sandbox!).
  - `claude` & `codex` — Built-in presets for Claude Code and ChatGPT/Codex (Direct build).
  - `demo` — Built-in 30-minute burn-down curves for instant preview and zero-credential onboarding.
- **Zero-secrets config guard**: Raw API keys, Bearer tokens, cookies, and JWTs inside `config.json` are **strictly rejected**. Always reference `chmod 600` token files (`auth.tokenFile`), macOS Keychain (`auth.keychainAccount`), or environment variables (`auth.env`).
- **Cached graphs on error**: If an upstream endpoint times out or returns an error, SecretAgentPacer keeps displaying your last known burn-down curve alongside the error message instead of blanking out.
- **Live config reload**: Edits to `config.json` reload automatically with zero restart.

## Quick Start

### Option 1: Homebrew (Recommended)

Installs **SecretAgentPacer.app** plus the **`pacer`** CLI command:

```bash
brew install --cask earv1/tap/secretagentpacer
```

*(Alias: `earv1/tap/agentpacer`. Signed with Apple Developer ID and notarized by Apple — no Gatekeeper workarounds required.)*

### Option 2: Download the DMG (Apple Silicon & Intel, macOS 14+)

1. Download **`SecretAgentPacer-0.1.2.dmg`** from [GitHub Releases](https://github.com/earv1/secretagentpacer/releases/latest).
2. Open the `.dmg` and drag **SecretAgentPacer.app** into **Applications**.
3. Launch **SecretAgentPacer** (Developer ID–signed and Apple-notarized).

### Option 3: Install from Source (No Gatekeeper Prompt)

Requires macOS 14+ and Xcode / Swift toolchain:

```bash
git clone https://github.com/earv1/secretagentpacer.git
cd secretagentpacer
./scripts/install.sh
```

Or build a universal `.dmg` yourself:

```bash
UNIVERSAL=true VERSION=0.1.2 ./scripts/package-dmg.sh
```

The Homebrew Cask definition lives at [`packaging/homebrew/secretagentpacer.rb`](packaging/homebrew/secretagentpacer.rb).

### Configure with Your Coding Agent (30 seconds)

1. Click the SecretAgentPacer bars in your menu bar.
2. Click **Copy Agent Setup Prompt** (`⌘P`) — or copy [`docs/SETUP_PROMPT.md`](docs/SETUP_PROMPT.md).
3. Paste it into Claude Code, Codex, or `pi`. Your agent will inspect your local tools/APIs, write `~/.config/secretagentpacer/config.json`, validate it with `--validate-config`, and verify live fetches with `--dump`.

## CLI Utilities

Installed via Homebrew as **`pacer`** (or invoke the app binary directly at `/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer`):

```bash
pacer --init-config            # Create starter ~/.config/secretagentpacer/config.json
pacer --validate-config        # Validate JSON schema + zero-secrets policy
pacer --dump                   # Fetch all enabled meters once and print pace/projection
pacer --schema                 # Print JSON Schema (Draft 2020-12) for config & PacerPayload
pacer --agent-prompt           # Print the Agent Setup Prompt
pacer --render-preview ./out   # Render dark & light menu preview PNGs
```

## Minimal Universal JSON Payload (`PacerPayload`)

Any `file`, `command`, `script`, or direct `http` meter only needs to return:

```json
{
  "usedPercent": 42.5,
  "windowSeconds": 604800,
  "resetsAt": "2026-12-28T00:00:00Z",
  "detail": "Pro Weekly",
  "others": [
    { "label": "5h", "usedPercent": 18.0, "resetsAt": "2026-12-21T15:00:00Z" }
  ]
}
```

See [`docs/CONNECTORS.md`](docs/CONNECTORS.md) for all connector options, JSONPath extraction, history arrays, and examples.

## Phase 2: Mac App Store (Sandboxed) Build

SecretAgentPacer also supports a fully App-Store-compliant sandboxed build (`AppStore.entitlements`):
- Launches in **Demo Mode** on first run (instant burn-down graphs with zero credentials required).
- Supports `http` (with macOS Keychain or user-selected token files), `file` (via security-scoped folder bookmark), and `script` (via Apple's `NSUserUnixTask` in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/`).

See [`docs/APP_STORE.md`](docs/APP_STORE.md) for build and App Store submission details, and [`docs/PRIVACY.md`](docs/PRIVACY.md) for the privacy policy (zero data collection).

## License

MIT License — Copyright © 2026 `earv1`. See [`LICENSE`](LICENSE).
