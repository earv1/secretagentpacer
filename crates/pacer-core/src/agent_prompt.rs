#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetPlatform {
    MacOS,
    Windows,
    Linux,
}

impl TargetPlatform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOS
        } else {
            Self::Linux
        }
    }
}

pub struct AgentPrompt;

impl AgentPrompt {
    pub fn render(
        sandboxed: bool,
        config_path: &str,
        scripts_dir_path: Option<&str>,
        app_binary_path: &str,
        platform: TargetPlatform,
    ) -> String {
        match platform {
            TargetPlatform::Windows => Self::render_windows(config_path, app_binary_path),
            TargetPlatform::Linux => Self::render_linux(config_path, app_binary_path),
            TargetPlatform::MacOS => {
                Self::render_macos(sandboxed, config_path, scripts_dir_path, app_binary_path)
            }
        }
    }

    fn render_macos(
        sandboxed: bool,
        config_path: &str,
        scripts_dir_path: Option<&str>,
        app_binary_path: &str,
    ) -> String {
        let mode_section = if sandboxed {
            let scripts_dir = scripts_dir_path
                .unwrap_or("~/Library/Application Scripts/com.earv1.SecretAgentPacer");
            format!(
                "## Mode: Mac App Store (Sandboxed)
SecretAgentPacer is running inside Apple's App Sandbox.
- Config file: `{config_path}`
- Supported meter source types in sandbox mode:
  1. `http` — Poll any HTTPS JSON endpoint directly (with optional `extract` JSONPath mapping). For auth, put the token in a `chmod 600` file inside the user-authorized config folder and set `\"auth\": {{ \"tokenFile\": \"tokens/<name>\" }}`. This is the recommended credential path in the sandbox; do NOT use `security add-generic-password` (sandbox Keychain ACLs make it unreliable).
  2. `file` — Read a local JSON file (relative to the authorized config folder, e.g. `\"feeds/my-meter.json\"`) updated by a background cron/launchd script.
  3. `script` — Place an executable script (`chmod +x`) in `{scripts_dir}/<script-name>` and set `\"source\": {{ \"type\": \"script\", \"script\": \"<script-name>\" }}`. SecretAgentPacer runs it via `NSUserUnixTask` and parses its stdout as a `PacerPayload`.
- Do NOT use `claude`, `codex`, or `command` source types in sandbox mode — instead, if the user wants Claude/Codex or CLI metrics, write a small executable script in `{scripts_dir}/` (or a cron job writing a `file` feed) that prints a `PacerPayload` JSON object."
            )
        } else {
            format!(
                "## Mode: Direct / Homebrew (Unsandboxed)
- Config file: `{config_path}`
- CLI binary: `{app_binary_path}` (supports `--validate-config`, `--dump`, `--diagnose`, `--schema`)
- Supported meter source types:
  1. `claude` — Built-in Claude Code OAuth preset (`{{ \"type\": \"claude\" }}`).
  2. `codex` — Built-in ChatGPT / Codex preset (`{{ \"type\": \"codex\" }}`).
  3. `http` — Poll any HTTPS JSON endpoint with optional `extract` JSONPath fields (`usedPercent`, `remainingPercent`, `used`/`limit`, `windowSeconds`, `resetsAt`, `historyTimestamps`, `historyValues`). Auth MUST use `\"auth\": {{ \"tokenFile\": \"~/.config/secretagentpacer/tokens/<name>\" }}` (chmod 600), `\"env\": \"ENV_VAR\"`, or `\"keychainAccount\": \"<name>\"`.
  4. `command` — Run any local script/CLI (`\"command\": [\"/path/to/script\", \"--json\"]`) that prints a `PacerPayload` JSON object to stdout.
  5. `file` — Read any local JSON file (`\"path\": \"~/.config/secretagentpacer/feeds/foo.json\"`) containing a `PacerPayload`.
  6. `script` — Run an executable script inside `~/Library/Application Scripts/com.earv1.SecretAgentPacer/`."
            )
        };

        let verify_section = if sandboxed {
            format!(
                "## Verification
1. Validate that `{config_path}` is valid JSON with `\"version\": 1`, `\"demoMode\": false`, and NO raw tokens/secrets anywhere inside `config.json`.
2. If you wrote any `script` collectors, run each script directly in the terminal and confirm it exits 0 and prints valid `PacerPayload` JSON.
3. Click **Refresh now** in SecretAgentPacer (the config auto-reloads on save)."
            )
        } else {
            format!(
                "## Verification
1. Validate config (schema + zero-secrets check):
   `\"{app_binary_path}\" --validate-config --config \"{config_path}\"`
2. Test live fetch for all enabled meters:
   `\"{app_binary_path}\" --dump --config \"{config_path}\"`
3. Confirm every enabled meter prints `used=...` with no `error=`, and set `\"demoMode\": false` in `config.json`."
            )
        };

        let credential_refs = if sandboxed {
            "`auth.tokenFile` pointing to a `chmod 600` file inside the authorized config folder"
        } else {
            "`auth.tokenFile` pointing to a `chmod 600` file, `auth.env`, or macOS Keychain via `auth.keychainAccount`"
        };

        format!(
            "Help me configure **SecretAgentPacer** (a macOS menu bar burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

{mode_section}

## Security Rule (Strictly Enforced)
- **NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Only use credential references ({credential_refs}), or let a local collector script invoke a supported CLI.
- **Never scan unrelated credential stores or print/echo raw secret values into chat.** Only inspect the specific tools or config paths I confirm.
- **Prefer supported provider usage CLI commands (where permitted by the provider's ToS)** so each tool handles its own credentials, rather than reading, extracting, or reusing its internal tokens directly.
- **Never scrape browser cookies or Electron/desktop app credential databases.** If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and do not have the provider's CLI installed locally, **ask first** before installing anything, then guide me step-by-step through installing and signing into the provider's official CLI — or configure an official API-key `http` meter where available.

{payload_contract}

## Steps to Perform
1. Ask me first which AI tools, quota APIs, or usage budgets I want to track on this computer, and only inspect the specific tools or config paths I confirm. Prefer supported provider usage CLI commands (where permitted by the provider's ToS) so each tool handles its own credentials instead of reading or extracting its tokens directly, and never scan unrelated credentials or print/echo secret values.
2. If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and don't have the provider's CLI installed locally, **ask first** whether I want to install the provider's official CLI (never install anything without asking) and guide me step-by-step through installing and signing into it — or use an official API-key `http` meter where available. Never scrape browser cookies or Electron/desktop app credential databases.
3. Write (or update) `{config_path}` with `\"version\": 1`, `\"enabled\": true`, `\"demoMode\": false`, and one entry in `\"meters\"` per quota I want tracked.
4. Write any needed helper scripts or `chmod 600` token files (outside `config.json`).
{verify_section}",
            payload_contract = Self::payload_contract()
        )
    }

    fn render_windows(config_path: &str, app_binary_path: &str) -> String {
        format!(
            "Help me configure **SecretAgentPacer** (a Windows system tray burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

## Mode: Windows Desktop
- Config file: `{config_path}` (typically `%APPDATA%\\SecretAgentPacer\\config.json`)
- CLI binary: `{app_binary_path}` (supports `--validate-config`, `--dump`, `--diagnose`, `--schema`)
- Supported meter source types:
  1. `claude` — Built-in Claude Code OAuth preset (`{{ \"type\": \"claude\" }}`).
  2. `codex` — Built-in ChatGPT / Codex preset (`{{ \"type\": \"codex\" }}`).
  3. `http` — Poll any HTTPS JSON endpoint with optional `extract` JSONPath fields (`usedPercent`, `remainingPercent`, `used`/`limit`, `windowSeconds`, `resetsAt`, `historyTimestamps`, `historyValues`). Auth MUST use `\"auth\": {{ \"tokenFile\": \"%APPDATA%\\\\SecretAgentPacer\\\\tokens\\\\<name>\" }}`, `\"env\": \"ENV_VAR\"`, or `\"keychainAccount\": \"<name>\"` (Windows Credential Manager).
  4. `command` — Run any local script/CLI (`\"command\": [\"powershell\", \"-File\", \"C:\\\\path\\\\to\\\\script.ps1\"]`) that prints a `PacerPayload` JSON object to stdout.
  5. `file` — Read any local JSON file (`\"path\": \"feeds\\\\foo.json\"`) containing a `PacerPayload`.

## Security Rule (Strictly Enforced)
- **NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Only use credential references (`auth.tokenFile` pointing to a restricted file, `auth.env`, or Windows Credential Manager via `auth.keychainAccount`), or let a local collector script invoke a supported CLI.
- **Never scan unrelated credential stores or print/echo raw secret values into chat.** Only inspect the specific tools or config paths I confirm.
- **Prefer supported provider usage CLI commands (where permitted by the provider's ToS)** so each tool handles its own credentials, rather than reading, extracting, or reusing its internal tokens directly.
- **Never scrape browser cookies or Electron/desktop app credential databases.** If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and do not have the provider's CLI installed locally, **ask first** before installing anything, then guide me step-by-step through installing and signing into the provider's official CLI — or configure an official API-key `http` meter where available.

{payload_contract}

## Steps to Perform
1. Ask me first which AI tools, quota APIs, or usage budgets I want to track on this computer, and only inspect the specific tools or config paths I confirm. Prefer supported provider usage CLI commands (where permitted by the provider's ToS) so each tool handles its own credentials instead of reading or extracting its tokens directly, and never scan unrelated credentials or print/echo secret values.
2. If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and don't have the provider's CLI installed locally, **ask first** whether I want to install the provider's official CLI (never install anything without asking) and guide me step-by-step through installing and signing into it — or use an official API-key `http` meter where available. Never scrape browser cookies or Electron/desktop app credential databases.
3. Write (or update) `{config_path}` with `\"version\": 1`, `\"enabled\": true`, `\"demoMode\": false`, and one entry in `\"meters\"` per quota I want tracked.
4. Write any needed helper scripts or token files (outside `config.json`).
## Verification
1. Validate config (schema + zero-secrets check):
   `\"{app_binary_path}\" --validate-config --config \"{config_path}\"`
2. Test live fetch for all enabled meters:
   `\"{app_binary_path}\" --dump --config \"{config_path}\"`
3. Confirm every enabled meter prints `used=...` with no `error=`, and set `\"demoMode\": false` in `config.json`.",
            payload_contract = Self::payload_contract()
        )
    }

    fn render_linux(config_path: &str, app_binary_path: &str) -> String {
        format!(
            "Help me configure **SecretAgentPacer** (a Linux CLI burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

## Mode: Linux CLI
- Config file: `{config_path}` (typically `~/.config/secretagentpacer/config.json`)
- CLI binary: `{app_binary_path}` (supports `--validate-config`, `--dump`, `--diagnose`, `--schema`)
- Supported meter source types:
  1. `claude` — Built-in Claude Code OAuth preset (`{{ \"type\": \"claude\" }}`).
  2. `codex` — Built-in ChatGPT / Codex preset (`{{ \"type\": \"codex\" }}`).
  3. `http` — Poll any HTTPS JSON endpoint with optional `extract` JSONPath fields (`usedPercent`, `remainingPercent`, `used`/`limit`, `windowSeconds`, `resetsAt`, `historyTimestamps`, `historyValues`). Auth MUST use `\"auth\": {{ \"tokenFile\": \"~/.config/secretagentpacer/tokens/<name>\" }}` (chmod 600) or `\"env\": \"ENV_VAR\"`.
  4. `command` — Run any local script/CLI (`\"command\": [\"/path/to/script\", \"--json\"]`) that prints a `PacerPayload` JSON object to stdout.
  5. `file` — Read any local JSON file (`\"path\": \"~/.config/secretagentpacer/feeds/foo.json\"`) containing a `PacerPayload`.

## Security Rule (Strictly Enforced)
- **NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Only use credential references (`auth.tokenFile` pointing to a `chmod 600` file or `auth.env`), or let a local collector script invoke a supported CLI.
- **Never scan unrelated credential stores or print/echo raw secret values into chat.** Only inspect the specific tools or config paths I confirm.
- **Prefer supported provider usage CLI commands (where permitted by the provider's ToS)** so each tool handles its own credentials, rather than reading, extracting, or reusing its internal tokens directly.
- **Never scrape browser cookies or Electron/desktop app credential databases.** If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and do not have the provider's CLI installed locally, **ask first** before installing anything, then guide me step-by-step through installing and signing into the provider's official CLI — or configure an official API-key `http` meter where available.

{payload_contract}

## Steps to Perform
1. Ask me first which AI tools, quota APIs, or usage budgets I want to track on this computer, and only inspect the specific tools or config paths I confirm. Prefer supported provider usage CLI commands (where permitted by the provider's ToS) so each tool handles its own credentials instead of reading or extracting its tokens directly, and never scan unrelated credentials or print/echo secret values.
2. If I only use a web or desktop app (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`) and don't have the provider's CLI installed locally, **ask first** whether I want to install the provider's official CLI (never install anything without asking) and guide me step-by-step through installing and signing into it — or use an official API-key `http` meter where available. Never scrape browser cookies or Electron/desktop app credential databases.
3. Write (or update) `{config_path}` with `\"version\": 1`, `\"enabled\": true`, `\"demoMode\": false`, and one entry in `\"meters\"` per quota I want tracked.
4. Write any needed helper scripts or `chmod 600` token files (outside `config.json`).
## Verification
1. Validate config (schema + zero-secrets check):
   `\"{app_binary_path}\" --validate-config --config \"{config_path}\"`
2. Test live fetch for all enabled meters:
   `\"{app_binary_path}\" --dump --config \"{config_path}\"`
3. Confirm every enabled meter prints `used=...` with no `error=`, and set `\"demoMode\": false` in `config.json`.",
            payload_contract = Self::payload_contract()
        )
    }

    fn payload_contract() -> &'static str {
        r#"## Universal `PacerPayload` JSON Contract
Any `file`, `command`, `script`, or direct `http` meter only needs to output this JSON:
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
Notes:
- You may supply `usedPercent`, OR `remainingPercent` (`usedPercent = 100 - remainingPercent`), OR `used` + `limit`.
- `resetsAt` and `timestamp` accept ISO-8601 strings or Unix epoch seconds/milliseconds.
- `windowSeconds` + `resetsAt` enable the full break-even burn-down graph; `others` renders secondary limits (like 5h bursts) below the graph; `history` pre-populates historical measurement dots."#
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_platforms() -> [TargetPlatform; 3] {
        [
            TargetPlatform::MacOS,
            TargetPlatform::Windows,
            TargetPlatform::Linux,
        ]
    }

    #[test]
    fn prompt_excludes_grafana_and_sandboxed_recommends_token_file() {
        for platform in all_platforms() {
            for sandboxed in [false, true] {
                let prompt = AgentPrompt::render(
                    sandboxed,
                    "/tmp/config.json",
                    None,
                    "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer",
                    platform,
                );
                assert!(
                    !prompt.to_lowercase().contains("grafana"),
                    "prompt for {platform:?} (sandboxed={sandboxed}) should not mention grafana"
                );
            }
        }
        let sandboxed_prompt = AgentPrompt::render(
            true,
            "/tmp/config.json",
            None,
            "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer",
            TargetPlatform::MacOS,
        );
        assert!(sandboxed_prompt.contains("tokenFile"));
        assert!(sandboxed_prompt.contains("do NOT use `security add-generic-password`"));
        assert!(!sandboxed_prompt.contains("-w <token>"));
    }

    #[test]
    fn prompt_enforces_consent_first_safety_and_computer_wording_all_platforms() {
        for platform in all_platforms() {
            for sandboxed in [false, true] {
                let prompt = AgentPrompt::render(
                    sandboxed,
                    "/tmp/config.json",
                    None,
                    "pacer",
                    platform,
                );
                let lower = prompt.to_lowercase();

                assert!(
                    prompt.contains("on this computer"),
                    "{platform:?} (sandboxed={sandboxed}) must say 'on this computer'"
                );
                assert!(
                    !lower.contains("on this mac"),
                    "{platform:?} (sandboxed={sandboxed}) must not say 'on this Mac'"
                );
                assert!(
                    !lower.contains("on this pc"),
                    "{platform:?} (sandboxed={sandboxed}) must not say 'on this PC'"
                );
                assert!(
                    !lower.contains("local credentials i have available"),
                    "{platform:?} (sandboxed={sandboxed}) must not invite scanning local credentials"
                );

                assert!(
                    prompt.contains("Ask me first which AI tools, quota APIs, or usage budgets I want to track on this computer"),
                    "{platform:?} (sandboxed={sandboxed}) must ask the user first"
                );
                assert!(
                    lower.contains("prefer supported provider usage cli commands")
                        && lower.contains("tos"),
                    "{platform:?} (sandboxed={sandboxed}) must prefer supported provider usage CLI commands where permitted by ToS"
                );
                assert!(
                    lower.contains("never scan unrelated credential")
                        && lower.contains("print/echo"),
                    "{platform:?} (sandboxed={sandboxed}) must forbid scanning unrelated credentials and printing/echoing secret values"
                );
                assert!(
                    prompt.contains("NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`"),
                    "{platform:?} (sandboxed={sandboxed}) must forbid raw secrets in config.json"
                );
            }
        }
    }

    #[test]
    fn linux_prompt_uses_linux_wording_without_macos_references() {
        for sandboxed in [false, true] {
            let prompt = AgentPrompt::render(
                sandboxed,
                "~/.config/secretagentpacer/config.json",
                None,
                "pacer",
                TargetPlatform::Linux,
            );
            let lower = prompt.to_lowercase();

            assert!(
                prompt.contains("Linux CLI"),
                "Linux prompt (sandboxed={sandboxed}) should describe Linux CLI"
            );
            assert!(
                prompt.contains("~/.config/secretagentpacer/config.json"),
                "Linux prompt (sandboxed={sandboxed}) should reference Linux config path"
            );
            assert!(
                !lower.contains("macos menu bar"),
                "Linux prompt (sandboxed={sandboxed}) must not claim to be a macOS menu bar app"
            );
            assert!(
                !lower.contains("macos keychain"),
                "Linux prompt (sandboxed={sandboxed}) must not reference macOS Keychain"
            );
            assert!(
                !prompt.contains("~/Library/Application Scripts"),
                "Linux prompt (sandboxed={sandboxed}) must not reference macOS Application Scripts"
            );
        }
    }
    #[test]
    fn prompt_guides_web_and_desktop_users_without_cookie_scraping_all_platforms() {
        for platform in all_platforms() {
            for sandboxed in [false, true] {
                let prompt = AgentPrompt::render(
                    sandboxed,
                    "/tmp/config.json",
                    None,
                    "pacer",
                    platform,
                );
                let lower = prompt.to_lowercase();

                assert!(
                    lower.contains("claude.ai")
                        && lower.contains("claude desktop")
                        && lower.contains("chatgpt.com"),
                    "{platform:?} (sandboxed={sandboxed}) must cover web/desktop app users"
                );
                assert!(
                    lower.contains("ask first")
                        && lower.contains("never install anything without asking")
                        && lower.contains("guide me step-by-step through installing and signing into"),
                    "{platform:?} (sandboxed={sandboxed}) must ask first and guide step-by-step through installing/signing into the official CLI"
                );
                assert!(
                    lower.contains("official api-key `http` meter"),
                    "{platform:?} (sandboxed={sandboxed}) must mention official API-key http meter alternative"
                );
                assert!(
                    lower.contains(
                        "never scrape browser cookies or electron/desktop app credential databases"
                    ),
                    "{platform:?} (sandboxed={sandboxed}) must explicitly forbid scraping browser cookies or desktop app credential databases"
                );
            }
        }
    }
}
