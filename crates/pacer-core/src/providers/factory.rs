use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use url::Url;

use crate::config::{GrafanaQueryFormat, HTTPAuthConfig, MeterConfig, MeterSourceType, PacerConfig};
use crate::models::{MeterId, UsageSnapshot};
use crate::presets::claude::ClaudeProvider;
use crate::presets::codex::CodexProvider;
use crate::providers::command::CommandProvider;
use crate::providers::credentials::{CredentialStore, OsCredentialStore, default_home_dir};
use crate::providers::demo::DemoProvider;
use crate::providers::file::FileProvider;
use crate::providers::grafana::{
    CoalescingGrafanaClient, GrafanaProvider, GrafanaQuerying, HTTPGrafanaClient,
    is_safe_sql_identifier,
};
use crate::providers::http::HTTPProvider;
use crate::providers::http_client::{HttpTransport, ReqwestTransport};
use crate::providers::process::{ProcessRunner, TokioProcessRunner};
use crate::providers::script::ScriptProvider;
use crate::providers::script_runner::{DirectScriptRunner, ScriptRunner};
use crate::providers::{ProviderError, UsageProvider};
use crate::thresholds::Thresholds;

pub struct InvalidMeterProvider {
    pub meter_id: MeterId,
    pub message: String,
}

impl InvalidMeterProvider {
    pub fn new(meter_id: MeterId, message: impl Into<String>) -> Self {
        Self {
            meter_id,
            message: message.into(),
        }
    }
}

