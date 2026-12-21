# Distribution Guide: Direct DMG (Phase 1) & Mac App Store (Phase 2)

SecretAgentPacer ships from one clean Swift codebase in two distribution modes:

## Phase 1: Direct / Homebrew (Unsandboxed, Developer ID)

Supports all 7 source types (`claude`, `codex`, `http`, `file`, `command`, `script`, `demo`) plus full CLI flags.

### Build, Sign & Notarize

Prerequisites (Apple Developer Program):
- Either a local `Developer ID Application` certificate in Keychain (`SIGN_IDENTITY`) or Xcode cloud signing (`CLOUD_SIGN_TEAM_ID=<TEAMID>`).
- Either a saved `notarytool` profile (`NOTARY_PROFILE`) or an App Store Connect API key JSON config (`ASC_API_KEY_CONFIG` with `key_id`, `issuer_id`, `key_path`).

```bash
VERSION=0.1.2 \
BUILD_NUMBER=4 \
UNIVERSAL=true \
CLOUD_SIGN_TEAM_ID="<TEAMID>" \
ASC_API_KEY_CONFIG="~/.config/appstore/asc-api-key.json" \
./scripts/package-dmg.sh
```

This produces:
- `dist/SecretAgentPacer-0.1.2.dmg` (universal arm64 + x86_64, Developer ID signed with hardened runtime, Apple notarized & stapled)
- `dist/SecretAgentPacer-0.1.2.dmg.sha256`

Update `version` and `sha256` in `packaging/homebrew/secretagentpacer.rb` (and `earv1/homebrew-tap`) and publish the DMG to GitHub Releases.

## Phase 2: Mac App Store (Sandboxed)

Uses `Sources/SecretAgentPacer/Entitlements/AppStore.entitlements`:
- `com.apple.security.app-sandbox = true`
- `com.apple.security.network.client = true`
- `com.apple.security.files.user-selected.read-write = true`
- `com.apple.security.files.bookmarks.app-scope = true`

### Sandbox Capabilities
- **Guided First Launch (Onboard, Sample File, or Demo)**: Starts in Onboarding (`"demoMode": false`) with a `"Setup"` menu bar pill and one-click options to **Copy Agent Setup Prompt**, **Create Sample File Meter** (writes & opens a live local `feeds/sample-meter.json` file), or **Try Demo Mode** (three sample burn-down graphs with zero login or credentials required).
- **`http` connector**: Works out of the box over HTTPS. Recommended credential path: a `chmod 600` token file inside the user-selected folder (`"auth": { "tokenFile": "tokens/<name>" }`); avoid `security add-generic-password`, which hits sandbox Keychain ACL friction.
- **`file` connector**: Reads JSON feeds inside the container or inside a user-authorized folder persisted via security-scoped bookmarks (**Choose Config Folder…**).
- **`script` connector**: Executes user-placed scripts in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/` via Apple's official `NSUserUnixTask` API.

### Build Mac App Store `.pkg`

Prerequisites (Apple Developer Program + App Store Connect):
- App ID `com.earv1.SecretAgentPacer` registered in Apple Developer Portal with a `MAC_APP_STORE` provisioning profile (`PROVISIONING_PROFILE` or `~/.config/secretagentpacer/provisioning/SecretAgentPacer_Mac_App_Store.provisionprofile`).
- `Apple Distribution` (or `3rd Party Mac Developer Application`) and `Mac Installer Distribution` (or `3rd Party Mac Developer Installer`) certificates installed in Keychain.
- Privacy Policy published at [`docs/PRIVACY.md`](PRIVACY.md).

```bash
VERSION=0.1.2 \
BUILD_NUMBER=4 \
ASC_API_KEY_CONFIG="~/.config/appstore/asc-api-key.json" \
VALIDATE_WITH_ALTOOL=true \
./scripts/package-mas-pkg.sh
```

Upload `dist/SecretAgentPacer-0.1.2-MAS.pkg` via **Transporter** or by passing `UPLOAD_WITH_ALTOOL=true`.

### App Review Notes Template
> SecretAgentPacer is a menu bar utility that renders burn-down pace graphs for resetting quotas and budgets.
>
> **Testing without credentials:** On first launch, SecretAgentPacer appears as a **"Setup"** pill in the top-right macOS menu bar. Click **"Setup"** to open the onboarding menu, where you can:
> 1. Click **Try Demo Mode** to immediately preview three realistic burn-down pace graphs in the menu bar and dropdown (no login, AI agent, or credentials required).
> 2. Click **Create Sample File Meter** to create and open a real local JSON feed (`feeds/sample-meter.json`) backed by a `file` meter — edit `"usedPercent"` (e.g. `42` → `78`) and save to watch the menu bar and graph update live.
> 3. Click **Copy Agent Setup Prompt** or **Choose Config Folder…** / **Open Config File…** to inspect the configuration workflow.
>
> **User-provided sources:** Users connect their own HTTP JSON endpoints, local JSON files inside a user-selected folder, or scripts placed manually in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/` (run via `NSUserUnixTask`).
