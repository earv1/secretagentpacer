<p align="center">
  <img src="docs/icon.png" alt="SecretAgentPacer Icon" width="128" height="128" />
</p>

<h1 align="center">SecretAgentPacer</h1>

<p align="center">
  <strong>A free, open-source macOS menu bar & Windows system tray utility for AI coding quotas, API budgets, and resetting rate limits, powered by shared Rust <code>pacer-core</code>.</strong>
</p>

> **🤖 INCOMING TRANSMISSION // UNIT: SECRET AGENT PACER**
>
> *"Greetings, humans! I hear that you have had trouble managing your token spend. I, Secret Agent Pacer, am here to help you!"*

## Mission Briefing: What I Do

Humans are notoriously bad at eyeballing resetting token budgets. Burn too fast and your coding agents hit a rate-limit wall two days before reset. Ration too cautiously and you leave paid weekly capacity sitting unused at the buzzer.

**I solve this with continuous menu bar telemetry:**

1. **Menu Bar Micro-Bars (Always in Your Peripheral Vision)** — I install a compact set of color-coded vertical bars in your macOS menu bar, one per meter: **green** when you have comfortable headroom, **amber** when you are cruising right on pace, **red** when your current burn rate will empty the tank early, and **grey** if a feed goes offline.
2. **Break-Even Burn-Down Pace Graphs** — Click my menu bar icon to inspect each meter's full **100% → 0%** burn-down curve plotted against a dashed **even-pace diagonal**. I record **30-minute measurement dots**, fit a **least-squares average burn trend line**, and project either your expected leftover quota at reset or the exact countdown until you hit `0%` (stopping cleanly once depleted or reset).
3. **Short-Window & Secondary Limits** — Hourly burst caps (like `5h` windows), per-model sub-quotas, and exact reset countdowns appear cleanly right beneath each graph.
4. **Universal JSON Engine + One-Click Agent Setup (`⌘P`)** — Unlike fragile single-vendor scrapers, I ingest any resetting quota over `http`, `grafana`, local `file`, `command`, or sandboxed `script` connectors — plus built-in `claude` and `codex` presets. Click **Copy Agent Setup Prompt**, paste it into Claude Code, Codex, or `pi`, and let your own coding agent wire up all your meters in ~30 seconds.
5. **Local-First & Zero-Secrets Security Protocol** — Zero telemetry, zero cloud accounts, and zero tolerance for raw secrets: any API key, Bearer token, cookie, or JWT pasted into `config.json` is strictly rejected. Credentials stay safely in `chmod 600` token files, macOS Keychain, or environment variables.

## Visual Telemetry (Dark & Light Mode)

![SecretAgentPacer Dark Mode](docs/screenshots/mas-dark-2560x1600.png)

![SecretAgentPacer Light Mode](docs/screenshots/mas-light-2560x1600.png)

## Supported Agents *(more coming soon)*

- **Claude Code** — built-in `claude` preset (7-day, 5-hour, and per-model quotas; Direct / Homebrew build)
- **OpenAI Codex / ChatGPT** — built-in `codex` preset (weekly and 5-hour usage limits; Direct / Homebrew build)
- **Antigravity (`agy`) / Gemini** — via `http`, `grafana`, `command`, `file`, or sandboxed `script` connectors
- **`pi` coding agent** — via local `file`, `command`, `grafana`, or sandboxed `script` connectors
- **Any Custom AI Agent or API Budget** — connect any resetting quota or rate limit via `http`, `grafana`, `file`, `command`, or `script` using **Copy Agent Setup Prompt** (`⌘P`)
- ***More built-in agent presets coming soon*** *(Cursor, GitHub Copilot, Windsurf, OpenRouter, and more — PRs welcome!)*

