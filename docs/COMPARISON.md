# SecretAgentPacer vs. AI Quota & Usage Trackers

> **Snapshot date:** `2026-12-21` — Point-in-time comparison based on public GitHub repositories, Homebrew Formulae/Cask APIs, US Mac App Store (iTunes Search/Lookup API) listings, and vendor documentation as of December 21, 2026.

## Overview

The AI coding usage-tracker ecosystem has grown rapidly across macOS menu bar apps, cross-platform trays, CLI/TUI cost analyzers, and Mac App Store utilities. Most tools solve a similar core problem—checking how much Claude, Codex, or Cursor quota you have left—using hardcoded provider integrations and local session/cookie credentials.

**SecretAgentPacer** takes a different architectural approach:

- **Universal JSON connectors (`http`, `grafana`, `file`, `command`, `script`)** alongside built-in `claude` and `codex` presets, so any resetting quota, custom agent, or internal API budget can be tracked without waiting for a hardcoded provider integration.
- **Break-even burn-down pace graphs** plotting `100% → 0%` remaining quota against a dashed even-pace diagonal, with **30-minute measurement dots**, a **least-squares average burn trend line**, and projected remaining quota or depletion countdowns.
- **Zero-secrets config guard** that strictly rejects raw API keys, Bearer tokens, cookies, and JWTs inside `config.json`, keeping credentials in `chmod 600` token files, macOS Keychain, or environment variables.
- **One-click Agent Setup Prompt (`⌘P`)** that lets your own coding agent (Claude Code, Codex, `pi`) inspect your local environment and wire up `config.json` in ~30 seconds.
- **Mac App Store sandbox compatibility** (`AppStore.entitlements`) without browser cookie scraping, alongside a notarized universal DMG, Homebrew tap (`earv1/tap/secretagentpacer`), and an upcoming shared-core Windows tray build.

At the same time, established alternatives have clear strengths—particularly **CodexBar**'s breadth of 119 built-in providers and large community, **ccusage** and **tokscale**'s deep local token/cost accounting, and **Mac App Store** hybrid apps offering iOS/iPadOS/Apple Watch widgets. This document lays out those trade-offs neutrally so you can pick the right tool for your workflow.

---

## Side-by-Side Comparison Matrix

### 1. OSS macOS Menu Bar Apps

