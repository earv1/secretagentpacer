# Connectors & Config Reference

SecretAgentPacer reads its configuration from:
- **macOS / Linux Direct build**: `~/.config/secretagentpacer/config.json`
- **Windows**: `%APPDATA%\SecretAgentPacer\config.json` (falls back to `%USERPROFILE%\.config\secretagentpacer\config.json` if present)
- **Mac App Store (Sandboxed) build**: `~/Library/Containers/com.earv1.SecretAgentPacer/Data/Library/Application Support/SecretAgentPacer/config.json` (or any folder chosen via **Choose Config Folder…**)
- **Override**: `--config /path/to/config.json` or `SECRETAGENTPACER_CONFIG=/path/to/config.json`

Run `SecretAgentPacer --schema` (or `pacer --schema` on Windows after installing `SecretAgentPacer-windows-x64.msi`) to print the full Draft 2020-12 JSON Schema, and `--validate-config` / `--dump` to validate and test live fetches.

## Zero-Secrets Policy

`config.json` is strictly scanned before decoding. Any forbidden key name (`apiKey`, `token`, `secret`, `password`, `Authorization`, `cookie`, etc.) or inline token value (`sk-`, `ghp_`, `glsa_`, `Bearer `, JWT `eyJ...`, etc.) causes config loading and `--validate-config` to fail immediately.

Instead, reference credentials safely via `auth`:
- `tokenFile`: path to a `chmod 600` file containing only the raw secret
- `keychainAccount`: account name inside macOS Keychain (`com.earv1.SecretAgentPacer`) or Windows Credential Manager (`SecretAgentPacer/<account>`)
- `env`: environment variable name (Direct build)

**Web-only / desktop-app plans** (e.g. `claude.ai`, Claude Desktop, `chatgpt.com`): install and sign into the provider's official CLI (or use an official API-key `http` meter where available) rather than scraping browser cookies or desktop app credential databases.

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
| `grafana` | Yes | Yes | Query any Grafana datasource (PostgreSQL/TimescaleDB, Prometheus, InfluxDB, etc.) via `/api/ds/query` with custom SQL or PromQL and field mappings |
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

## Grafana Datasource Connector (`type: "grafana"`)

Query any Grafana datasource (PostgreSQL/TimescaleDB, Prometheus, InfluxDB, MySQL, etc.) through Grafana's `/api/ds/query` API. Multiple meters sharing the same Grafana URL, datasource, query, and auth automatically coalesce into a single HTTP request per refresh cycle.

### PostgreSQL / TimescaleDB Example (Custom SQL Table)

```json
{
  "id": "api-budget",
  "name": "API Weekly Budget",
  "source": {
    "type": "grafana",
    "url": "https://grafana.example.com",
    "datasourceUid": "pg-metrics",
    "datasourceType": "postgres",
    "rawSql": "SELECT sampled_at, service, used_percent, period_kind, resets_at FROM api_quota_metrics WHERE sampled_at >= '${from}' ORDER BY sampled_at ASC",
    "format": "table",
    "lookbackDays": 7,
    "grafanaFields": {
      "timestampColumn": "sampled_at",
      "valueColumn": "used_percent",
      "valueKind": "usedPercent",
      "resetTimeColumn": "resets_at",
      "labelColumn": "service",
      "windowKindColumn": "period_kind",
      "filterColumn": "service",
      "filterValue": "llm-gateway"
    },
    "auth": {
      "tokenFile": "~/.config/secretagentpacer/tokens/grafana"
    }
  }
}
```

### Prometheus Example (PromQL Time-Series)

```json
{
  "id": "claude-prom",
  "name": "Claude Weekly",
  "source": {
    "type": "grafana",
    "url": "https://grafana.example.com",
    "datasourceUid": "prometheus-main",
    "datasourceType": "prometheus",
    "expr": "ai_quota_remaining_percent{env=\"prod\"}",
    "format": "time_series",
    "lookbackDays": 7,
    "grafanaFields": {
      "valueKind": "remainingPercent",
      "metricLabels": { "provider": "anthropic" },
      "labelColumn": "window",
      "windowKindColumn": "window",
      "fixedWindowSeconds": 604800
    },
    "auth": {
      "keychainAccount": "grafana-service-account"
    }
  }
}
```

### Grafana Connector Reference

- `datasourceUid` (required): Grafana datasource UID.
- `datasourceType` (optional): Friendly alias (`postgres`, `prometheus`, `influxdb`, `mysql`, `mssql`, `loki`) or full Grafana plugin ID (defaults to `grafana-postgresql-datasource` for SQL and `prometheus` for `expr`).
- `rawSql` (optional): Custom SQL query template. Supports `${from}`, `${to}` (ISO-8601 UTC), `${fromEpoch}`, `${toEpoch}`, `${lookbackDays}`, and native Grafana macros such as `$__timeFilter(ts)`.
- `expr` (optional): PromQL, Flux, or generic query expression (mutually exclusive with `rawSql`).
- `format` (optional): `"table"` (default for SQL) or `"time_series"` (default for `expr`).
- `grafanaFields` (optional):
  - `timestampColumn` / `valueColumn`: Column or field names (auto-detected if omitted).
  - `valueKind`: `"usedPercent"` (default for custom queries), `"usedFraction"`, `"remainingPercent"`, or `"remainingFraction"`.
  - `resetTimeColumn`, `labelColumn`, `groupColumn`, `windowKindColumn`: Optional columns (SQL) or metric labels (time-series) for reset times, sub-window grouping (`others`), and window duration.
  - `filterColumn` + `filterValue` / `filterPrefix`: Client-side row/label filtering so multiple meters can share one coalesced query.
  - `metricLabels`: Key/value label matcher for Prometheus / time-series frames.
  - `fixedWindowSeconds`: Static fallback window duration in seconds (e.g. `604800` for 7 days).
- `auth`: Must use `tokenFile`, `keychainAccount`, or `env` (inline Grafana `glsa_` tokens are strictly rejected).
