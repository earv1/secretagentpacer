use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use url::Url;

use crate::models::MeterId;
use crate::thresholds::Thresholds;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ConfigError {
    #[error("Invalid config JSON: {0}")]
    InvalidJson(String),
    #[error("Config must not contain raw API keys, tokens, or secrets (found at {path}). Reference a token file, environment variable, or Keychain item instead.")]
    SecretNotAllowed { path: String },
    #[error("Unsupported config version {0} (expected 1).")]
    UnsupportedVersion(i64),
    #[error("Config validation failed: {}", .0.join("; "))]
    ValidationFailed(Vec<String>),
    #[error("Config I/O error: {0}")]
    IoError(String),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThresholdsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amber_projected: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red_projected: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red_used: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_after_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_elapsed_fraction: Option<f64>,
}

/// Safe indirection for HTTP authentication (never stores raw secrets in config.json).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HTTPAuthConfig {
    /// Header name to set (default: "Authorization").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// Prefix prepended to the resolved secret (default: "Bearer "). Use "" for raw header value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Path to a local chmod-600 file containing the token (trimmed of whitespace/newlines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_file: Option<String>,
    /// Environment variable name holding the token (Direct build).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// Account name stored in SecretAgentPacer's own OS credential store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keychain_account: Option<String>,
}

impl HTTPAuthConfig {
    pub fn effective_header(&self) -> &str {
        match self.header.as_deref().map(str::trim) {
            Some(h) if !h.is_empty() => h,
            _ => "Authorization",
        }
    }

    pub fn effective_prefix(&self) -> &str {
        self.prefix.as_deref().unwrap_or("Bearer ")
    }
}

