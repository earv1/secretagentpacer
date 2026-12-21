# Connectors & Config Reference

SecretAgentPacer reads its configuration from:
- **Direct build**: `~/.config/secretagentpacer/config.json`
- **Mac App Store (Sandboxed) build**: `~/Library/Containers/com.earv1.SecretAgentPacer/Data/Library/Application Support/SecretAgentPacer/config.json` (or any folder chosen via **Choose Config Folder…**)
- **Override**: `--config /path/to/config.json` or `SECRETAGENTPACER_CONFIG=/path/to/config.json`

Run `SecretAgentPacer --schema` to print the full Draft 2020-12 JSON Schema.

## Zero-Secrets Policy

`config.json` is strictly scanned before decoding. Any forbidden key name (`apiKey`, `token`, `secret`, `password`, `Authorization`, `cookie`, etc.) or inline token value (`sk-`, `ghp_`, `glsa_`, `Bearer `, JWT `eyJ...`, etc.) causes config loading and `--validate-config` to fail immediately.

Instead, reference credentials safely via `auth`:
- `tokenFile`: path to a `chmod 600` file containing only the raw secret
- `keychainAccount`: account name inside SecretAgentPacer's Keychain service (`com.earv1.SecretAgentPacer`)
- `env`: environment variable name (Direct build)

## Universal `PacerPayload` JSON

Used directly by `file`, `command`, `script`, and `http` (when `extract` is omitted):

```json
{
  "usedPercent": 42.5,
  "windowSeconds": 604800,
  "resetsAt": "2026-12-28T00:00:00Z",
  "observedAt": "2026-12-21T10:30:00Z",
  "detail": "Pro Weekly",
  "source": "my-collector",
  "note": "Optional footnote",
  "others": [
    { "label": "5h", "usedPercent": 18.0, "resetsAt": "2026-12-21T15:00:00Z" }
  ],
  "history": [
    { "timestamp": "2026-12-20T00:00:00Z", "usedPercent": 22.0 },
    { "timestamp": "2026-12-21T10:30:00Z", "usedPercent": 42.5 }
  ]
}
```

Flexible usage fields (supply any one):
1. `usedPercent` (`0..100`)
2. `remainingPercent` (`usedPercent = 100 - remainingPercent`)
3. `used` + `limit` (`usedPercent = (used / limit) * 100`)

Timestamps (`resetsAt`, `observedAt`, `history[].timestamp`) accept ISO-8601 strings, Unix epoch seconds, or Unix epoch milliseconds.

## Connector Types

| Type | Direct Build | Mac App Store Sandbox | Description |
| --- | :---: | :---: | --- |
| `http` | Yes | Yes | Poll HTTP/HTTPS JSON endpoint directly or via `extract` JSONPath mapping |
| `grafana` | Yes | Yes | Query a Grafana PostgreSQL / TimescaleDB datasource (`/api/ds/query`) with automatic request coalescing |
| `file` | Yes | Yes (within authorized folder) | Read a `PacerPayload` JSON file from disk |
| `script` | Yes | Yes (`NSUserUnixTask`) | Run an executable inside `~/Library/Application Scripts/com.earv1.SecretAgentPacer/` |
| `command` | Yes | No | Run any local command/script and parse stdout as `PacerPayload` |
| `claude` | Yes | No | Built-in Claude Code OAuth usage preset |
| `codex` | Yes | No | Built-in ChatGPT / Codex usage preset |
| `demo` | Yes | Yes | Built-in synthetic 30m burn-down curves (`onPace`, `ahead`, `heavy`) |

## HTTP `extract` JSONPath Mapping

When an API doesn't return `PacerPayload` directly, map fields using dot/bracket paths (e.g. `results.A.frames[0].data.values[1]`):

```json
{
  "id": "openrouter",
  "name": "OpenRouter Monthly",
  "source": {
    "type": "http",
    "url": "https://openrouter.ai/api/v1/auth/key",
    "auth": {
      "tokenFile": "~/.config/secretagentpacer/tokens/openrouter"
    },
    "extract": {
      "used": "data.usage",
      "limit": "data.limit",
      "fixedWindowSeconds": 2592000
    }
  }
}
```

For time-series APIs (such as Prometheus or custom endpoints), also set `historyTimestamps`, `historyValues`, and optionally `historyValuesAreRemaining: true` and `percentScale: 100`.

## Grafana Datasource (`type: "grafana"`)

For teams storing quota snapshots in a Grafana PostgreSQL / TimescaleDB table (`ts`, `bucket_id`, `group_name`, `window_kind`, `remaining_fraction`, `reset_time`), configure one meter per bucket prefix or exact bucket ID. Multiple meters pointing at the same Grafana endpoint automatically share a single coalesced `/api/ds/query` call per refresh cycle:

```json
{
  "id": "codex",
  "name": "Codex",
  "source": {
    "type": "grafana",
    "url": "https://grafana.example.com",
    "datasourceUid": "metrics-tsdb",
    "bucketPrefix": "codex-",
    "auth": {
      "tokenFile": "~/.config/secretagentpacer/tokens/grafana"
    }
  }
}
```
