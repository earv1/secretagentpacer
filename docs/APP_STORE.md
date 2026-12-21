# Distribution Guide: Direct DMG (Phase 1) & Mac App Store (Phase 2)

SecretAgentPacer ships from one clean Swift codebase in two distribution modes:

## Phase 1: Direct / Homebrew (Unsandboxed, Developer ID)

Supports all 7 source types (`claude`, `codex`, `http`, `file`, `command`, `script`, `demo`) plus full CLI flags.

### Build, Sign & Notarize

Prerequisites (Apple Developer Program):
- A `Developer ID Application` certificate in your login Keychain.
- A saved `notarytool` profile (`xcrun notarytool store-credentials "SecretAgentPacer-Notary" ...`).

```bash
VERSION=0.1.0 \
UNIVERSAL=true \
SIGN_IDENTITY="Developer ID Application: <Team Name> (<TEAMID>)" \
NOTARY_PROFILE="SecretAgentPacer-Notary" \
./scripts/package-dmg.sh
```

This produces:
- `dist/SecretAgentPacer-0.1.0.dmg` (signed, hardened runtime, notarized, stapled)
- `dist/SecretAgentPacer-0.1.0.dmg.sha256`

Update `version` and `sha256` in `packaging/homebrew/secretagentpacer.rb` and publish the DMG to GitHub Releases.

## Phase 2: Mac App Store (Sandboxed)

Uses `Sources/SecretAgentPacer/Entitlements/AppStore.entitlements`:
- `com.apple.security.app-sandbox = true`
- `com.apple.security.network.client = true`
- `com.apple.security.files.user-selected.read-write = true`
- `com.apple.security.files.bookmarks.app-scope = true`

### Sandbox Capabilities
- **Instant Demo Mode**: Starts with `"demoMode": true` on first launch so users and Apple App Review immediately see working burn-down graphs with zero login or credentials required.
- **`http` connector**: Works out of the box over HTTPS with tokens stored in macOS Keychain (`com.earv1.SecretAgentPacer`) or token files inside the user-selected folder.
- **`file` connector**: Reads JSON feeds inside the container or inside a user-authorized folder persisted via security-scoped bookmarks (**Choose Config Folder…**).
- **`script` connector**: Executes user-placed scripts in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/` via Apple's official `NSUserUnixTask` API.

### Build Mac App Store `.pkg`

Prerequisites (Apple Developer Program + App Store Connect):
- App ID `com.earv1.SecretAgentPacer` registered in Apple Developer Portal.
- `Apple Distribution` (or `3rd Party Mac Developer Application`) and `Mac Installer Distribution` (or `3rd Party Mac Developer Installer`) certificates installed in Keychain.

```bash
VERSION=0.1.0 \
BUILD_NUMBER=1 \
./scripts/package-mas-pkg.sh
```

Upload `dist/SecretAgentPacer-0.1.0-MAS.pkg` via **Transporter** or `xcrun altool --upload-app`.

### App Review Notes Template
> SecretAgentPacer is a menu bar utility that renders burn-down pace graphs for resetting quotas and budgets.
>
> **Testing without credentials:** On first launch, Demo Mode is enabled automatically and renders three sample burn-down meters in the menu bar and dropdown menu. Click the vertical pace bars in the top-right macOS menu bar to inspect the cards, toggle Demo Mode under Meters, or choose a custom config folder.
>
> **User-provided sources:** Users connect their own HTTP JSON endpoints, local JSON files inside a user-selected folder, or scripts placed manually in `~/Library/Application Scripts/com.earv1.SecretAgentPacer/` (run via `NSUserUnixTask`).
