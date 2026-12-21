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
        if platform == TargetPlatform::Windows {
            return Self::render_windows(config_path, app_binary_path);
        }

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
- CLI binary: `{app_binary_path}` (supports `--validate-config`, `--dump`, `--schema`)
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

        format!(
            "Help me configure **SecretAgentPacer** (a macOS menu bar burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

{mode_section}

## Security Rule (Strictly Enforced)
**NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Always store tokens in `chmod 600` files referenced by `auth.tokenFile`, in macOS Keychain (`auth.keychainAccount`), or read them inside a local collector script.

{payload_contract}

## Steps to Perform
1. Inspect what AI tools, quota APIs, billing dashboards, or local credentials I have available on this Mac (ask me if you need to know which providers/budgets I want to track).
2. Write (or update) `{config_path}` with `\"version\": 1`, `\"enabled\": true`, `\"demoMode\": false`, and one entry in `\"meters\"` per quota I want tracked.
3. Write any needed helper scripts or `chmod 600` token files (outside `config.json`).
{verify_section}",
            payload_contract = Self::payload_contract()
        )
    }

    fn render_windows(config_path: &str, app_binary_path: &str) -> String {
        format!(
            "Help me configure **SecretAgentPacer** (a Windows system tray burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

## Mode: Windows Desktop
- Config file: `{config_path}` (typically `%APPDATA%\\SecretAgentPacer\\config.json`)
- CLI binary: `{app_binary_path}` (supports `--validate-config`, `--dump`, `--schema`)
- Supported meter source types:
  1. `claude` — Built-in Claude Code OAuth preset (`{{ \"type\": \"claude\" }}`).
  2. `codex` — Built-in ChatGPT / Codex preset (`{{ \"type\": \"codex\" }}`).
  3. `http` — Poll any HTTPS JSON endpoint with optional `extract` JSONPath fields (`usedPercent`, `remainingPercent`, `used`/`limit`, `windowSeconds`, `resetsAt`, `historyTimestamps`, `historyValues`). Auth MUST use `\"auth\": {{ \"tokenFile\": \"%APPDATA%\\\\SecretAgentPacer\\\\tokens\\\\<name>\" }}`, `\"env\": \"ENV_VAR\"`, or `\"keychainAccount\": \"<name>\"` (Windows Credential Manager).
  4. `command` — Run any local script/CLI (`\"command\": [\"powershell\", \"-File\", \"C:\\\\path\\\\to\\\\script.ps1\"]`) that prints a `PacerPayload` JSON object to stdout.
  5. `file` — Read any local JSON file (`\"path\": \"feeds\\\\foo.json\"`) containing a `PacerPayload`.

## Security Rule (Strictly Enforced)
**NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Always store tokens in restricted files referenced by `auth.tokenFile`, in Windows Credential Manager (`auth.keychainAccount`), or read them inside a local collector script.

{payload_contract}

## Steps to Perform
1. Inspect what AI tools, quota APIs, billing dashboards, or local credentials I have available on this PC (ask me if you need to know which providers/budgets I want to track).
2. Write (or update) `{config_path}` with `\"version\": 1`, `\"enabled\": true`, `\"demoMode\": false`, and one entry in `\"meters\"` per quota I want tracked.
3. Write any needed helper scripts or token files (outside `config.json`).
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

    #[test]
    fn prompt_excludes_grafana_and_sandboxed_recommends_token_file() {
        for platform in [TargetPlatform::MacOS, TargetPlatform::Windows] {
            for sandboxed in [false, true] {
                let prompt = AgentPrompt::render(
                    sandboxed,
                    "/tmp/config.json",
                    None,
                    "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer",
                    platform,
                );
                assert!(!prompt.to_lowercase().contains("grafana"));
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
}
