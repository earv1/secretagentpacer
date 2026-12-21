import Foundation

/// Generates the ready-to-paste Agent Setup Prompt that users hand to Claude Code, Codex, pi,
/// or any coding agent to wire up their quotas/budgets in SecretAgentPacer.
public enum AgentPrompt {
    public static func render(sandboxed: Bool,
                              configPath: String,
                              scriptsDirPath: String? = nil,
                              appBinaryPath: String = "/Applications/SecretAgentPacer.app/Contents/MacOS/SecretAgentPacer") -> String {
        let modeSection: String
        if sandboxed {
            let scriptsDir = scriptsDirPath ?? "~/Library/Application Scripts/com.earv1.SecretAgentPacer"
            modeSection = """
            ## Mode: Mac App Store (Sandboxed)
            SecretAgentPacer is running inside Apple's App Sandbox.
            - Config file: `\(configPath)`
            - Supported meter source types in sandbox mode:
              1. `http` — Poll any HTTPS JSON endpoint directly (with optional `extract` JSONPath mapping). For auth, store the token in SecretAgentPacer's Keychain (`security add-generic-password -U -s com.earv1.SecretAgentPacer -a <account> -w <token>`) and set `"auth": { "keychainAccount": "<account>" }`, OR put a token file inside the user-authorized config folder and use `"tokenFile": "tokens/<name>"`.
              2. `grafana` — Query any Grafana datasource (`postgres`, `prometheus`, `influxdb`, etc.) via `/api/ds/query` using `datasourceUid`, `rawSql` or `expr`, optional `format` (`"table"` / `"time_series"`), and `grafanaFields` column/label mapping (`valueKind`, `timestampColumn`, `valueColumn`, `resetTimeColumn`, `metricLabels`, `fixedWindowSeconds`). Auth uses `keychainAccount` or `tokenFile` (never inline `glsa_` tokens).
              3. `file` — Read a local JSON file (relative to the authorized config folder, e.g. `"feeds/my-meter.json"`) updated by a background cron/launchd script.
              4. `script` — Place an executable script (`chmod +x`) in `\(scriptsDir)/<script-name>` and set `"source": { "type": "script", "script": "<script-name>" }`. SecretAgentPacer runs it via `NSUserUnixTask` and parses its stdout as a `PacerPayload`.
            - Do NOT use `claude`, `codex`, or `command` source types in sandbox mode — instead, if the user wants Claude/Codex or CLI metrics, write a small executable script in `\(scriptsDir)/` (or a cron job writing a `file` feed) that prints a `PacerPayload` JSON object.
            """
        } else {
            modeSection = """
            ## Mode: Direct / Homebrew (Unsandboxed)
            - Config file: `\(configPath)`
            - CLI binary: `\(appBinaryPath)` (supports `--validate-config`, `--dump`, `--schema`)
            - Supported meter source types:
              1. `claude` — Built-in Claude Code OAuth preset (`{ "type": "claude" }`).
              2. `codex` — Built-in ChatGPT / Codex preset (`{ "type": "codex" }`).
              3. `http` — Poll any HTTPS JSON endpoint with optional `extract` JSONPath fields (`usedPercent`, `remainingPercent`, `used`/`limit`, `windowSeconds`, `resetsAt`, `historyTimestamps`, `historyValues`). Auth MUST use `"auth": { "tokenFile": "~/.config/secretagentpacer/tokens/<name>" }` (chmod 600), `"env": "ENV_VAR"`, or `"keychainAccount": "<name>"`.
              4. `grafana` — Query any Grafana datasource (`postgres`, `prometheus`, `influxdb`, etc.) via `/api/ds/query` with `datasourceUid`, `rawSql` (SQL) or `expr` (PromQL/Flux), optional `format` (`"table"` / `"time_series"`), and `grafanaFields` (`timestampColumn`, `valueColumn`, `valueKind`, `resetTimeColumn`, `labelColumn`, `metricLabels`, `fixedWindowSeconds`). Auth MUST use `tokenFile`, `env`, or `keychainAccount`.
              5. `command` — Run any local script/CLI (`"command": ["/path/to/script", "--json"]`) that prints a `PacerPayload` JSON object to stdout.
              6. `file` — Read any local JSON file (`"path": "~/.config/secretagentpacer/feeds/foo.json"`) containing a `PacerPayload`.
              7. `script` — Run an executable script inside `~/Library/Application Scripts/com.earv1.SecretAgentPacer/`.
            """
        }

        let verifySection: String
        if sandboxed {
            verifySection = """
            ## Verification
            1. Validate that `\(configPath)` is valid JSON with `"version": 1`, `"demoMode": false`, and NO raw tokens/secrets anywhere inside `config.json`.
            2. If you wrote any `script` collectors, run each script directly in the terminal and confirm it exits 0 and prints valid `PacerPayload` JSON.
            3. Click **Refresh now** in SecretAgentPacer (the config auto-reloads on save).
            """
        } else {
            verifySection = """
            ## Verification
            1. Validate config (schema + zero-secrets check):
               `"\(appBinaryPath)" --validate-config --config "\(configPath)"`
            2. Test live fetch for all enabled meters:
               `"\(appBinaryPath)" --dump --config "\(configPath)"`
            3. Confirm every enabled meter prints `used=...` with no `error=`, and set `"demoMode": false` in `config.json`.
            """
        }

        return """
        Help me configure **SecretAgentPacer** (a macOS menu bar burn-down pace tracker) to monitor my AI coding quotas, API budgets, or custom resetting limits.

        \(modeSection)

        ## Security Rule (Strictly Enforced)
        **NEVER put raw API keys, Bearer tokens, cookies, or JWTs inside `config.json`.** SecretAgentPacer rejects configs containing inline secrets. Always store tokens in `chmod 600` files referenced by `auth.tokenFile`, in macOS Keychain (`auth.keychainAccount`), or read them inside a local collector script.

        ## Universal `PacerPayload` JSON Contract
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
        - `windowSeconds` + `resetsAt` enable the full break-even burn-down graph; `others` renders secondary limits (like 5h bursts) below the graph; `history` pre-populates historical measurement dots.

        ## Steps to Perform
        1. Inspect what AI tools, quota APIs, billing dashboards, or local credentials I have available on this Mac (ask me if you need to know which providers/budgets I want to track).
        2. Write (or update) `\(configPath)` with `"version": 1`, `"enabled": true`, `"demoMode": false`, and one entry in `"meters"` per quota I want tracked.
        3. Write any needed helper scripts or `chmod 600` token files (outside `config.json`).
        \(verifySection)
        """
    }
}