#[async_trait]
impl UsageProvider for InvalidMeterProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, _now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        Err(ProviderError::NotConfigured(self.message.clone()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct GrafanaClientKey {
    base_url: String,
    datasource_uid: String,
    datasource_type: String,
    table: String,
    raw_sql: Option<String>,
    expr: Option<String>,
    format: Option<GrafanaQueryFormat>,
    auth_key: Option<String>,
    timeout_ms: u64,
}

#[derive(Clone)]
pub struct ProviderFactoryContext {
    pub config_base_dir: Option<PathBuf>,
    pub sandboxed: bool,
    pub home: PathBuf,
    pub thresholds: Thresholds,
    pub local_offset_secs: i32,
    pub runner: Arc<dyn ProcessRunner>,
    pub transport: Arc<dyn HttpTransport>,
    pub creds: Arc<dyn CredentialStore>,
    pub script_runner: Arc<dyn ScriptRunner>,
    grafana_clients: Arc<Mutex<HashMap<GrafanaClientKey, Arc<CoalescingGrafanaClient>>>>,
}

impl ProviderFactoryContext {
    pub fn new(
        config_base_dir: Option<PathBuf>,
        sandboxed: bool,
        thresholds: Thresholds,
    ) -> Self {
        let runner: Arc<dyn ProcessRunner> = Arc::new(TokioProcessRunner);
        let scripts_dir = default_scripts_dir();
        let script_runner: Arc<dyn ScriptRunner> =
            Arc::new(DirectScriptRunner::new(scripts_dir, runner.clone()));
        Self {
            config_base_dir,
            sandboxed,
            home: default_home_dir(),
            thresholds,
            local_offset_secs: 0,
            runner,
            transport: Arc::new(ReqwestTransport::new()),
            creds: Arc::new(OsCredentialStore),
            script_runner,
            grafana_clients: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_script_runner(mut self, script_runner: Arc<dyn ScriptRunner>) -> Self {
        self.script_runner = script_runner;
        self
    }

    pub fn with_transport(mut self, transport: Arc<dyn HttpTransport>) -> Self {
        self.transport = transport;
        self
    }

    pub fn with_process_runner(mut self, runner: Arc<dyn ProcessRunner>) -> Self {
        self.runner = runner;
        self
    }

    pub fn with_credentials(mut self, creds: Arc<dyn CredentialStore>) -> Self {
        self.creds = creds;
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub fn coalesced_grafana_client(
        &self,
        base_url: &str,
        datasource_uid: &str,
        datasource_type: &str,
        table: &str,
        raw_sql: Option<&str>,
        expr: Option<&str>,
        format: Option<GrafanaQueryFormat>,
        auth: Option<&HTTPAuthConfig>,
        timeout: Duration,
    ) -> Arc<CoalescingGrafanaClient> {
        let normalized_url = HTTPGrafanaClient::normalize_base_url(base_url);
        let auth_key = auth.and_then(|a| serde_json::to_string(a).ok());
        let key = GrafanaClientKey {
            base_url: normalized_url.clone(),
            datasource_uid: datasource_uid.to_string(),
            datasource_type: datasource_type.to_string(),
            table: table.to_string(),
            raw_sql: raw_sql.map(str::to_string),
            expr: expr.map(str::to_string),
            format,
            auth_key,
            timeout_ms: timeout.as_millis() as u64,
        };

        let mut guard = self
            .grafana_clients
            .lock()
            .expect("grafana_clients mutex poisoned");
        if let Some(existing) = guard.get(&key) {
            return existing.clone();
        }

        let underlying: Arc<dyn GrafanaQuerying> = Arc::new(HTTPGrafanaClient::new(
            &normalized_url,
            datasource_uid,
            Some(datasource_type),
            Some(table),
            raw_sql,
            expr,
            format,
            auth.cloned(),
            timeout,
            self.config_base_dir.clone(),
            Some(self.home.clone()),
            self.transport.clone(),
            self.creds.clone(),
        ));
        let coalesced = Arc::new(CoalescingGrafanaClient::new(
            underlying,
            Duration::from_secs(5),
        ));
        guard.insert(key, coalesced.clone());
        coalesced
    }
}

pub fn default_scripts_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        default_home_dir()
            .join("Library")
            .join("Application Scripts")
            .join("com.earv1.SecretAgentPacer")
    }
    #[cfg(not(target_os = "macos"))]
    {
        default_home_dir()
            .join(".config")
            .join("secretagentpacer")
            .join("scripts")
    }
}

#[derive(Default, Clone, Copy)]
pub struct ProviderFactory;

impl ProviderFactory {
    pub fn make_provider(
        &self,
        meter: &MeterConfig,
        ctx: &ProviderFactoryContext,
    ) -> Arc<dyn UsageProvider> {
        let src = &meter.source;
        match src.source_type {
            MeterSourceType::Demo => Arc::new(DemoProvider::new(
                meter.id.clone(),
                src.profile.as_deref().unwrap_or("onPace"),
            )),
            MeterSourceType::File => {
                let raw_path = src.path.as_deref().map(str::trim).unwrap_or("");
                if raw_path.is_empty() {
                    return Arc::new(InvalidMeterProvider::new(
                        meter.id.clone(),
                        format!("Meter \"{}\" is missing file source.path", meter.id.as_str()),
                    ));
                }
                let env_fn = |k: &str| std::env::var(k).ok();
                let resolved = PacerConfig::expand_path(
                    raw_path,
                    ctx.config_base_dir.as_deref(),
                    Some(&ctx.home),
                    &env_fn,
                );
                Arc::new(FileProvider::new(
                    meter.id.clone(),
                    resolved,
                    src.source_label.as_deref().unwrap_or("file"),
                ))
            }
            MeterSourceType::Http => {
                let raw_url = src.url.as_deref().map(str::trim).unwrap_or("");
                let Ok(parsed) = Url::parse(raw_url) else {
                    return Arc::new(InvalidMeterProvider::new(
                        meter.id.clone(),
                        format!("Meter \"{}\" has an invalid http source.url", meter.id.as_str()),
                    ));
                };
                if parsed.scheme() != "https" && parsed.scheme() != "http" {
                    return Arc::new(InvalidMeterProvider::new(
                        meter.id.clone(),
                        format!("Meter \"{}\" has an invalid http source.url", meter.id.as_str()),
                    ));
                }
                if parsed.host_str().is_none() {
                    return Arc::new(InvalidMeterProvider::new(
                        meter.id.clone(),
                        format!("Meter \"{}\" has an invalid http source.url", meter.id.as_str()),
                    ));
                }
                Arc::new(HTTPProvider {
                    meter_id: meter.id.clone(),
                    url: parsed,
                    method: src
                        .method
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("GET")
                        .to_ascii_uppercase(),
                    headers: src.headers.clone().unwrap_or_default(),
                    body: src.body.as_ref().map(|b| b.as_bytes().to_vec()),
                    auth: src.auth.clone(),
                    extract: src.extract.clone(),
                    timeout: Duration::from_secs_f64(src.timeout_seconds.unwrap_or(15.0).max(1.0)),
                    source_label: src
                        .source_label
                        .as_deref()
                        .unwrap_or("http")
                        .to_string(),
                    base_dir: ctx.config_base_dir.clone(),
                    home: Some(ctx.home.clone()),
                    transport: ctx.transport.clone(),
                    creds: ctx.creds.clone(),
                    env_override: None,
                })
            }
            MeterSourceType::Command => {
                let cmd = src.command.clone().unwrap_or_default();
                if cmd.is_empty() {
                    return Arc::new(InvalidMeterProvider::new(
                        meter.id.clone(),
                        format!(
                            "Meter \"{}\" is missing command source.command",
                            meter.id.as_str()
                        ),
                    ));
                }
                Arc::new(CommandProvider {
                    meter_id: meter.id.clone(),
                    command: cmd,
                    timeout: Duration::from_secs_f64(src.timeout_seconds.unwrap_or(15.0).max(1.0)),
                    source_label: src
                        .source_label
                        .as_deref()
                        .unwrap_or("command")
                        .to_string(),
                    runner: ctx.runner.clone(),
                    base_dir: ctx.config_base_dir.clone(),
                    home: Some(ctx.home.clone()),
                    sandboxed: ctx.sandboxed,
                })
            }
            MeterSourceType::Script => {
                let script_name = src.script.as_deref().map(str::trim).unwrap_or("");
                if script_name.is_empty() {
                    return Arc::new(InvalidMeterProvider::new(
                        meter.id.clone(),
                        format!(
                            "Meter \"{}\" is missing script source.script",
                            meter.id.as_str()
                        ),
                    ));
                }
                Arc::new(ScriptProvider {
                    meter_id: meter.id.clone(),
                    script_name: script_name.to_string(),
                    arguments: src.arguments.clone().unwrap_or_default(),
                    timeout: Duration::from_secs_f64(src.timeout_seconds.unwrap_or(15.0).max(1.0)),
                    source_label: src
                        .source_label
                        .as_deref()
                        .unwrap_or("script")
                        .to_string(),
                    runner: ctx.script_runner.clone(),
                })
            }
            MeterSourceType::Claude => Arc::new(ClaudeProvider {
                meter_id: meter.id.clone(),
                home: ctx.home.clone(),
                credentials_path: src.credentials_path.clone(),
                keychain_service: src.keychain_service.clone(),
                sandboxed: ctx.sandboxed,
                transport: ctx.transport.clone(),
                creds: ctx.creds.clone(),
            }),
            MeterSourceType::Codex => Arc::new(CodexProvider {
                meter_id: meter.id.clone(),
                home: ctx.home.clone(),
                auth_path: src.auth_path.clone(),
                sessions_dir: src.sessions_dir.clone(),
                sandboxed: ctx.sandboxed,
                local_offset_secs: ctx.local_offset_secs,
                transport: ctx.transport.clone(),
            }),
            MeterSourceType::Grafana => make_grafana_provider(meter, ctx),
        }
    }

    pub fn make_providers(
        &self,
        meters: &[MeterConfig],
        ctx: &ProviderFactoryContext,
    ) -> HashMap<MeterId, Arc<dyn UsageProvider>> {
        let mut out = HashMap::with_capacity(meters.len());
        for meter in meters {
            out.insert(meter.id.clone(), self.make_provider(meter, ctx));
        }
        out
    }
}

fn make_grafana_provider(
    meter: &MeterConfig,
    ctx: &ProviderFactoryContext,
) -> Arc<dyn UsageProvider> {
    let src = &meter.source;
    let raw_url = src.url.as_deref().map(str::trim).unwrap_or("");
    let Ok(parsed) = Url::parse(raw_url) else {
        return Arc::new(InvalidMeterProvider::new(
            meter.id.clone(),
            format!(
                "Meter \"{}\" has an invalid Grafana source.url",
                meter.id.as_str()
            ),
        ));
    };
    if (parsed.scheme() != "https" && parsed.scheme() != "http") || parsed.host_str().is_none() {
        return Arc::new(InvalidMeterProvider::new(
            meter.id.clone(),
            format!(
                "Meter \"{}\" has an invalid Grafana source.url",
                meter.id.as_str()
            ),
        ));
    }

    let uid = src
        .datasource_uid
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    if uid.is_empty() {
        return Arc::new(InvalidMeterProvider::new(
            meter.id.clone(),
            format!(
                "Meter \"{}\" is missing Grafana source.datasourceUid",
                meter.id.as_str()
            ),
        ));
    }

    let effective_sql = src
        .raw_sql
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let effective_expr = src
        .expr
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if effective_sql.is_some() && effective_expr.is_some() {
        return Arc::new(InvalidMeterProvider::new(
            meter.id.clone(),
            format!(
                "Meter \"{}\" cannot set both Grafana source.rawSql and source.expr",
                meter.id.as_str()
            ),
        ));
    }

    let is_custom_query = effective_sql.is_some() || effective_expr.is_some();
    let prefix = src
        .bucket_prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let exact_id = src
        .bucket_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let resolved_table = if !is_custom_query {
        if prefix.is_none() && exact_id.is_none() {
            return Arc::new(InvalidMeterProvider::new(
                meter.id.clone(),
                format!(
                    "Meter \"{}\" must set Grafana source.rawSql, source.expr, source.bucketPrefix, or source.bucketId",
                    meter.id.as_str()
                ),
            ));
        }
        let tbl = src
            .table
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("quota_snapshots");
        if !is_safe_sql_identifier(tbl) {
            return Arc::new(InvalidMeterProvider::new(
                meter.id.clone(),
                format!(
                    "Meter \"{}\" has an invalid Grafana source.table",
                    meter.id.as_str()
                ),
            ));
        }
        tbl.to_string()
    } else {
        "quota_snapshots".to_string()
    };

    let is_expr_only = effective_expr.is_some() && effective_sql.is_none();
    let resolved_type =
        HTTPGrafanaClient::resolve_datasource_type(src.datasource_type.as_deref(), is_expr_only);
    let resolved_format = src.format.or(Some(if effective_expr.is_some() {
        GrafanaQueryFormat::TimeSeries
    } else {
        GrafanaQueryFormat::Table
    }));
    let timeout = Duration::from_secs_f64(src.timeout_seconds.unwrap_or(20.0).max(1.0));

    let client = ctx.coalesced_grafana_client(
        raw_url,
        uid,
        &resolved_type,
        &resolved_table,
        effective_sql,
        effective_expr,
        resolved_format,
        src.auth.as_ref(),
        timeout,
    );

    let stale_note_age_secs = src
        .stale_note_minutes
        .map(|m| (m * 60.0).max(0.0))
        .unwrap_or(1800.0);

    Arc::new(GrafanaProvider {
        meter_id: meter.id.clone(),
        client,
        thresholds: ctx.thresholds.clone(),
        bucket_prefix: prefix,
        bucket_id: exact_id,
        format: resolved_format,
        fields: src.grafana_fields.clone(),
        is_custom_query,
        lookback_days: src.lookback_days.unwrap_or(8),
        stale_note_age_secs,
        source_label: src
            .source_label
            .as_deref()
            .unwrap_or("grafana")
            .to_string(),
    })
}