/// Optional declarative JSONPath extraction map when an HTTP endpoint returns custom JSON
/// instead of the native PacerPayload format.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HTTPExtractConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_seconds: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_window_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_timestamps: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_values: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_values_are_remaining: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GrafanaValueKind {
    RemainingFraction,
    RemainingPercent,
    UsedPercent,
    UsedFraction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GrafanaQueryFormat {
    #[serde(rename = "table")]
    Table,
    #[serde(rename = "time_series")]
    TimeSeries,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrafanaFieldMapping {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_kind: Option<GrafanaValueKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_time_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_kind_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric_labels: Option<HashMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_window_seconds: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MeterSourceType {
    Claude,
    Codex,
    File,
    Http,
    Command,
    Script,
    Grafana,
    Demo,
}

impl MeterSourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::File => "file",
            Self::Http => "http",
            Self::Command => "command",
            Self::Script => "script",
            Self::Grafana => "grafana",
            Self::Demo => "demo",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeterSourceConfig {
    #[serde(rename = "type")]
    pub source_type: MeterSourceType,

    // Built-in Claude preset options (Direct build)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keychain_service: Option<String>,

    // Built-in Codex preset options (Direct build)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions_dir: Option<String>,

    // File source options
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,

    // HTTP source options
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<HashMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<HTTPAuthConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract: Option<HTTPExtractConfig>,

    // Command source options (Direct build)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,

    // User script options (App Store Sandbox + Direct via NSUserUnixTask)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<String>>,

    // Grafana datasource options
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datasource_uid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datasource_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_sql: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<GrafanaQueryFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grafana_fields: Option<GrafanaFieldMapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookback_days: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_note_minutes: Option<f64>,

    // Demo source options
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,

    // Shared options
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
}

impl MeterSourceConfig {
    pub fn new(source_type: MeterSourceType) -> Self {
        Self {
            source_type,
            credentials_path: None,
            keychain_service: None,
            auth_path: None,
            sessions_dir: None,
            path: None,
            url: None,
            method: None,
            headers: None,
            body: None,
            auth: None,
            extract: None,
            command: None,
            script: None,
            arguments: None,
            datasource_uid: None,
            datasource_type: None,
            table: None,
            bucket_prefix: None,
            bucket_id: None,
            raw_sql: None,
            expr: None,
            format: None,
            grafana_fields: None,
            lookback_days: None,
            stale_note_minutes: None,
            profile: None,
            timeout_seconds: None,
            source_label: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeterConfig {
    pub id: MeterId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    pub source: MeterSourceConfig,
}

impl MeterConfig {
    pub fn is_enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacerConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_interval_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thresholds: Option<ThresholdsConfig>,
    #[serde(default)]
    pub meters: Vec<MeterConfig>,
}

impl Default for PacerConfig {
    fn default() -> Self {
        Self::default_config(false)
    }
}

impl PacerConfig {
    pub const CURRENT_VERSION: i64 = 1;
    pub const CONFIG_ENV_VAR: &'static str = "SECRETAGENTPACER_CONFIG";

    pub fn is_enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    pub fn is_demo_mode(&self) -> bool {
        self.demo_mode.unwrap_or(false)
    }

    pub fn resolved_thresholds(&self) -> Thresholds {
        let mut t = Thresholds::default();
        if let Some(cfg) = &self.thresholds {
            if let Some(v) = cfg.amber_projected.filter(|v| *v > 0.0) {
                t.amber_projected = v;
            }
            if let Some(v) = cfg.red_projected.filter(|v| *v > 0.0) {
                t.red_projected = v;
            }
            if let Some(v) = cfg.red_used.filter(|v| *v > 0.0) {
                t.red_used = v;
            }
            if let Some(v) = cfg.stale_after_seconds.filter(|v| *v > 0.0) {
                t.stale_after = v;
            }
            if let Some(v) = cfg.min_elapsed_fraction.filter(|v| *v > 0.0 && *v <= 1.0) {
                t.min_elapsed_fraction = v;
            }
        }
        if let Some(v) = self.refresh_interval_seconds.filter(|v| *v >= 15.0) {
            t.refresh_interval = v;
        }
        t
    }

    pub fn effective_meters(&self) -> Vec<MeterConfig> {
        if !self.is_enabled() {
            return Vec::new();
        }
        if self.is_demo_mode() {
            return Self::demo_meters();
        }
        self.meters
            .iter()
            .filter(|m| m.is_enabled())
            .cloned()
            .collect()
    }

    pub fn displayed_all_meters(&self) -> Vec<MeterConfig> {
        if self.is_demo_mode() {
            Self::demo_meters()
        } else {
            self.meters.clone()
        }
    }

    pub fn demo_meters() -> Vec<MeterConfig> {
        let mut weekly = MeterSourceConfig::new(MeterSourceType::Demo);
        weekly.profile = Some("onPace".to_string());
        let mut sprint = MeterSourceConfig::new(MeterSourceType::Demo);
        sprint.profile = Some("ahead".to_string());
        let mut budget = MeterSourceConfig::new(MeterSourceType::Demo);
        budget.profile = Some("heavy".to_string());

        vec![
            MeterConfig {
                id: MeterId::new("demo-weekly"),
                name: "Claude Weekly (Demo)".to_string(),
                enabled: Some(true),
                source: weekly,
            },
            MeterConfig {
                id: MeterId::new("demo-sprint"),
                name: "Codex Sprint (Demo)".to_string(),
                enabled: Some(true),
                source: sprint,
            },
            MeterConfig {
                id: MeterId::new("demo-budget"),
                name: "API Budget (Demo)".to_string(),
                enabled: Some(true),
                source: budget,
            },
        ]
    }

    pub fn default_config(_sandboxed: bool) -> Self {
        let d = Thresholds::default();
        Self {
            version: Some(Self::CURRENT_VERSION),
            enabled: Some(true),
            demo_mode: Some(false),
            refresh_interval_seconds: Some(d.refresh_interval),
            thresholds: Some(ThresholdsConfig {
                amber_projected: Some(d.amber_projected),
                red_projected: Some(d.red_projected),
                red_used: Some(d.red_used),
                stale_after_seconds: Some(d.stale_after),
                min_elapsed_fraction: Some(d.min_elapsed_fraction),
            }),
            meters: Vec::new(),
        }
    }

    pub fn cli_config_path(
        arguments: &[String],
        sandboxed: bool,
        env_lookup: impl Fn(&str) -> Option<String>,
        home_dir: Option<&Path>,
    ) -> PathBuf {
        if let Some(idx) = arguments.iter().position(|a| a == "--config") {
            if let Some(raw) = arguments.get(idx + 1) {
                return Self::expand_path(raw, None, home_dir, &env_lookup);
            }
        }
        Self::default_path(sandboxed, env_lookup, home_dir)
    }

    pub fn default_path(
        sandboxed: bool,
        env_lookup: impl Fn(&str) -> Option<String>,
        home_dir: Option<&Path>,
    ) -> PathBuf {
        if let Some(override_path) = env_lookup(Self::CONFIG_ENV_VAR)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Self::expand_path(&override_path, None, home_dir, &env_lookup);
        }

        Self::standard_default_path(sandboxed, env_lookup, home_dir)
    }

    /// Default config path ignoring `--config` and `SECRETAGENTPACER_CONFIG` overrides.
    pub fn standard_default_path(
        sandboxed: bool,
        env_lookup: impl Fn(&str) -> Option<String>,
        home_dir: Option<&Path>,
    ) -> PathBuf {
        if cfg!(target_os = "windows") {
            if let Some(appdata) = env_lookup("APPDATA")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                return PathBuf::from(appdata)
                    .join("SecretAgentPacer")
                    .join("config.json");
            }
        }

        let home = home_dir
            .map(Path::to_path_buf)
            .or_else(|| env_lookup("HOME").map(PathBuf::from))
            .or_else(|| env_lookup("USERPROFILE").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));

        if sandboxed {
            return home
                .join("Library")
                .join("Application Support")
                .join("SecretAgentPacer")
                .join("config.json");
        }

        home.join(".config")
            .join("secretagentpacer")
            .join("config.json")
    }

    pub fn expand_path(
        raw: &str,
        relative_to: Option<&Path>,
        home_dir: Option<&Path>,
        env_lookup: &impl Fn(&str) -> Option<String>,
    ) -> PathBuf {
        let mut trimmed = raw.trim().to_string();
        if trimmed.contains("%APPDATA%") {
            if let Some(val) = env_lookup("APPDATA") {
                trimmed = trimmed.replace("%APPDATA%", &val);
            }
        }
        if trimmed.contains("%USERPROFILE%") {
            if let Some(val) = env_lookup("USERPROFILE") {
                trimmed = trimmed.replace("%USERPROFILE%", &val);
            }
        }
        if trimmed == "~" {
            return home_dir.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("~"));
        }
        if let Some(rest) = trimmed.strip_prefix("~/") {
            if let Some(home) = home_dir {
                return home.join(rest);
            }
        }
        let p = Path::new(&trimmed);
        if p.is_relative() {
            if let Some(base) = relative_to {
                return base.join(p);
            }
        }
        PathBuf::from(trimmed)
    }

    pub fn with_widget_enabled(&self, flag: bool) -> Self {
        let mut copy = self.clone();
        copy.enabled = Some(flag);
        copy
    }

    pub fn with_demo_mode(&self, flag: bool) -> Self {
        let mut copy = self.clone();
        copy.demo_mode = Some(flag);
        copy
    }

    pub fn with_meter_enabled(&self, flag: bool, id: &MeterId) -> Self {
        let mut copy = self.clone();
        if let Some(m) = copy.meters.iter_mut().find(|m| &m.id == id) {
            m.enabled = Some(flag);
        }
        copy
    }

    pub fn upserting_meter(&self, meter: MeterConfig) -> Self {
        let mut copy = self.clone();
        if let Some(existing) = copy.meters.iter_mut().find(|m| m.id == meter.id) {
            *existing = meter;
        } else {
            copy.meters.push(meter);
        }
        copy
    }

    pub fn load(path: &Path, sandboxed: bool) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default_config(sandboxed));
        }
        let bytes = fs::read(path).map_err(|e| ConfigError::IoError(e.to_string()))?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, ConfigError> {
        let root: Value =
            serde_json::from_slice(bytes).map_err(|e| ConfigError::InvalidJson(e.to_string()))?;
        if !root.is_object() {
            return Err(ConfigError::InvalidJson(
                "Root value must be a JSON object".to_string(),
            ));
        }

        // Strict zero-inline-secrets scan BEFORE decoding.
        Self::reject_secrets(&root, "$")?;

        let config: PacerConfig =
            serde_json::from_slice(bytes).map_err(|e| ConfigError::InvalidJson(e.to_string()))?;

        if let Some(v) = config.version {
            if v != Self::CURRENT_VERSION {
                return Err(ConfigError::UnsupportedVersion(v));
            }
        }
        Ok(config)
    }

    pub fn validate(&self, sandboxed: bool) -> Vec<String> {
        let mut issues = Vec::new();
        if let Some(v) = self.version {
            if v != Self::CURRENT_VERSION {
                issues.push(format!(
                    "Unsupported version {} (expected {})",
                    v,
                    Self::CURRENT_VERSION
                ));
            }
        }
        if let Some(r) = self.refresh_interval_seconds {
            if r < 15.0 {
                issues.push("refreshIntervalSeconds must be >= 15".to_string());
            }
        }

        let mut seen_ids = HashSet::new();
        for (idx, meter) in self.meters.iter().enumerate() {
            let raw_id = meter.id.as_str().trim();
            if raw_id.is_empty() {
                issues.push(format!("meters[{idx}].id must not be empty"));
            } else if !seen_ids.insert(raw_id.to_string()) {
                issues.push(format!("Duplicate meter id \"{raw_id}\""));
            }
            if meter.name.trim().is_empty() {
                issues.push(format!("meters[{idx}].name must not be empty"));
            }

            let src = &meter.source;
            match src.source_type {
                MeterSourceType::Claude | MeterSourceType::Codex => {
                    if sandboxed {
                        issues.push(format!(
                            "Meter \"{raw_id}\" uses preset \"{}\" which requires the Direct build; in the Mac App Store sandbox use \"http\", \"file\", or \"script\"",
                            src.source_type.as_str()
                        ));
                    }
                }
                MeterSourceType::Command => {
                    if sandboxed {
                        issues.push(format!(
                            "Meter \"{raw_id}\" uses \"command\" which requires the Direct build; in the Mac App Store sandbox use \"script\" (Application Scripts) instead"
                        ));
                    } else if src.command.as_ref().is_none_or(|c| c.is_empty()) {
                        issues.push(format!(
                            "Meter \"{raw_id}\" source.command must be a non-empty array"
                        ));
                    }
                }
                MeterSourceType::File => {
                    let p = src.path.as_deref().unwrap_or("").trim();
                    if p.is_empty() {
                        issues.push(format!(
                            "Meter \"{raw_id}\" source.path must not be empty"
                        ));
                    }
                }
                MeterSourceType::Http => {
                    let u = src.url.as_deref().unwrap_or("").trim();
                    let valid_url = Url::parse(u)
                        .ok()
                        .filter(|parsed| {
                            matches!(parsed.scheme(), "http" | "https")
                                && parsed.host_str().is_some()
                        })
                        .is_some();
                    if !valid_url {
                        issues.push(format!(
                            "Meter \"{raw_id}\" source.url must be a valid http(s) URL"
                        ));
                    } else if let Some(m) = src.method.as_deref() {
                        let upper = m.to_uppercase();
                        if upper != "GET" && upper != "POST" {
                            issues.push(format!(
                                "Meter \"{raw_id}\" source.method must be GET or POST"
                            ));
                        }
                    }
                }
                MeterSourceType::Script => {
                    let s = src.script.as_deref().unwrap_or("").trim();
                    if s.is_empty() || s.contains('/') || s.contains('\\') || s.contains("..") {
                        issues.push(format!(
                            "Meter \"{raw_id}\" source.script must be a filename inside Application Scripts (no path separators)"
                        ));
                    }
                }
                MeterSourceType::Grafana => {
                    let u = src.url.as_deref().unwrap_or("").trim();
                    let valid_url = Url::parse(u)
                        .ok()
                        .filter(|parsed| {
                            matches!(parsed.scheme(), "http" | "https")
                                && parsed.host_str().is_some()
                        })
                        .is_some();
                    if !valid_url {
                        issues.push(format!(
                            "Meter \"{raw_id}\" source.url must be a valid http(s) URL"
                        ));
                    } else {
                        let uid = src.datasource_uid.as_deref().unwrap_or("").trim();
                        if uid.is_empty() {
                            issues.push(format!(
                                "Meter \"{raw_id}\" source.datasourceUid must not be empty"
                            ));
                        }
                        let raw_sql = src.raw_sql.as_deref().unwrap_or("").trim();
                        let expr = src.expr.as_deref().unwrap_or("").trim();
                        if !raw_sql.is_empty() && !expr.is_empty() {
                            issues.push(format!(
                                "Meter \"{raw_id}\" cannot set both source.rawSql and source.expr"
                            ));
                        }
                        let is_custom_query = !raw_sql.is_empty() || !expr.is_empty();
                        if !is_custom_query {
                            let prefix = src.bucket_prefix.as_deref().unwrap_or("").trim();
                            let exact_id = src.bucket_id.as_deref().unwrap_or("").trim();
                            if prefix.is_empty() && exact_id.is_empty() {
                                issues.push(format!(
                                    "Meter \"{raw_id}\" must set source.rawSql, source.expr, source.bucketPrefix, or source.bucketId"
                                ));
                            }
                            if let Some(raw_table) = src.table.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                if !Self::is_safe_sql_identifier(raw_table) {
                                    issues.push(format!(
                                        "Meter \"{raw_id}\" source.table must be a valid SQL identifier (letters, digits, underscores, dots)"
                                    ));
                                }
                            }
                        }
                        if let Some(fixed_window) = src.grafana_fields.as_ref().and_then(|f| f.fixed_window_seconds) {
                            if fixed_window <= 0.0 {
                                issues.push(format!(
                                    "Meter \"{raw_id}\" source.grafanaFields.fixedWindowSeconds must be > 0"
                                ));
                            }
                        }
                        if let Some(days) = src.lookback_days {
                            if !(1..=30).contains(&days) {
                                issues.push(format!(
                                    "Meter \"{raw_id}\" source.lookbackDays must be between 1 and 30"
                                ));
                            }
                        }
                        if let Some(stale_mins) = src.stale_note_minutes {
                            if stale_mins < 0.0 {
                                issues.push(format!(
                                    "Meter \"{raw_id}\" source.staleNoteMinutes must be >= 0"
                                ));
                            }
                        }
                    }
                }
                MeterSourceType::Demo => {}
            }
        }
        issues
    }

    pub fn is_safe_sql_identifier(raw: &str) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return false;
        }
        let parts: Vec<&str> = trimmed.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return false;
        }
        for part in parts {
            let mut chars = part.chars();
            let Some(first) = chars.next() else {
                return false;
            };
            if !first.is_ascii() || (!first.is_ascii_alphabetic() && first != '_') {
                return false;
            }
            if !part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return false;
            }
        }
        true
    }

    pub fn encode_pretty(&self) -> Result<String, ConfigError> {
        let mut s = serde_json::to_string_pretty(self)
            .map_err(|e| ConfigError::InvalidJson(e.to_string()))?;
        if !s.ends_with('\n') {
            s.push('\n');
        }
        Ok(s)
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let pretty = self.encode_pretty()?;
        // Double-check our own serialization passes the secret guard.
        Self::parse(pretty.as_bytes())?;

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| ConfigError::IoError(e.to_string()))?;
        }

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.json");
        let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
        fs::write(&tmp_path, pretty.as_bytes()).map_err(|e| ConfigError::IoError(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp_path, path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            ConfigError::IoError(e.to_string())
        })?;
        Ok(())
    }

    // MARK: - Strict Secret Rejection

    const ALLOWED_INDIRECT_KEYS: &'static [&'static str] = &[
        "tokenfile",
        "keychainservice",
        "keychainaccount",
        "authpath",
        "credentialspath",
        "sessionsdir",
        "header",
        "prefix",
        "env",
    ];

    const FORBIDDEN_KEY_NAMES: &'static [&'static str] = &[
        "apikey",
        "api_key",
        "token",
        "accesstoken",
        "access_token",
        "refreshtoken",
        "refresh_token",
        "secret",
        "clientsecret",
        "client_secret",
        "password",
        "passwd",
        "bearer",
        "authorization",
        "cookie",
        "privatekey",
        "private_key",
        "sessionkey",
        "session_key",
    ];

    fn reject_secrets(value: &Value, path: &str) -> Result<(), ConfigError> {
        match value {
            Value::Object(map) => {
                for (raw_key, child) in map {
                    let norm = raw_key.to_lowercase().replace('-', "");
                    let child_path = format!("{path}.{raw_key}");
                    if !Self::ALLOWED_INDIRECT_KEYS.contains(&norm.as_str())
                        && (Self::FORBIDDEN_KEY_NAMES.contains(&norm.as_str())
                            || norm.ends_with("apikey")
                            || norm.ends_with("secret")
                            || norm.ends_with("password")
                            || norm.ends_with("token"))
                    {
                        return Err(ConfigError::SecretNotAllowed { path: child_path });
                    }
                    if norm == "headers" {
                        if let Some(headers) = child.as_object() {
                            Self::reject_secret_headers(headers, &child_path)?;
                        }
                    }
                    if norm.ends_with("url") {
                        if let Some(url_str) = child.as_str() {
                            if Self::url_carries_credentials(url_str) {
                                return Err(ConfigError::SecretNotAllowed { path: child_path });
                            }
                        }
                    }
                    Self::reject_secrets(child, &child_path)?;
                }
            }
            Value::Array(arr) => {
                for (idx, child) in arr.iter().enumerate() {
                    Self::reject_secrets(child, &format!("{path}[{idx}]"))?;
                }
            }
            Value::String(s) => {
                if Self::looks_like_inline_secret(s) {
                    return Err(ConfigError::SecretNotAllowed {
                        path: path.to_string(),
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn reject_secret_headers(
        headers: &serde_json::Map<String, Value>,
        path: &str,
    ) -> Result<(), ConfigError> {
        const FRAGMENTS: &[&str] = &["key", "auth", "token", "secret"];
        for (name, value) in headers {
            let lower = name.to_lowercase();
            if !FRAGMENTS.iter().any(|f| lower.contains(f)) {
                continue;
            }
            if let Some(s) = value.as_str() {
                if s.trim().is_empty() {
                    continue;
                }
            }
            return Err(ConfigError::SecretNotAllowed {
                path: format!("{path}.{name}"),
            });
        }
        Ok(())
    }

    pub fn url_carries_credentials(url_str: &str) -> bool {
        const SECRET_QUERY_PARAMS: &[&str] = &[
            "api_key",
            "apikey",
            "token",
            "access_token",
            "secret",
            "auth",
            "key",
            "password",
            "client_secret",
        ];
        let Ok(parsed) = Url::parse(url_str.trim()) else {
            return false;
        };
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return true;
        }
        for (name, _) in parsed.query_pairs() {
            if SECRET_QUERY_PARAMS.contains(&name.to_lowercase().as_str()) {
                return true;
            }
        }
        false
    }

    pub fn looks_like_inline_secret(value: &str) -> bool {
        let trimmed = value.trim();
        if trimmed.len() < 8 {
            return false;
        }

        const PREFIXES: &[&str] = &[
            "sk-", "sk_live_", "sk_test_", "pk_live_", "ghp_", "gho_", "ghu_", "ghs_", "glsa_",
            "xoxb-", "xoxp-", "AIza", "AKIA",
        ];
        if PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
            return true;
        }

        for (prefix, min_payload) in [("Bearer ", 12usize), ("Basic ", 16usize)] {
            if let Some(payload) = trimmed.strip_prefix(prefix) {
                if payload.len() >= min_payload && !payload.chars().any(char::is_whitespace) {
                    return true;
                }
            }
        }

        if trimmed.starts_with("eyJ") {
            let parts: Vec<&str> = trimmed.split('.').collect();
            if parts.len() == 3 && parts[0].len() >= 10 && parts[1].len() >= 10 {
                return true;
            }
        }
        false
    }

    pub fn json_schema() -> &'static str {
        r##"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://github.com/earv1/secretagentpacer/schemas/config.v1.json",
  "title": "SecretAgentPacer Config",
  "description": "Configuration for SecretAgentPacer menu bar burn-down graphs. Raw secrets/tokens are strictly rejected; use tokenFile, env, or keychainAccount.",
  "type": "object",
  "properties": {
    "version": { "type": "integer", "const": 1 },
    "enabled": { "type": "boolean", "default": true },
    "demoMode": { "type": "boolean", "default": false },
    "refreshIntervalSeconds": { "type": "number", "minimum": 15, "default": 300 },
    "thresholds": {
      "type": "object",
      "properties": {
        "amberProjected": { "type": "number", "default": 60 },
        "redProjected": { "type": "number", "default": 100 },
        "redUsed": { "type": "number", "default": 90 },
        "staleAfterSeconds": { "type": "number", "default": 1800 },
        "minElapsedFraction": { "type": "number", "minimum": 0.001, "maximum": 1, "default": 0.05 }
      }
    },
    "meters": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["id", "name", "source"],
        "properties": {
          "id": { "type": "string", "minLength": 1 },
          "name": { "type": "string", "minLength": 1 },
          "enabled": { "type": "boolean", "default": true },
          "source": {
            "type": "object",
            "required": ["type"],
            "properties": {
              "type": { "enum": ["claude", "codex", "file", "http", "command", "script", "grafana", "demo"] },
              "credentialsPath": { "type": "string" },
              "keychainService": { "type": "string" },
              "authPath": { "type": "string" },
              "sessionsDir": { "type": "string" },
              "path": { "type": "string", "description": "JSON file path emitting a PacerPayload" },
              "url": { "type": "string", "format": "uri" },
              "method": { "enum": ["GET", "POST"], "default": "GET" },
              "headers": { "type": "object", "additionalProperties": { "type": "string" } },
              "body": { "type": "string" },
              "auth": {
                "type": "object",
                "properties": {
                  "header": { "type": "string", "default": "Authorization" },
                  "prefix": { "type": "string", "default": "Bearer " },
                  "tokenFile": { "type": "string", "description": "Path to chmod 600 file holding the token" },
                  "env": { "type": "string", "description": "Environment variable name (Direct build)" },
                  "keychainAccount": { "type": "string", "description": "Account in SecretAgentPacer Keychain service" }
                }
              },
              "extract": {
                "type": "object",
                "description": "JSONPath dot/bracket paths when HTTP response is not already a PacerPayload",
                "properties": {
                  "usedPercent": { "type": "string" },
                  "remainingPercent": { "type": "string" },
                  "used": { "type": "string" },
                  "limit": { "type": "string" },
                  "percentScale": { "type": "number", "default": 1 },
                  "windowSeconds": { "type": "string" },
                  "fixedWindowSeconds": { "type": "number" },
                  "resetsAt": { "type": "string" },
                  "observedAt": { "type": "string" },
                  "detail": { "type": "string" },
                  "note": { "type": "string" },
                  "historyTimestamps": { "type": "string" },
                  "historyValues": { "type": "string" },
                  "historyValuesAreRemaining": { "type": "boolean" }
                }
              },
              "command": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
              "script": { "type": "string", "description": "Filename inside ~/Library/Application Scripts/com.earv1.SecretAgentPacer/" },
              "arguments": { "type": "array", "items": { "type": "string" } },
              "datasourceUid": { "type": "string", "description": "Grafana datasource UID for type=grafana" },
              "datasourceType": { "type": "string", "description": "Grafana datasource type (e.g. 'postgres', 'prometheus', 'influxdb', 'grafana-postgresql-datasource')" },
              "rawSql": { "type": "string", "description": "Custom SQL query template for SQL datasources (supports ${from}, ${to}, ${fromEpoch}, ${toEpoch}, ${lookbackDays}, and Grafana $__timeFilter macros)" },
              "expr": { "type": "string", "description": "PromQL, Flux, or generic query expression for time-series datasources" },
              "format": { "enum": ["table", "time_series"], "description": "Grafana query response format (defaults to 'table' for SQL and 'time_series' for expr)" },
              "grafanaFields": {
                "type": "object",
                "description": "Column and frame field mapping for custom Grafana queries",
                "properties": {
                  "timestampColumn": { "type": "string" },
                  "valueColumn": { "type": "string" },
                  "valueKind": { "enum": ["remainingFraction", "remainingPercent", "usedPercent", "usedFraction"] },
                  "resetTimeColumn": { "type": "string" },
                  "labelColumn": { "type": "string" },
                  "groupColumn": { "type": "string" },
                  "windowKindColumn": { "type": "string" },
                  "filterColumn": { "type": "string" },
                  "filterValue": { "type": "string" },
                  "filterPrefix": { "type": "string" },
                  "metricLabels": { "type": "object", "additionalProperties": { "type": "string" } },
                  "fixedWindowSeconds": { "type": "number", "exclusiveMinimum": 0 }
                }
              },
              "table": { "type": "string", "description": "SQL table name for default table query mode" },
              "bucketPrefix": { "type": "string", "description": "Filter rows/series by bucket/label prefix" },
              "bucketId": { "type": "string", "description": "Exact bucket/label ID to match" },
              "lookbackDays": { "type": "integer", "minimum": 1, "maximum": 30, "default": 8 },
              "staleNoteMinutes": { "type": "number", "minimum": 0, "default": 45 },
              "profile": { "enum": ["onPace", "ahead", "heavy"] },
              "timeoutSeconds": { "type": "number", "default": 20 },
              "sourceLabel": { "type": "string" }
            }
          }
        }
      }
    }
  },
  "$defs": {
    "PacerPayload": {
      "title": "Universal PacerPayload JSON",
      "description": "JSON printed by command/script or stored in file/http response",
      "type": "object",
      "properties": {
        "usedPercent": { "type": "number", "description": "0..100 (or provide remainingPercent, or used + limit)" },
        "remainingPercent": { "type": "number" },
        "used": { "type": "number" },
        "limit": { "type": "number" },
        "windowSeconds": { "type": "number", "description": "e.g. 604800 for 7d, 18000 for 5h" },
        "resetsAt": { "type": ["string", "number"], "description": "ISO-8601 timestamp or Unix epoch seconds/ms" },
        "observedAt": { "type": ["string", "number"] },
        "detail": { "type": "string" },
        "source": { "type": "string" },
        "note": { "type": "string" },
        "others": {
          "type": "array",
          "items": {
            "type": "object",
            "required": ["label"],
            "properties": {
              "label": { "type": "string" },
              "usedPercent": { "type": "number" },
              "remainingPercent": { "type": "number" },
              "resetsAt": { "type": ["string", "number"] }
            }
          }
        },
        "history": {
          "type": "array",
          "items": {
            "type": "object",
            "required": ["timestamp"],
            "properties": {
              "timestamp": { "type": ["string", "number"] },
              "usedPercent": { "type": "number" },
              "remainingPercent": { "type": "number" }
            }
          }
        }
      }
    }
  }
}
"##
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_direct_and_sandboxed() {
        for sandboxed in [false, true] {
            let cfg = PacerConfig::default_config(sandboxed);
            assert!(cfg.is_enabled());
            assert!(!cfg.is_demo_mode());
            assert!(cfg.meters.is_empty());
            assert!(cfg.effective_meters().is_empty());
            assert_eq!(cfg.resolved_thresholds().red_projected, 100.0);
            assert!(cfg.validate(sandboxed).is_empty());
        }
    }

    #[test]
    fn rejects_forbidden_secret_key_names() {
        let payloads = [
            r#"{"version":1,"apiKey":"not-even-a-token","meters":[]}"#,
            r#"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","headers":{"Authorization":"foo"}}}]}"#,
            r#"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","auth":{"token":"abc"}}}]}"#,
            r#"{"version":1,"client_secret":"xyz","meters":[]}"#,
        ];
        for json in payloads {
            assert!(matches!(
                PacerConfig::parse(json.as_bytes()),
                Err(ConfigError::SecretNotAllowed { .. })
            ));
        }
    }

    #[test]
    fn rejects_inline_token_values_including_jwt_and_grafana() {
        let fake_jwt =
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signature123";
        let payloads = [
            r#"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","body":"sk-proj-1234567890"}}]}"#.to_string(),
            r#"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","body":"glsa_abcdefghijklmnop"}}]}"#.to_string(),
            r#"{"version":1,"meters":[{"id":"a","name":"A","source":{"type":"http","url":"https://example.com","body":"Bearer mysecrettoken"}}]}"#.to_string(),
            format!(r#"{{"version":1,"meters":[{{"id":"a","name":"A","source":{{"type":"http","url":"https://example.com","body":"{fake_jwt}"}}}}]}}"#),
        ];
        for json in payloads {
            assert!(matches!(
                PacerConfig::parse(json.as_bytes()),
                Err(ConfigError::SecretNotAllowed { .. })
            ));
        }
    }

    #[test]
    fn rejects_url_credentials_and_secret_query_params_and_headers() {
        let urls = [
            "https://user:pass@example.com/usage",
            "https://user@example.com/usage",
            "https://example.com/usage?api_key=abc",
            "https://example.com/usage?x=1&access_token=abc",
            "https://example.com/usage?Token=abc",
            "https://example.com/usage?client_secret=abc",
        ];
        for url in urls {
            let json = format!(r#"{{"version":1,"meters":[{{"id":"m","name":"M","source":{{"type":"http","url":"{url}"}}}}]}}"#);
            assert!(matches!(
                PacerConfig::parse(json.as_bytes()),
                Err(ConfigError::SecretNotAllowed { .. })
            ));
        }

        let ok_url = r#"{"version":1,"meters":[{"id":"m","name":"M","source":{"type":"http","url":"https://example.com/usage?window=7d"}}]}"#;
        assert!(PacerConfig::parse(ok_url.as_bytes()).is_ok());

        for header in ["X-Api-Key", "X-Auth", "X-Token", "My-Secret", "Authorization"] {
            let json = format!(r#"{{"version":1,"meters":[{{"id":"m","name":"M","source":{{"type":"http","url":"https://example.com","headers":{{"{header}":"abc123"}}}}}}]}}"#);
            assert!(matches!(
                PacerConfig::parse(json.as_bytes()),
                Err(ConfigError::SecretNotAllowed { .. })
            ));
        }

        let ok_headers = r#"{"version":1,"meters":[{"id":"m","name":"M","source":{"type":"http","url":"https://example.com","headers":{"Accept":"application/json","X-Team":"core"}}}]}"#;
        assert!(PacerConfig::parse(ok_headers.as_bytes()).is_ok());
    }

    #[test]
    fn basic_plan_meter_name_is_not_rejected_but_real_secrets_are() {
        let ok = r#"{"version":1,"meters":[{"id":"m","name":"Basic plan","source":{"type":"file","path":"feeds/a.json"}}]}"#;
        let cfg = PacerConfig::parse(ok.as_bytes()).unwrap();
        assert_eq!(cfg.meters[0].name, "Basic plan");
        assert!(!PacerConfig::looks_like_inline_secret("Basic plan usage this month"));
        assert!(!PacerConfig::looks_like_inline_secret("Bearer of bad news"));
        assert!(PacerConfig::looks_like_inline_secret("Bearer supersecrettoken"));
        assert!(PacerConfig::looks_like_inline_secret("Basic dXNlcjpwYXNzd29yZDEyMzQ="));
    }

    #[test]
    fn sandbox_validation_blocks_claude_codex_command_and_escaping_script() {
        let mut s_script = MeterSourceConfig::new(MeterSourceType::Script);
        s_script.script = Some("../escape.sh".to_string());
        let cfg = PacerConfig {
            meters: vec![
                MeterConfig {
                    id: MeterId::claude(),
                    name: "Claude".to_string(),
                    enabled: Some(true),
                    source: MeterSourceConfig::new(MeterSourceType::Claude),
                },
                MeterConfig {
                    id: MeterId::new("cmd"),
                    name: "Cmd".to_string(),
                    enabled: Some(true),
                    source: MeterSourceConfig::new(MeterSourceType::Command),
                },
                MeterConfig {
                    id: MeterId::new("scr"),
                    name: "BadScript".to_string(),
                    enabled: Some(true),
                    source: s_script,
                },
            ],
            ..PacerConfig::default_config(true)
        };
        assert_eq!(cfg.validate(true).len(), 3);
    }

    #[test]
    fn schema_is_valid_json() {
        let val: Value = serde_json::from_str(PacerConfig::json_schema()).unwrap();
        assert!(val.get("$schema").is_some());
        assert!(val.get("$defs").is_some());
    }

    #[test]
    fn validates_all_example_configs() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let examples_dir = manifest_dir.join("../../packaging/examples");
        let direct = PacerConfig::load(&examples_dir.join("direct-claude-codex.json"), false).unwrap();
        assert!(direct.validate(false).is_empty());

        let sandbox = PacerConfig::load(&examples_dir.join("sandbox-appstore.json"), true).unwrap();
        assert!(sandbox.validate(true).is_empty());

        let universal =
            PacerConfig::load(&examples_dir.join("universal-http-file-command.json"), false).unwrap();
        assert!(universal.validate(false).is_empty());
    }

    #[test]
    fn round_trip_save_and_load() {
        let tmp = std::env::temp_dir().join(format!("sap-cfg-{}", std::process::id()));
        let path = tmp.join("config.json");
        let cfg = PacerConfig {
            meters: vec![
                MeterConfig {
                    id: MeterId::claude(),
                    name: "Claude".to_string(),
                    enabled: Some(true),
                    source: MeterSourceConfig::new(MeterSourceType::Claude),
                },
                MeterConfig {
                    id: MeterId::codex(),
                    name: "ChatGPT (Codex)".to_string(),
                    enabled: Some(true),
                    source: MeterSourceConfig::new(MeterSourceType::Codex),
                },
            ],
            ..PacerConfig::default_config(false)
        }
        .with_meter_enabled(false, &MeterId::claude());
        cfg.save(&path).unwrap();
        let loaded = PacerConfig::load(&path, false).unwrap();
        assert_eq!(loaded, cfg);
        assert_eq!(
            loaded.effective_meters().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["codex"]
        );
        let _ = fs::remove_dir_all(&tmp);
    }
}