| Tool | License & Price | Platforms & Distribution | Providers / Feeds | Visualization & Pace | Credential Model | Traction (`2026-12-21`) |
|---|---|---|---|---|---|---|
| **SecretAgentPacer** | GPL-3.0-only (public source); Free | macOS 14+ (Universal notarized DMG, Homebrew tap `earv1/tap/secretagentpacer`, MAS sandboxed build in review); upcoming Windows tray | `claude`, `codex` presets + universal JSON (`http`, `grafana`, `file`, `command`, `script`) | Menu bar micro-bars; 100%→0% break-even burn-down graph (30m dots, least-squares trend line, diagonal); 5h/sub-quotas | Zero-secret config guard (Keychain, `chmod 600` files, env vars; no inline secrets or cookie scraping) | New (`v0.1.x`) |
| **[CodexBar](https://github.com/steipete/CodexBar)** | MIT; Free | macOS 14+ & Linux (Qt6 app, CLI/AUR); official `homebrew/cask/codexbar` (~43.6k/yr), own tap, Sparkle DMG/ZIP | Hardcoded (~119 providers) | Usage bars, reset countdowns, per-provider tiles, pace display, cost | OAuth, device flow, API keys, browser cookies, CLI PTY, local files | ~23.9k stars (23,858) |
| **[OpenUsage](https://github.com/robinebers/openusage)** | MIT; Free | macOS direct (unofficial Windows port has 9 stars) | Fixed provider list | Pace markers, countdowns | Auto-detected sessions and cookies | ~4.7k stars (4,742) |
| **[Claude-Usage-Tracker](https://github.com/hamed-elfayome/Claude-Usage-Tracker)** | MIT; Free | macOS; third-party tap (`hamed-elfayome/claude-usage/claude-usage-tracker`), DMG | Hardcoded (Claude, Codex, Gemini, Grok, Antigravity, Muse) | History charts, pace ("ahead of pace" with working-hours option), statusline | `claude.ai` sign-in / pasted session key, `~/.codex/auth.json`, Gemini CLI login | ~3.9k stars (3,908) |
| **[ClaudeBar](https://github.com/tddworks/ClaudeBar)** | Apache-2.0; Free | macOS 15+; official `homebrew/cask/claudebar` (~8.4k/yr), signed/notarized DMG | Hardcoded (20+ providers incl. Bedrock daily budget) | Rings/bars, notch & Touch Bar views | Local CLI logins and scraping | ~1.6k stars (1,623) |
| **[Syrtis](https://github.com/Nanako0129/syrtis)** | MIT; Free | macOS (plus Windows port `Syrtis-Windows`, 47 stars); not in Homebrew | Claims 25+ hardcoded agents | 3D contribution graph, quota | Local | 533 stars |
| **[Usage4Claude](https://github.com/f-is-h/Usage4Claude)** | MIT; Free | macOS (App Sandbox on); DMG with Sparkle (not in Homebrew) | Hardcoded (Claude, Codex) | 5h, 7d, and per-model windows | Pasted `sessionKey` cookie stored in Keychain | 428 stars |
| **[cc-bar](https://github.com/nanvon/cc-bar)** | MIT; Free | macOS | Hardcoded (Codex, Claude Code, Cursor, Antigravity) | Remaining quota + local token cost | Not documented in detail | 185 stars |
| **[ai-usage-menubar](https://github.com/burakgon/ai-usage-menubar)** | MIT; Free | macOS | Hardcoded (9 tools incl. Claude Code, Codex, Cursor, Antigravity, Copilot) | Cards + session run-out warning | Each tool's existing login | 91 stars |
| **[AIQuotaBar](https://github.com/yagcioglutoprak/AIQuotaBar)** | MIT; Free | macOS 12+ (Python); tap with `--HEAD` formula | Hardcoded (Claude, ChatGPT, Cursor, Copilot) | Pace tick on bar, run-out warning, 24h history, 90-day calendar | Browser session cookies in plaintext `~/.claude_bar_config.json` | 55 stars |

### 2. Cross-Platform & Windows Tray Apps

| Tool | License & Price | Platforms & Distribution | Providers / Feeds | Visualization & Pace | Credential Model | Traction (`2026-12-21`) |
|---|---|---|---|---|---|---|
| **SecretAgentPacer** *(upcoming Windows)* | GPL-3.0-only; Free | Shared-core Windows tray planned alongside macOS | `claude`, `codex` + universal JSON connectors | Menu bar / tray micro-bars + break-even burn-down graphs | Zero-secret config guard | Upcoming |
| **[aqua5230/usage](https://github.com/aqua5230/usage)** | AGPL-3.0; Free | macOS menu bar + Windows tray | 5 fixed CLIs | 5h / weekly bars | Local, no telemetry | 403 stars |
| **[TokenMonitor](https://github.com/Michael-OvO/TokenMonitor)** | GPL-3.0; Free | macOS, Windows, Linux (Tauri tray: DMG, NSIS `.exe`, `.deb`) | Hardcoded (Claude Code, Codex, Cursor, Kimi, Gemini, Antigravity) | Bar, line, and pie charts; heatmap; rate limits with pace hints | Local logs + installed Claude statusline | 358 stars |
| **[SessionWatcher](https://www.sessionwatcher.com)** | Commercial (Solo from $6.99; Pro $24/yr or $79 lifetime) | macOS menu bar + Windows taskbar | ~15+ fixed providers | Menu bar bars, alerts | Provider logins | Vendor testimonials |
| **[UsagePeek AI](https://usagepeek.com)** | Commercial (7-day trial, then one-time purchase) | Windows only | Claude only | Rings, widget, local Claude Code spend estimate, auto-resume | Embedded `claude.ai` browser session | n/a |
| **[native-ai-usage-hud](https://github.com/evandrofadul/native-ai-usage-hud)** | MIT; Free | Windows + Linux tray | Hardcoded (Claude, Codex, Copilot, Gemini) | Pacing and reset countdowns | Local CLI credential files | 12 stars |

### 3. CLI / TUI Tools

| Tool | License & Price | Platforms & Distribution | Focus | Visualization | Credential Model | Traction (`2026-12-21`) |
|---|---|---|---|---|---|---|
| **[ccusage](https://github.com/ccusage/ccusage)** | MIT; Free | Cross-platform Node CLI (`homebrew/core` ~14.8k/yr, npm) | Local token & cost accounting (not quota %) | Terminal tables | Local JSONL logs (no credentials) | ~20.0k stars (20,004) |
| **[Claude-Code-Usage-Monitor](https://github.com/Maciek-roboblog/Claude-Code-Usage-Monitor)** | MIT; Free | Cross-platform Python CLI (PyPI) | Claude Code quota, pace, and JSON state export | Live Rich terminal view, reset-aware pace & forecast | Local logs + official statusline `rate_limits` | ~8.8k stars (8,836) |
| **[tokscale](https://github.com/junhoyeo/tokscale)** | MIT; Free | Cross-platform Rust CLI/TUI (npm, cargo) | Token & cost leaderboards across many agent clients | TUI leaderboards | Local session files | ~6.1k stars (6,063) |

### 4. Mac App Store & Commercial macOS Apps

| App | Price | Platforms | Providers / Feeds | Visualization & Pace | Credential Model | MAS Ratings (`2026-12-21`) |
|---|---|---|---|---|---|---|
| **SecretAgentPacer** *(MAS build in review)* | Free | macOS 14+ (sandboxed) | `claude`, `codex` + `http`, `grafana`, security-scoped `file`, `NSUserUnixTask` `script` | Micro-bars + break-even burn-down graphs; first-run Onboarding choice (Prompt, Sample File, or Demo) | Zero-secret config (Keychain, user-selected token files; no cookie scraping) | In review |
| **[Nowdex](https://apps.apple.com/us/app/nowdex/id6791450777)** | Free | Mac, iOS, iPad | Fixed provider list | Widgets | Key stored on device, iCloud sync | 4.67 (21) |
| **[Usage for Claude, GPT & Gemini](https://apps.apple.com/us/app/usage-for-claude-gpt-gemini/id6755173244)** | Free (IAP) | Mac, iOS, iPad, Watch | 4 fixed providers | Up to 90-day history, widgets | Official sign-in, iCloud sync | 4.69 (13) |
| **[Usage Tracker for Claude](https://apps.apple.com/us/app/usage-tracker-for-claude/id6835397791)** | Free | Mac, iOS | Claude | Menu bar gauge + under/on/over-pace indicator | Official sign-in, Keychain | 5.0 (1) |
| **[Code Meter](https://apps.apple.com/us/app/code-meter-claude-codex-usage/id6760511858)** | Free | macOS | 15+ fixed providers | Gauge, burn rate & limit projection, widgets, multi-account | Local, multi-account | 0 |
| **[CUStats](https://apps.apple.com/us/app/custats-ai-usage-tracker/id6756333957)** | $9.99 one-time | macOS | 6 fixed providers (Claude, Codex, Grok, Cursor, Devin, Droid) | Pace projection, donut charts | Local | 0 |
| **[Fetchy](https://apps.apple.com/us/app/fetchy-ai-usage-menu-bar/id6786673900)** | Free + Pro IAP | macOS | Fixed providers | Hourly/daily bar strips, widget (Pro) | Local / provider login | 0 |

---

## Category Breakdown

### OSS macOS Menu Bar Apps

**CodexBar** (`23.9k` stars) is the clear category leader on macOS. It is in official `homebrew/cask`, ships weekly releases, supports 119 hardcoded providers, includes a Linux Qt6 app and CLI, and shows pace indicators and cost summaries. **OpenUsage** (`4.7k` stars), **Claude-Usage-Tracker** (`3.9k` stars), and **ClaudeBar** (`1.6k` stars, also in official `homebrew/cask`) are likewise mature options with large built-in provider lists, notch/Touch Bar views (ClaudeBar), or working-hours-aware pace text (Claude-Usage-Tracker).

Where these tools converge is **hardcoded provider integrations** paired with **local session/cookie/CLI credential reading**. If your tools are on their built-in list and you are comfortable granting browser cookie or local CLI session access, they work out of the box.

**SecretAgentPacer** is built for a different set of priorities:
- **Any resetting quota, not just a hardcoded list:** Beyond `claude` and `codex`, its `http`, `grafana`, `file`, `command`, and `script` connectors ingest any JSON or Grafana datasource (Prometheus, TimescaleDB, InfluxDB, PostgreSQL) using JSONPath extraction.
- **Zero-secret configuration:** Rather than reading browser cookies or storing plaintext session keys in a config file, SecretAgentPacer rejects any raw secret pasted into `config.json` and enforces `chmod 600` token files, macOS Keychain, or environment variables.
- **Visual burn-down trajectory:** While pace text and run-out warnings are now common across competitors, SecretAgentPacer plots the full `100% → 0%` break-even burn-down curve with 30-minute measurement dots and a least-squares trend line against the even-pace diagonal.
- **Agent-assisted onboarding:** Instead of hand-editing config schemas, `⌘P` copies a self-contained Agent Setup Prompt so Claude Code, Codex, or `pi` can inspect your local setup and configure meters automatically.

### Cross-Platform & Windows Tray Apps

Windows support across the ecosystem is notably thinner than macOS. CodexBar covers macOS and Linux, not Windows. Most Windows trays on GitHub are small single-maintainer projects (under 115 stars), while **UsagePeek AI** is commercial and Claude-only, and **SessionWatcher** is commercial ($6.99–$79) with fixed providers. The strongest OSS cross-platform tray with traction is **TokenMonitor** (358 stars, GPL-3.0, Tauri) alongside **aqua5230/usage** (403 stars, AGPL-3.0).

SecretAgentPacer's planned **shared-core Windows tray** aims to bring the same universal JSON connectors, break-even burn-down graphs, and zero-secret config model to Windows without requiring a separate configuration format.

### CLI / TUI Tools

**ccusage** (`20.0k` stars, `homebrew/core`) and **tokscale** (`6.1k` stars) excel at **local token and dollar cost accounting** from session JSONL files, while **Claude-Code-Usage-Monitor** (`8.8k` stars) provides a rich terminal dashboard with reset-aware pacing for Claude Code.

These tools are complementary rather than direct substitutes for a menu bar pacer: `ccusage` and `tokscale` focus on historical/local token spend rather than resetting subscription quota windows, and `ccusage` or `Claude-Code-Usage-Monitor` JSON outputs can even feed a menu bar utility like SecretAgentPacer via a `command` or `file` connector.

### Mac App Store & Commercial Apps

The US Mac App Store has 25+ free or freemium AI usage trackers, though most have few or zero ratings. Apps like **Nowdex** and **Usage for Claude, GPT & Gemini** stand out for **iOS, iPadOS, and Apple Watch companion widgets** with iCloud sync—features SecretAgentPacer does not currently ship.

Most MAS trackers rely on signing into provider accounts via embedded web views or provider-specific OAuth flows and fixed provider lists. SecretAgentPacer's sandboxed MAS build (`AppStore.entitlements`) avoids browser cookie scraping altogether: it launches in **Onboarding** with zero credentials (offering Copy Agent Setup Prompt, Create Sample File Meter, or Try Demo Mode) and supports `http`, `grafana`, security-scoped `file` bookmarks, and `NSUserUnixTask` `script` connectors.

---

## When to Choose SecretAgentPacer vs. Alternatives

- **Choose SecretAgentPacer if you want:**
  - To track **any** resetting quota, internal API budget, or Grafana/Prometheus/SQL metric alongside Claude and Codex—not just a fixed provider list.
  - A **visual 100% → 0% break-even burn-down graph** with 30-minute dots and a least-squares trend line to see at a glance whether you are burning too fast or leaving capacity unused.
  - Strict **zero-secret config hygiene** (no inline tokens, cookies, or JWTs in `config.json`) and an **Agent Setup Prompt (`⌘P`)** to wire up meters in seconds.
  - A **sandbox-safe Mac App Store** option (in review) or a **GPL-3.0-only** open-source tool with a notarized DMG and Homebrew tap.
- **Choose CodexBar if you want:**
  - Out-of-the-box support for **119 hardcoded providers**, a mature Linux Qt6 app/CLI, and an official `homebrew/cask` package with a large community.
- **Choose ClaudeBar or Claude-Usage-Tracker if you want:**
  - macOS-native tracking with **notch / Touch Bar views** and AWS Bedrock spend (ClaudeBar), or **working-hours-aware pace text** (Claude-Usage-Tracker).
- **Choose `ccusage`, `tokscale`, or `Claude-Code-Usage-Monitor` if you want:**
  - Terminal-first **local token/cost accounting** across session logs (`ccusage`, `tokscale`) or a **Rich TUI** for Claude Code (`Claude-Code-Usage-Monitor`).
- **Choose a MAS hybrid app (e.g., Nowdex, Usage for Claude, GPT & Gemini) if you want:**
  - **iPhone, iPad, or Apple Watch widgets** and iCloud-synced history across Apple devices.
- **Choose TokenMonitor, aqua5230/usage, or SessionWatcher if you need:**
  - A **Windows or Linux tray app today** while SecretAgentPacer's shared-core Windows tray is in development.

---

## Snapshot Notes

- **Snapshot date:** `2026-12-21`. Star counts, release versions, Homebrew install counts, and Mac App Store ratings change continuously.
- **Sources:**
  - GitHub REST API (`api.github.com/repos/...`) and repository READMEs for OSS star counts, licenses, platforms, and feature claims.
  - `formulae.brew.sh/api` for official Homebrew Cask/Core presence and 365-day install analytics.
  - Apple iTunes Search/Lookup API (US storefront) for Mac App Store listings, pricing, and rating counts.
  - Vendor product pages for commercial Windows/macOS tools (`sessionwatcher.com`, `usagepeek.com`).
- **Scope & caveats:** Feature descriptions for third-party tools reflect their public READMEs and store descriptions rather than a full source-code or binary-entitlement audit. Absence of an advertised feature (such as generic JSON connectors) means it was not documented in the reviewed pages as of `2026-12-21`.