> **Web-only or desktop-app users** (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`): install and sign into the provider's official CLI (the Agent Setup Prompt asks first and guides you through it step-by-step) or connect an official API-key `http` endpoint. SecretAgentPacer intentionally does **not** scrape browser cookies or desktop app credential databases.

## Capabilities & Specs

- **Break-even burn-down graphs**: 100% → 0% remaining quota against the dashed even-pace diagonal, actual 30-minute measurement dots, least-squares average burn trend line, and projected remaining quota / depletion countdown.
- **Menu bar micro-bars**: Color-coded vertical bars (`green` comfortable, `amber` on pace up to 100% projected, `red` projected > 100% or used >= 90%, `grey` stale/error).
- **Universal JSON connectors**:
  - `http` — Poll any HTTP/HTTPS JSON endpoint with optional JSONPath `extract` mapping and parallel history arrays.
  - `grafana` — Query any Grafana datasource (PostgreSQL/TimescaleDB, Prometheus, InfluxDB, etc.) via `/api/ds/query` with custom SQL or PromQL and configurable column/frame mappings (works in both Direct and Mac App Store Sandbox builds; coalesces shared queries).
  - `file` — Read any local `PacerPayload` JSON file written by cron/launchd/background jobs.
  - `command` — Run any local CLI or script (Direct build) that prints a `PacerPayload` JSON object.
  - `script` — Run user-installed executable scripts via `NSUserUnixTask` inside `~/Library/Application Scripts/com.earv1.SecretAgentPacer/` (works inside the Mac App Store sandbox!).
  - `claude` & `codex` — Built-in presets for Claude Code and ChatGPT/Codex (Direct build).
  - `demo` — Built-in 30-minute burn-down curves for instant preview and zero-credential onboarding.
- **Zero-secrets config guard**: Raw API keys, Bearer tokens, cookies, and JWTs inside `config.json` are **strictly rejected**. Always reference `chmod 600` token files (`auth.tokenFile`), macOS Keychain / Windows Credential Manager (`auth.keychainAccount`), or environment variables (`auth.env`).
- **Cached graphs on error**: If an upstream endpoint times out or returns an error, I keep displaying your last known burn-down curve alongside the status message instead of blanking out.
- **Live config reload**: Edits to `config.json` reload automatically with zero restart.

See [`docs/COMPARISON.md`](docs/COMPARISON.md) for a side-by-side comparison with CodexBar, ClaudeBar, OpenUsage, `ccusage`, and other AI usage trackers.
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

### Option 3: Windows (System Tray & `pacer.exe`)

1. Download **`SecretAgentPacer-windows-x64.msi`** from [GitHub Releases](https://github.com/earv1/secretagentpacer/releases/latest) (or CI artifacts).
2. Run the per-user `.msi` installer (no admin / UAC elevation required): it installs `SecretAgentPacer.exe` and `pacer.exe` to `%LOCALAPPDATA%\Programs\SecretAgentPacer`, creates a **SecretAgentPacer** Start Menu shortcut, adds the install folder to your user `PATH`, and registers in Windows Settings → Apps for clean uninstall.
3. Launch **SecretAgentPacer** from the Start Menu (or run `pacer --help` from any new terminal):
   - Left-click the tray icon for the Dark/Light burn-down flyout; right-click for the native tray menu (including **Launch at Login** via `HKCU\...\Run`, automatically cleaned up on uninstall).
   - Reads `%APPDATA%\SecretAgentPacer\config.json` (or `~/.config/secretagentpacer/config.json` if `%APPDATA%\SecretAgentPacer\config.json` does not exist yet).
   - Stores `auth.keychainAccount` credentials in Windows Credential Manager under `SecretAgentPacer/<account>`.

### Option 4: Install from Source

**macOS (macOS 14+ and Xcode / Swift toolchain):**

```bash
git clone https://github.com/earv1/secretagentpacer.git
cd secretagentpacer
./scripts/install.sh
```

Or build a universal `.dmg` yourself:

```bash
UNIVERSAL=true VERSION=0.1.2 ./scripts/package-dmg.sh
```

**Windows (Rust toolchain, MSVC or GNU):**

```powershell
git clone https://github.com/earv1/secretagentpacer.git
cd secretagentpacer
cargo build --release -p pacer-windows -p pacer-cli
```

Or build the per-user `.msi` installer yourself (requires WiX v5: `dotnet tool install --global wix --version 5.0.2`):

```powershell
.\scripts\package-windows-msi.ps1
```

The Homebrew Cask definition lives at [`packaging/homebrew/secretagentpacer.rb`](packaging/homebrew/secretagentpacer.rb).

### Configure with Your Coding Agent (30 seconds)

1. Click the SecretAgentPacer bars in your menu bar.
2. Click **Copy Agent Setup Prompt** (`⌘P`) — or copy [`docs/SETUP_PROMPT.md`](docs/SETUP_PROMPT.md).
3. Paste it into Claude Code, Codex, or `pi`. Your agent will ask which tools/APIs you want to track (and offer to guide you through installing a provider's official CLI if you only use web/desktop apps), write `~/.config/secretagentpacer/config.json`, validate it with `--validate-config`, and verify live fetches with `--dump`.

## CLI Utilities

Installed via Homebrew as **`pacer`** (or invoke the app binary directly at `/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer`):

```bash
pacer --init-config            # Create starter ~/.config/secretagentpacer/config.json
pacer --validate-config        # Validate JSON schema + zero-secrets policy
pacer --diagnose               # Print human-readable config & meter diagnostics
pacer --diagnose-json          # Print structured JSON diagnostic report
pacer --dump                   # Fetch all enabled meters once and print pace/projection
pacer --schema                 # Print JSON Schema (Draft 2020-12) for config & PacerPayload
pacer --agent-prompt           # Print the Agent Setup Prompt
pacer --render-preview ./out   # Render dark & light menu preview PNGs
```

## Troubleshooting & AI Help

- **Fastest way (web-browser AI chats & local agents):** Click **Copy Troubleshooting Info** in the SecretAgentPacer menu bar / system tray dropdown and paste the secret-redacted diagnostic bundle into any AI chat (claude.ai, chatgpt.com, Gemini, Claude Code, Codex, `pi`, etc.).
- **Local coding agents:** Inspect `last-status.json` right next to your active `config.json`, or run `pacer --diagnose` / `pacer --diagnose-json`.
- **Docs & agent discovery:** See [`docs/TROUBLESHOOTING.md`](docs/TROUBLESHOOTING.md) for common fixes and exact paths, [`llms.txt`](llms.txt) for a concise LLM index, and [`skills/secretagentpacer/SKILL.md`](skills/secretagentpacer/SKILL.md) (copy or symlink `skills/secretagentpacer/` into your coding agent's skills folder for automatic troubleshooting and setup).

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
- Supports `http` and `grafana` (with macOS Keychain or user-selected token files), `file` (via security-scoped folder bookmark), and `script` (via Apple's `NSUserUnixTask` in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/`).

See [`docs/APP_STORE.md`](docs/APP_STORE.md) for build and App Store submission details, and [`docs/PRIVACY.md`](docs/PRIVACY.md) for the privacy policy (zero data collection).

## License

GNU General Public License v3.0 (GPL-3.0-only) — Copyright © 2026 `earv1`. See [`LICENSE`](LICENSE).

The public source code is licensed under GPL-3.0-only, while official Apple App Store builds and any commercial companion apps (such as future Apple Watch / iOS versions) are distributed separately by copyright holder `earv1`. Outside pull requests require signing the [**Contributor License Agreement (`CLA.md`)**](CLA.md) once via the PR bot before merge; see [`CONTRIBUTING.md`](CONTRIBUTING.md) for contributor guidelines.
