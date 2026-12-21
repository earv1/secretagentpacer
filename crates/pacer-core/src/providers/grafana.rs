use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use futures::future::{FutureExt, Shared};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use url::Url;

use crate::config::{
    GrafanaFieldMapping, GrafanaQueryFormat, GrafanaValueKind, HTTPAuthConfig, PacerConfig,
};
use crate::format::format_relative;
use crate::json_helpers::{epoch_or_iso, value_as_f64, value_as_string};
use crate::models::{MeterId, UsageSample, UsageSnapshot, UsageWindow};
use crate::pace::PaceCalculator;
use crate::thresholds::Thresholds;

use super::credentials::{CredentialStore, resolve_auth_token};
use super::http_client::{HttpRequest, HttpTransport, http_error_summary};
use super::{ProviderError, UsageProvider};

pub const DEFAULT_DATASOURCE_TYPE: &str = "grafana-postgresql-datasource";
pub const DEFAULT_TABLE: &str = "quota_snapshots";
pub const DEFAULT_LOOKBACK_DAYS: i32 = 8;
pub const DEFAULT_STALE_NOTE_AGE_SECS: f64 = 2700.0;

pub fn is_safe_sql_identifier(raw: &str) -> bool {
    PacerConfig::is_safe_sql_identifier(raw)
}

#[async_trait]
pub trait GrafanaQuerying: Send + Sync {
    async fn query_quota_snapshots(&self, lookback_days: i32) -> Result<Vec<u8>, ProviderError>;
}

pub struct HTTPGrafanaClient {
    pub base_url: String,
    pub datasource_uid: String,
    pub datasource_type: String,
    pub table: String,
    pub raw_sql: Option<String>,
    pub expr: Option<String>,
    pub format: Option<GrafanaQueryFormat>,
    pub auth: Option<HTTPAuthConfig>,
    pub timeout: Duration,
    pub base_dir: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub transport: Arc<dyn HttpTransport>,
    pub creds: Arc<dyn CredentialStore>,
}

impl HTTPGrafanaClient {
    pub fn normalize_base_url(raw: &str) -> String {
        raw.trim().trim_end_matches('/').to_string()
    }

    pub fn resolve_datasource_type(raw: Option<&str>, is_expr: bool) -> String {
        let trimmed = raw.map(str::trim).unwrap_or("");
        if trimmed.is_empty() {
            return if is_expr {
                "prometheus".to_string()
            } else {
                DEFAULT_DATASOURCE_TYPE.to_string()
            };
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "postgres" | "postgresql" => DEFAULT_DATASOURCE_TYPE.to_string(),
            "prometheus" => "prometheus".to_string(),
            "influxdb" => "influxdb".to_string(),
            "mysql" => "mysql".to_string(),
            "mssql" => "mssql".to_string(),
            "loki" => "loki".to_string(),
            _ => trimmed.to_string(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        base_url: &str,
        datasource_uid: &str,
        datasource_type: Option<&str>,
        table: Option<&str>,
        raw_sql: Option<&str>,
        expr: Option<&str>,
        format: Option<GrafanaQueryFormat>,
        auth: Option<HTTPAuthConfig>,
        timeout: Duration,
        base_dir: Option<PathBuf>,
        home: Option<PathBuf>,
        transport: Arc<dyn HttpTransport>,
        creds: Arc<dyn CredentialStore>,
    ) -> Self {
        let effective_sql = raw_sql
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let effective_expr = expr
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let effective_table = table
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_TABLE)
            .to_string();
        let is_expr = effective_expr.is_some() && effective_sql.is_none();

        Self {
            base_url: Self::normalize_base_url(base_url),
            datasource_uid: datasource_uid.to_string(),
            datasource_type: Self::resolve_datasource_type(datasource_type, is_expr),
            table: effective_table,
            raw_sql: effective_sql,
            expr: effective_expr,
            format,
            auth,
            timeout,
            base_dir,
            home,
            transport,
            creds,
        }
    }

    pub fn expand_query_template(template: &str, lookback_days: i32, now: DateTime<Utc>) -> String {
        let from_date = now - ChronoDuration::days(i64::from(lookback_days));
        let from_iso = from_date.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let to_iso = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let from_epoch = from_date.timestamp().to_string();
        let to_epoch = now.timestamp().to_string();

        template
            .replace("${lookbackDays}", &lookback_days.to_string())
            .replace("${from}", &from_iso)
            .replace("${to}", &to_iso)
            .replace("${fromEpoch}", &from_epoch)
            .replace("${toEpoch}", &to_epoch)
    }
}

#[async_trait]
impl GrafanaQuerying for HTTPGrafanaClient {
    async fn query_quota_snapshots(&self, lookback_days: i32) -> Result<Vec<u8>, ProviderError> {
        let days = lookback_days.clamp(1, 30);
        let endpoint = format!("{}/api/ds/query", self.base_url);
        let _ = Url::parse(&endpoint)
            .map_err(|_| ProviderError::NotConfigured(format!("Invalid Grafana URL: {}", self.base_url)))?;

        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());

        if let Some(ref auth) = self.auth {
            let env_fn = |k: &str| std::env::var(k).ok();
            if let Some(token) = resolve_auth_token(
                auth,
                self.creds.as_ref(),
                self.base_dir.as_deref(),
                self.home.as_deref(),
                &env_fn,
            )? {
                headers.insert(
                    auth.effective_header().to_string(),
                    format!("{}{}", auth.effective_prefix(), token),
                );
            }
        }

        let now = Utc::now();
        let mut query = serde_json::Map::new();
        query.insert("refId".to_string(), Value::String("A".to_string()));
        query.insert(
            "datasource".to_string(),
            json!({
                "uid": self.datasource_uid,
                "type": self.datasource_type,
            }),
        );

        if let Some(ref raw_sql) = self.raw_sql {
            query.insert(
                "rawSql".to_string(),
                Value::String(Self::expand_query_template(raw_sql, days, now)),
            );
            let fmt = match self.format.unwrap_or(GrafanaQueryFormat::Table) {
                GrafanaQueryFormat::Table => "table",
                GrafanaQueryFormat::TimeSeries => "time_series",
            };
            query.insert("format".to_string(), Value::String(fmt.to_string()));
        } else if let Some(ref expr) = self.expr {
            let expanded = Self::expand_query_template(expr, days, now);
            if self.datasource_type.eq_ignore_ascii_case("influxdb") {
                query.insert("query".to_string(), Value::String(expanded));
            } else {
                query.insert("expr".to_string(), Value::String(expanded));
            }
            if self.datasource_type.eq_ignore_ascii_case("prometheus") {
                query.insert("range".to_string(), Value::Bool(true));
                query.insert("instant".to_string(), Value::Bool(false));
            }
            let fmt = match self.format.unwrap_or(GrafanaQueryFormat::TimeSeries) {
                GrafanaQueryFormat::Table => "table",
                GrafanaQueryFormat::TimeSeries => "time_series",
            };
            query.insert("format".to_string(), Value::String(fmt.to_string()));
        } else {
            if !is_safe_sql_identifier(&self.table) {
                return Err(ProviderError::NotConfigured(format!(
                    "Invalid Grafana SQL table identifier: {}",
                    self.table
                )));
            }
            let sql = format!(
                "SELECT EXTRACT(EPOCH FROM ts)::double precision AS ts_epoch, \
                bucket_id, group_name, window_kind, remaining_fraction, \
                EXTRACT(EPOCH FROM reset_time)::double precision AS reset_epoch \
                FROM {} \
                WHERE ts >= NOW() - INTERVAL '{} days' \
                ORDER BY ts ASC",
                self.table, days
            );
            query.insert("rawSql".to_string(), Value::String(sql));
            let fmt = match self.format.unwrap_or(GrafanaQueryFormat::Table) {
                GrafanaQueryFormat::Table => "table",
                GrafanaQueryFormat::TimeSeries => "time_series",
            };
            query.insert("format".to_string(), Value::String(fmt.to_string()));
        }

        let body_val = json!({
            "from": format!("now-{days}d"),
            "to": "now",
            "queries": [Value::Object(query)],
        });
        let body = serde_json::to_vec(&body_val)
            .map_err(|e| ProviderError::ParseError(format!("Failed to encode Grafana query: {e}")))?;

        let req = HttpRequest {
            method: "POST".to_string(),
            url: endpoint,
            headers,
            body: Some(body),
            timeout: self.timeout,
        };
        let resp = self.transport.send(req).await?;
        if resp.status == 200 {
            return Ok(resp.body);
        }
        let summary = http_error_summary(&resp.body);
        let suffix = if summary.is_empty() {
            String::new()
        } else {
            format!(": {summary}")
        };
        if resp.status == 401 || resp.status == 403 {
            return Err(ProviderError::AuthMissing(format!(
                "Grafana auth failed (HTTP {}){suffix}",
                resp.status
            )));
        }
        Err(ProviderError::HttpStatus {
            code: resp.status,
            body: format!("Grafana query failed (HTTP {}){suffix}", resp.status),
        })
    }
}

type SharedQueryFuture = Shared<Pin<Box<dyn Future<Output = Result<Vec<u8>, ProviderError>> + Send>>>;

pub struct CoalescingGrafanaClient {
    underlying: Arc<dyn GrafanaQuerying>,
    cache_ttl: Duration,
    in_flight: Mutex<HashMap<i32, SharedQueryFuture>>,
    cached: Mutex<HashMap<i32, (DateTime<Utc>, Vec<u8>)>>,
}

impl CoalescingGrafanaClient {
    pub fn new(underlying: Arc<dyn GrafanaQuerying>, cache_ttl: Duration) -> Self {
        Self {
            underlying,
            cache_ttl,
            in_flight: Mutex::new(HashMap::new()),
            cached: Mutex::new(HashMap::new()),
        }
    }
}

#[async_trait]
impl GrafanaQuerying for CoalescingGrafanaClient {
    async fn query_quota_snapshots(&self, lookback_days: i32) -> Result<Vec<u8>, ProviderError> {
        let now = Utc::now();
        if !self.cache_ttl.is_zero() {
            let guard = self.cached.lock().await;
            if let Some((fetched_at, data)) = guard.get(&lookback_days) {
                if let Ok(age) = (now - *fetched_at).to_std() {
                    if age < self.cache_ttl {
                        return Ok(data.clone());
                    }
                }
            }
        }

        let fut = {
            let mut guard = self.in_flight.lock().await;
            if let Some(existing) = guard.get(&lookback_days) {
                existing.clone()
            } else {
                let underlying = Arc::clone(&self.underlying);
                let f = async move { underlying.query_quota_snapshots(lookback_days).await }
                    .boxed()
                    .shared();
                guard.insert(lookback_days, f.clone());
                f
            }
        };

        let result = fut.await;

        {
            let mut guard = self.in_flight.lock().await;
            guard.remove(&lookback_days);
        }

        if let Ok(ref data) = result {
            if !self.cache_ttl.is_zero() {
                let mut guard = self.cached.lock().await;
                guard.insert(lookback_days, (Utc::now(), data.clone()));
            }
        }

        result
    }
}

#[derive(Debug, Clone)]
struct SeriesRow {
    timestamp: DateTime<Utc>,
    display_name: Option<String>,
    group_name: Option<String>,
    window_seconds: Option<f64>,
    used_percent: f64,
    is_untouched_zero: bool,
    reset_time: Option<DateTime<Utc>>,
}

struct Candidate {
    id: String,
    name: String,
    snapshot: UsageSnapshot,
    rows: Vec<SeriesRow>,
}

pub struct GrafanaQuotaParser;

impl GrafanaQuotaParser {
    pub fn to_used_percent(raw: f64, kind: GrafanaValueKind) -> f64 {
        let pct = match kind {
            GrafanaValueKind::RemainingFraction => (1.0 - raw) * 100.0,
            GrafanaValueKind::RemainingPercent => 100.0 - raw,
            GrafanaValueKind::UsedPercent => raw,
            GrafanaValueKind::UsedFraction => raw * 100.0,
        };
        pct.clamp(0.0, 100.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn parse(
        data: &[u8],
        now: DateTime<Utc>,
        thresholds: &Thresholds,
        meter_id: &MeterId,
        bucket_prefix: Option<&str>,
        bucket_id: Option<&str>,
        format: Option<GrafanaQueryFormat>,
        fields: Option<&GrafanaFieldMapping>,
        is_custom_query: bool,
        source_label: &str,
    ) -> Result<UsageSnapshot, ProviderError> {
        let root: Value = serde_json::from_slice(data)
            .map_err(|_| ProviderError::ParseError("Grafana returned invalid JSON".to_string()))?;
        let obj = root
            .as_object()
            .ok_or_else(|| ProviderError::ParseError("Grafana returned invalid JSON".to_string()))?;

        let ref_a = obj
            .get("results")
            .and_then(Value::as_object)
            .and_then(|r| r.get("A"))
            .and_then(Value::as_object)
            .ok_or_else(|| {
                let summary = http_error_summary(data);
                let suffix = if summary.is_empty() {
                    String::new()
                } else {
                    format!(": {summary}")
                };
                ProviderError::ParseError(format!("Grafana response missing query result{suffix}"))
            })?;

        if let Some(err) = value_as_string(ref_a.get("error")) {
            if !err.is_empty() {
                let capped: String = err.chars().take(160).collect();
                return Err(ProviderError::ParseError(format!(
                    "Grafana query error: {capped}"
                )));
            }
        }

        let frames = ref_a
            .get("frames")
            .and_then(Value::as_array)
            .filter(|f| !f.is_empty())
            .ok_or_else(|| ProviderError::ParseError("Grafana returned no frames".to_string()))?;

        let frame_objs: Vec<&serde_json::Map<String, Value>> =
            frames.iter().filter_map(Value::as_object).collect();
        if frame_objs.is_empty() {
            return Err(ProviderError::ParseError(
                "Grafana returned no usable frames".to_string(),
            ));
        }

        if !is_custom_query && fields.is_none() && format != Some(GrafanaQueryFormat::TimeSeries) {
            return Self::parse_legacy_table(
                frame_objs[0],
                now,
                thresholds,
                meter_id,
                bucket_prefix,
                bucket_id,
                source_label,
            );
        }

        let use_time_series = match format {
            Some(f) => f == GrafanaQueryFormat::TimeSeries,
            None => looks_like_time_series_frame(frame_objs[0], fields),
        };

        if use_time_series {
            Self::parse_time_series_frames(
                &frame_objs,
                now,
                thresholds,
                meter_id,
                bucket_prefix,
                bucket_id,
                fields,
                source_label,
            )
        } else {
            Self::parse_custom_table_frames(
                &frame_objs,
                now,
                thresholds,
                meter_id,
                bucket_prefix,
                bucket_id,
                fields,
                source_label,
            )
        }
    }

    fn parse_legacy_table(
        frame: &serde_json::Map<String, Value>,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
        meter_id: &MeterId,
        bucket_prefix: Option<&str>,
        bucket_id: Option<&str>,
        source_label: &str,
    ) -> Result<UsageSnapshot, ProviderError> {
        let schema_fields = frame
            .get("schema")
            .and_then(Value::as_object)
            .and_then(|s| s.get("fields"))
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ProviderError::ParseError("Grafana returned no quota snapshot frames".to_string())
            })?;
        let values = frame
            .get("data")
            .and_then(Value::as_object)
            .and_then(|d| d.get("values"))
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ProviderError::ParseError("Grafana returned no quota snapshot frames".to_string())
            })?;

        let mut col_index = HashMap::new();
        for (idx, field) in schema_fields.iter().enumerate() {
            if let Some(name) = field.as_object().and_then(|f| value_as_string(f.get("name"))) {
                col_index.insert(name, idx);
            }
        }

        let col = |name: &str| -> Option<&Vec<Value>> {
            let idx = *col_index.get(name)?;
            values.get(idx).and_then(Value::as_array)
        };

        let ts_col = col("ts_epoch").ok_or_else(|| {
            ProviderError::ParseError("Grafana quota frame is missing required columns".to_string())
        })?;
        let bucket_col = col("bucket_id").ok_or_else(|| {
            ProviderError::ParseError("Grafana quota frame is missing required columns".to_string())
        })?;
        let rem_col = col("remaining_fraction").ok_or_else(|| {
            ProviderError::ParseError("Grafana quota frame is missing required columns".to_string())
        })?;

        let group_col = col("group_name");
        let window_col = col("window_kind");
        let reset_col = col("reset_epoch");

        let trimmed_exact = bucket_id.map(str::trim).filter(|s| !s.is_empty());
        let trimmed_prefix = bucket_prefix.map(str::trim).filter(|s| !s.is_empty());

        let row_count = ts_col.len().min(bucket_col.len()).min(rem_col.len());
        let mut rows_by_bucket: HashMap<String, Vec<SeriesRow>> = HashMap::new();

        for i in 0..row_count {
            let Some(ts_epoch) = value_as_f64(Some(&ts_col[i])).filter(|v| v.is_finite()) else {
                continue;
            };
            let Some(row_bucket_id) = value_as_string(Some(&bucket_col[i])) else {
                continue;
            };
            let Some(remaining) = value_as_f64(Some(&rem_col[i])).filter(|v| v.is_finite()) else {
                continue;
            };

            if let Some(exact) = trimmed_exact {
                if row_bucket_id != exact {
                    continue;
                }
            } else if let Some(prefix) = trimmed_prefix {
                if !row_bucket_id.starts_with(prefix) {
                    continue;
                }
            }

            let reset_time = reset_col
                .and_then(|c| c.get(i))
                .and_then(|v| value_as_f64(Some(v)))
                .filter(|v| v.is_finite() && *v >= 946_684_800.0)
                .and_then(|e| DateTime::from_timestamp(e as i64, 0));

            let group_name = group_col.and_then(|c| c.get(i)).and_then(|v| value_as_string(Some(v)));
            let window_kind = window_col.and_then(|c| c.get(i)).and_then(|v| value_as_string(Some(v)));

            let ts = DateTime::from_timestamp(ts_epoch as i64, ((ts_epoch.fract()) * 1e9) as u32)
                .unwrap_or(now);

            let row = SeriesRow {
                timestamp: ts,
                display_name: Some(Self::bucket_name(&row_bucket_id, group_name.as_deref())),
                group_name,
                window_seconds: Self::parse_window(window_kind.as_deref())
                    .or_else(|| Self::bucket_window(&row_bucket_id)),
                used_percent: Self::to_used_percent(remaining, GrafanaValueKind::RemainingFraction),
                is_untouched_zero: remaining >= 0.999,
                reset_time,
            };
            rows_by_bucket.entry(row_bucket_id).or_default().push(row);
        }

        let filter_label = trimmed_exact.or(trimmed_prefix).unwrap_or("*");
        Self::finalize_candidates(
            rows_by_bucket,
            now,
            thresholds,
            meter_id,
            None,
            source_label,
            &format!("Grafana reported no usable quota buckets for '{filter_label}'"),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_custom_table_frames(
        frames: &[&serde_json::Map<String, Value>],
        now: DateTime<Utc>,
        thresholds: &Thresholds,
        meter_id: &MeterId,
        bucket_prefix: Option<&str>,
        bucket_id: Option<&str>,
        fields: Option<&GrafanaFieldMapping>,
        source_label: &str,
    ) -> Result<UsageSnapshot, ProviderError> {
        let value_kind = fields
            .and_then(|f| f.value_kind)
            .unwrap_or(GrafanaValueKind::UsedPercent);
        let trimmed_filter_val = fields
            .and_then(|f| f.filter_value.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let trimmed_filter_prefix = fields
            .and_then(|f| f.filter_prefix.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let trimmed_bucket_id = bucket_id.map(str::trim).filter(|s| !s.is_empty());
        let trimmed_bucket_prefix = bucket_prefix.map(str::trim).filter(|s| !s.is_empty());

        let mut rows_by_series: HashMap<String, Vec<SeriesRow>> = HashMap::new();
        let mut found_valid_schema = false;

        for frame in frames {
            let Some(schema_fields) = frame
                .get("schema")
                .and_then(Value::as_object)
                .and_then(|s| s.get("fields"))
                .and_then(Value::as_array)
            else {
                continue;
            };
            let Some(values) = frame
                .get("data")
                .and_then(Value::as_object)
                .and_then(|d| d.get("values"))
                .and_then(Value::as_array)
            else {
                continue;
            };

            let parsed_fields: Vec<&serde_json::Map<String, Value>> =
                schema_fields.iter().filter_map(Value::as_object).collect();
            let mut col_index = HashMap::new();
            for (idx, f) in parsed_fields.iter().enumerate() {
                if let Some(name) = value_as_string(f.get("name")) {
                    col_index.insert(name, idx);
                }
            }

            let column = |name: Option<&str>| -> Option<&Vec<Value>> {
                let n = name.map(str::trim).filter(|s| !s.is_empty())?;
                let idx = *col_index.get(n)?;
                values.get(idx).and_then(Value::as_array)
            };

            let ts_idx = fields
                .and_then(|f| f.timestamp_column.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|name| col_index.get(name).copied())
                .or_else(|| {
                    parsed_fields
                        .iter()
                        .position(|f| value_as_string(f.get("type")).as_deref() == Some("time"))
                })
                .or_else(|| {
                    ["ts_epoch", "time", "ts", "timestamp", "observed_at", "created_at"]
                        .iter()
                        .find_map(|c| col_index.get(*c).copied())
                });

            let reset_idx = fields
                .and_then(|f| f.reset_time_column.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|name| col_index.get(name).copied());

            let val_idx = fields
                .and_then(|f| f.value_column.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|name| col_index.get(name).copied())
                .or_else(|| {
                    [
                        "value",
                        "used_percent",
                        "remaining_percent",
                        "remaining_fraction",
                        "used_fraction",
                    ]
                    .iter()
                    .find_map(|c| {
                        col_index
                            .get(*c)
                            .copied()
                            .filter(|&idx| Some(idx) != ts_idx && Some(idx) != reset_idx)
                    })
                })
                .or_else(|| {
                    parsed_fields.iter().enumerate().find_map(|(idx, f)| {
                        if Some(idx) != ts_idx
                            && Some(idx) != reset_idx
                            && value_as_string(f.get("type")).as_deref() == Some("number")
                        {
                            Some(idx)
                        } else {
                            None
                        }
                    })
                });

            let (Some(ts_i), Some(val_i)) = (ts_idx, val_idx) else {
                continue;
            };
            let (Some(ts_col), Some(val_col)) = (
                values.get(ts_i).and_then(Value::as_array),
                values.get(val_i).and_then(Value::as_array),
            ) else {
                continue;
            };
            found_valid_schema = true;

            let reset_col = reset_idx.and_then(|i| values.get(i)).and_then(Value::as_array);
            let label_col = column(fields.and_then(|f| f.label_column.as_deref()));
            let group_col = column(fields.and_then(|f| f.group_column.as_deref()));
            let window_col = column(fields.and_then(|f| f.window_kind_column.as_deref()));
            let filter_col = column(fields.and_then(|f| f.filter_column.as_deref()))
                .or(label_col)
                .or_else(|| column(Some("bucket_id")));

            let row_count = ts_col.len().min(val_col.len());
            for i in 0..row_count {
                let Some(timestamp) = epoch_or_iso(Some(&ts_col[i])) else {
                    continue;
                };
                let Some(raw_val) = value_as_f64(Some(&val_col[i])).filter(|v| v.is_finite()) else {
                    continue;
                };

                let filter_text = filter_col.and_then(|c| c.get(i)).and_then(string_value);
                if let Some(fv) = trimmed_filter_val {
                    if filter_text.as_deref() != Some(fv) {
                        continue;
                    }
                } else if let Some(fp) = trimmed_filter_prefix {
                    let Some(ref ft) = filter_text else {
                        continue;
                    };
                    if !ft.starts_with(fp) {
                        continue;
                    }
                }

                let row_label = label_col.and_then(|c| c.get(i)).and_then(string_value);
                let bucket_target = row_label.as_deref().or(filter_text.as_deref());
                if let Some(exact) = trimmed_bucket_id {
                    if bucket_target != Some(exact) {
                        continue;
                    }
                } else if let Some(prefix) = trimmed_bucket_prefix {
                    let Some(bt) = bucket_target else {
                        continue;
                    };
                    if !bt.starts_with(prefix) {
                        continue;
                    }
                }

                let row_group = group_col.and_then(|c| c.get(i)).and_then(string_value);
                let row_window = window_col.and_then(|c| c.get(i)).and_then(parse_window_value);
                let reset_time = reset_col.and_then(|c| c.get(i)).and_then(parse_reset_date);

                let series_id = row_label
                    .clone()
                    .unwrap_or_else(|| meter_id.as_str().to_string());
                let display_name = if let Some(ref rl) = row_label {
                    Some(Self::bucket_name(rl, row_group.as_deref()))
                } else {
                    row_group.clone()
                };
                let used = Self::to_used_percent(raw_val, value_kind);

                rows_by_series
                    .entry(series_id.clone())
                    .or_default()
                    .push(SeriesRow {
                        timestamp,
                        display_name,
                        group_name: row_group,
                        window_seconds: row_window
                            .or_else(|| row_label.as_deref().and_then(Self::bucket_window)),
                        used_percent: used,
                        is_untouched_zero: used <= 0.1,
                        reset_time,
                    });
            }
        }

        if !found_valid_schema {
            return Err(ProviderError::ParseError(
                "Grafana table frame is missing required timestamp/value columns".to_string(),
            ));
        }

        let filter_label = trimmed_filter_val
            .or(trimmed_filter_prefix)
            .or(trimmed_bucket_id)
            .or(trimmed_bucket_prefix)
            .unwrap_or_else(|| meter_id.as_str());
        Self::finalize_candidates(
            rows_by_series,
            now,
            thresholds,
            meter_id,
            fields.and_then(|f| f.fixed_window_seconds),
            source_label,
            &format!("Grafana query returned no matching rows for '{filter_label}'"),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_time_series_frames(
        frames: &[&serde_json::Map<String, Value>],
        now: DateTime<Utc>,
        thresholds: &Thresholds,
        meter_id: &MeterId,
        bucket_prefix: Option<&str>,
        bucket_id: Option<&str>,
        fields: Option<&GrafanaFieldMapping>,
        source_label: &str,
    ) -> Result<UsageSnapshot, ProviderError> {
        let value_kind = fields
            .and_then(|f| f.value_kind)
            .unwrap_or(GrafanaValueKind::UsedPercent);
        let trimmed_filter_val = fields
            .and_then(|f| f.filter_value.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let trimmed_filter_prefix = fields
            .and_then(|f| f.filter_prefix.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let trimmed_bucket_id = bucket_id.map(str::trim).filter(|s| !s.is_empty());
        let trimmed_bucket_prefix = bucket_prefix.map(str::trim).filter(|s| !s.is_empty());
        let empty_labels = HashMap::new();
        let required_labels = fields
            .and_then(|f| f.metric_labels.as_ref())
            .unwrap_or(&empty_labels);

        let mut rows_by_series: HashMap<String, Vec<SeriesRow>> = HashMap::new();
        let mut found_valid_schema = false;

        for (frame_idx, frame) in frames.iter().enumerate() {
            let Some(schema) = frame.get("schema").and_then(Value::as_object) else {
                continue;
            };
            let Some(schema_fields_arr) = schema.get("fields").and_then(Value::as_array) else {
                continue;
            };
            let Some(values) = frame
                .get("data")
                .and_then(Value::as_object)
                .and_then(|d| d.get("values"))
                .and_then(Value::as_array)
            else {
                continue;
            };
            let schema_fields: Vec<&serde_json::Map<String, Value>> =
                schema_fields_arr.iter().filter_map(Value::as_object).collect();
            if schema_fields.is_empty() {
                continue;
            }

            let frame_name = value_as_string(schema.get("name"));

            let time_idx = fields
                .and_then(|f| f.timestamp_column.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|explicit| {
                    schema_fields
                        .iter()
                        .position(|f| value_as_string(f.get("name")).as_deref() == Some(explicit))
                })
                .or_else(|| {
                    schema_fields
                        .iter()
                        .position(|f| value_as_string(f.get("type")).as_deref() == Some("time"))
                })
                .or_else(|| {
                    schema_fields.iter().position(|f| {
                        let n = value_as_string(f.get("name"))
                            .unwrap_or_default()
                            .to_ascii_lowercase();
                        n == "time" || n == "ts" || n == "timestamp"
                    })
                })
                .or_else(|| if schema_fields.len() >= 2 { Some(0) } else { None });

            let Some(time_i) = time_idx else {
                continue;
            };
            let Some(time_col) = values.get(time_i).and_then(Value::as_array) else {
                continue;
            };

            let value_indices: Vec<usize> = if let Some(explicit) = fields
                .and_then(|f| f.value_column.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                schema_fields
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, f)| {
                        if idx != time_i && value_as_string(f.get("name")).as_deref() == Some(explicit) {
                            Some(idx)
                        } else {
                            None
                        }
                    })
                    .collect()
            } else {
                let numeric: Vec<usize> = schema_fields
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, f)| {
                        if idx != time_i
                            && value_as_string(f.get("type")).as_deref() == Some("number")
                        {
                            Some(idx)
                        } else {
                            None
                        }
                    })
                    .collect();
                if !numeric.is_empty() {
                    numeric
                } else {
                    (0..schema_fields.len()).filter(|&i| i != time_i).collect()
                }
            };

            if value_indices.is_empty() {
                continue;
            }
            found_valid_schema = true;

            for val_idx in &value_indices {
                let Some(val_col) = values.get(*val_idx).and_then(Value::as_array) else {
                    continue;
                };
                let field_def = schema_fields[*val_idx];
                let labels = extract_labels(field_def.get("labels"));

                if !required_labels.is_empty()
                    && !required_labels
                        .iter()
                        .all(|(k, v)| labels.get(k).map(String::as_str) == Some(v.as_str()))
                {
                    continue;
                }

                if let Some(filter_col) = fields
                    .and_then(|f| f.filter_column.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let label_val = labels.get(filter_col).map(String::as_str);
                    if let Some(fv) = trimmed_filter_val {
                        if label_val != Some(fv) {
                            continue;
                        }
                    } else if let Some(fp) = trimmed_filter_prefix {
                        let Some(lv) = label_val else {
                            continue;
                        };
                        if !lv.starts_with(fp) {
                            continue;
                        }
                    }
                }

                let display_name = resolve_time_series_name(
                    field_def,
                    frame_name.as_deref(),
                    &labels,
                    fields.and_then(|f| f.label_column.as_deref()),
                    meter_id.as_str(),
                );

                let bucket_target = labels
                    .get("bucket_id")
                    .map(String::as_str)
                    .unwrap_or(&display_name);
                if let Some(exact) = trimmed_bucket_id {
                    if bucket_target != exact {
                        continue;
                    }
                } else if let Some(prefix) = trimmed_bucket_prefix {
                    if !bucket_target.starts_with(prefix) {
                        continue;
                    }
                }

                let series_id = if let Some(lc) = fields
                    .and_then(|f| f.label_column.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(lv) = labels.get(lc).filter(|s| !s.is_empty()) {
                        lv.clone()
                    } else {
                        default_series_id(
                            &display_name,
                            &labels,
                            frames.len(),
                            value_indices.len(),
                            meter_id,
                            frame_idx,
                            *val_idx,
                        )
                    }
                } else {
                    default_series_id(
                        &display_name,
                        &labels,
                        frames.len(),
                        value_indices.len(),
                        meter_id,
                        frame_idx,
                        *val_idx,
                    )
                };

                let label_window = fields
                    .and_then(|f| f.window_kind_column.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .and_then(|wc| labels.get(wc))
                    .and_then(|raw| Self::parse_window(Some(raw)).or_else(|| raw.parse::<f64>().ok()));

                let label_reset = fields
                    .and_then(|f| f.reset_time_column.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .and_then(|rc| labels.get(rc))
                    .and_then(|raw| parse_reset_date(&Value::String(raw.clone())));

                let point_count = time_col.len().min(val_col.len());
                let mut rows = Vec::with_capacity(point_count);
                for i in 0..point_count {
                    let Some(ts) = epoch_or_iso(Some(&time_col[i])) else {
                        continue;
                    };
                    let Some(raw_val) = value_as_f64(Some(&val_col[i])).filter(|v| v.is_finite()) else {
                        continue;
                    };
                    let used = Self::to_used_percent(raw_val, value_kind);
                    rows.push(SeriesRow {
                        timestamp: ts,
                        display_name: Some(display_name.clone()),
                        group_name: None,
                        window_seconds: label_window.or_else(|| Self::bucket_window(&display_name)),
                        used_percent: used,
                        is_untouched_zero: used <= 0.1,
                        reset_time: label_reset,
                    });
                }
                if !rows.is_empty() {
                    rows_by_series.entry(series_id).or_default().extend(rows);
                }
            }
        }

        if !found_valid_schema {
            return Err(ProviderError::ParseError(
                "Grafana time-series frame is missing required time/value fields".to_string(),
            ));
        }

        let filter_label = trimmed_filter_val
            .or(trimmed_filter_prefix)
            .or(trimmed_bucket_id)
            .or(trimmed_bucket_prefix)
            .unwrap_or_else(|| meter_id.as_str());
        Self::finalize_candidates(
            rows_by_series,
            now,
            thresholds,
            meter_id,
            fields.and_then(|f| f.fixed_window_seconds),
            source_label,
            &format!("Grafana time-series query returned no matching series for '{filter_label}'"),
        )
    }

    fn finalize_candidates(
        rows_by_series: HashMap<String, Vec<SeriesRow>>,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
        meter_id: &MeterId,
        fixed_window_seconds: Option<f64>,
        source_label: &str,
        empty_message: &str,
    ) -> Result<UsageSnapshot, ProviderError> {
        let mut candidates = Vec::new();
        for (series_id, mut rows) in rows_by_series {
            rows.sort_by_key(|r| r.timestamp);
            let Some(latest) = rows.last() else {
                continue;
            };
            let mut used = latest.used_percent;
            let mut reset = latest.reset_time;
            let mut window = latest.window_seconds.or(fixed_window_seconds);
            let mut inferred = false;
            if window.is_none() {
                if let Some(r) = reset {
                    let ttr = (r - latest.timestamp).num_milliseconds() as f64 / 1000.0;
                    window = Self::infer_window(ttr);
                    inferred = window.is_some();
                }
            }
            if let Some(r) = reset {
                if r <= now {
                    used = 0.0;
                    reset = None;
                }
            }
            let snapshot = UsageSnapshot {
                meter_id: meter_id.clone(),
                used_percent: used,
                window_seconds: window,
                window_inferred: inferred,
                resets_at: reset,
                detail: None,
                source: source_label.to_string(),
                note: None,
                observed_at: latest.timestamp,
                fetched_at: now,
                others: Vec::new(),
                historical_samples: Vec::new(),
            };
            let name = latest
                .display_name
                .clone()
                .unwrap_or_else(|| Self::bucket_name(&series_id, latest.group_name.as_deref()));
            candidates.push(Candidate {
                id: series_id,
                name,
                snapshot,
                rows,
            });
        }

        let (chosen, rest) = Self::choose(candidates, now, thresholds, empty_message)?;

        let mut snapshot = chosen.snapshot;
        snapshot.detail = Some(chosen.name);
        snapshot.others = rest
            .into_iter()
            .take(4)
            .map(|c| UsageWindow::new(c.name, c.snapshot.used_percent, c.snapshot.resets_at))
            .collect();

        let bucket_rows = chosen.rows;
        if let (Some(window), Some(resets_at)) = (
            snapshot.window_seconds.filter(|&w| w > 0.0),
            snapshot.resets_at,
        ) {
            let window_start = resets_at - ChronoDuration::milliseconds((window * 1000.0) as i64);
            let reset_tol = (window * 0.02).clamp(300.0, 900.0);
            let upper_time = (now + ChronoDuration::seconds(60))
                .min(resets_at + ChronoDuration::seconds(300));
            let lower_time = window_start - ChronoDuration::seconds(300);

            let mut samples = Vec::with_capacity(bucket_rows.len());
            for row in bucket_rows {
                if row.timestamp < lower_time || row.timestamp > upper_time {
                    continue;
                }
                if let Some(row_reset) = row.reset_time {
                    let diff = ((row_reset - resets_at).num_milliseconds() as f64 / 1000.0).abs();
                    if diff > reset_tol {
                        continue;
                    }
                } else if !row.is_untouched_zero {
                    continue;
                }
                samples.push(UsageSample::new(row.timestamp.min(now), row.used_percent));
            }
            snapshot.historical_samples = samples;
        } else if !bucket_rows.is_empty() {
            let upper_time = now + ChronoDuration::seconds(60);
            snapshot.historical_samples = bucket_rows
                .into_iter()
                .filter(|r| r.timestamp <= upper_time)
                .map(|r| UsageSample::new(r.timestamp.min(now), r.used_percent))
                .collect();
        }

        Ok(snapshot)
    }

    fn choose(
        candidates: Vec<Candidate>,
        now: DateTime<Utc>,
        thresholds: &Thresholds,
        empty_message: &str,
    ) -> Result<(Candidate, Vec<Candidate>), ProviderError> {
        if candidates.is_empty() {
            return Err(ProviderError::ParseError(empty_message.to_string()));
        }

        let has_weekly = candidates
            .iter()
            .any(|c| c.snapshot.window_seconds.unwrap_or(0.0) >= 604_800.0);

        let mut pool = Vec::new();
        let mut non_pool = Vec::new();
        for c in candidates {
            if !has_weekly || c.snapshot.window_seconds.unwrap_or(0.0) >= 604_800.0 {
                pool.push(c);
            } else {
                non_pool.push(c);
            }
        }

        pool.sort_by(|a, b| {
            let sa = PaceCalculator::severity(&a.snapshot, now, thresholds);
            let sb = PaceCalculator::severity(&b.snapshot, now, thresholds);
            sb.total_cmp(&sa)
                .then_with(|| match (a.snapshot.resets_at, b.snapshot.resets_at) {
                    (None, None) => a.id.cmp(&b.id),
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (Some(x), Some(y)) => {
                        if x != y {
                            x.cmp(&y)
                        } else {
                            a.id.cmp(&b.id)
                        }
                    }
                })
        });

        let mut iter = pool.into_iter();
        let chosen = iter.next().unwrap();
        let mut rest: Vec<Candidate> = iter.collect();
        rest.extend(non_pool);
        Ok((chosen, rest))
    }

    pub fn parse_window(raw: Option<&str>) -> Option<f64> {
        let s = raw?.trim().to_ascii_lowercase();
        if s.is_empty() {
            return None;
        }
        if let Some(num) = s.strip_suffix('s') {
            if let Ok(n) = num.parse::<f64>() {
                return Some(n);
            }
        }
        if s.starts_with('p') {
            if let Some(sec) = parse_iso8601_duration(&s) {
                return Some(sec);
            }
        }
        if let Some(sec) = parse_number_unit(&s) {
            return Some(sec);
        }
        if s.contains("hourly") {
            return Some(3_600.0);
        }
        if s.contains("daily") || s.contains("day") {
            return Some(86_400.0);
        }
        if s.contains("weekly") || s.contains("week") {
            return Some(604_800.0);
        }
        if s.contains("monthly") || s.contains("month") {
            return Some(2_592_000.0);
        }
        None
    }

    pub fn infer_window(time_to_reset: f64) -> Option<f64> {
        if time_to_reset <= 0.0 || time_to_reset > 2_592_000.0 {
            return None;
        }
        [18_000.0, 86_400.0, 604_800.0, 2_592_000.0]
            .into_iter()
            .find(|&w| w >= time_to_reset)
    }

    pub fn bucket_window(id: &str) -> Option<f64> {
        if id.ends_with("-weekly") {
            return Some(604_800.0);
        }
        if id.ends_with("-5h") {
            return Some(18_000.0);
        }
        Self::parse_window(Some(id))
    }

    pub fn bucket_name(id: &str, group_name: Option<&str>) -> String {
        for (prefix, group) in [
            ("gemini-", "Gemini"),
            ("3p-", "Claude/GPT"),
            ("codex-", "Codex"),
        ] {
            if let Some(rest) = id.strip_prefix(prefix) {
                return format!("{group} {rest}");
            }
        }
        if let Some(g) = group_name.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(dash_idx) = id.rfind('-') {
                let suffix = &id[dash_idx + 1..];
                if !suffix.is_empty() {
                    return format!("{g} {suffix}");
                }
            }
        }
        id.to_string()
    }
}

fn looks_like_time_series_frame(
    frame: &serde_json::Map<String, Value>,
    fields: Option<&GrafanaFieldMapping>,
) -> bool {
    let Some(schema_fields) = frame
        .get("schema")
        .and_then(Value::as_object)
        .and_then(|s| s.get("fields"))
        .and_then(Value::as_array)
    else {
        return false;
    };
    let parsed: Vec<&serde_json::Map<String, Value>> =
        schema_fields.iter().filter_map(Value::as_object).collect();
    let names: HashSet<String> = parsed
        .iter()
        .filter_map(|f| value_as_string(f.get("name")))
        .collect();
    if let Some(f) = fields {
        if let Some(ref fc) = f.filter_column {
            if names.contains(fc) {
                return false;
            }
        }
        if let Some(ref lc) = f.label_column {
            if names.contains(lc) {
                return false;
            }
        }
        if let Some(ref rc) = f.reset_time_column {
            if names.contains(rc) {
                return false;
            }
        }
        if f.metric_labels.as_ref().is_some_and(|m| !m.is_empty()) {
            return true;
        }
    }
    let has_time = parsed.iter().any(|f| {
        value_as_string(f.get("type")).as_deref() == Some("time")
            || value_as_string(f.get("name"))
                .map(|n| n.eq_ignore_ascii_case("time"))
                .unwrap_or(false)
    });
    let has_labels = parsed
        .iter()
        .any(|f| f.get("labels").and_then(Value::as_object).is_some());
    has_time && (has_labels || parsed.len() == 2)
}

fn string_value(v: &Value) -> Option<String> {
    if let Some(s) = value_as_string(Some(v)) {
        return Some(s);
    }
    if let Some(d) = value_as_f64(Some(v)).filter(|d| d.is_finite()) {
        if d.fract() == 0.0 {
            return Some(format!("{}", d as i64));
        }
        return Some(d.to_string());
    }
    None
}

fn parse_reset_date(v: &Value) -> Option<DateTime<Utc>> {
    let dt = epoch_or_iso(Some(v))?;
    if dt.timestamp() >= 946_684_800 {
        Some(dt)
    } else {
        None
    }
}

fn parse_window_value(v: &Value) -> Option<f64> {
    if let Some(d) = value_as_f64(Some(v)).filter(|d| d.is_finite() && *d > 0.0) {
        return Some(d);
    }
    if let Some(s) = value_as_string(Some(v)) {
        return GrafanaQuotaParser::parse_window(Some(&s));
    }
    None
}

fn extract_labels(raw: Option<&Value>) -> HashMap<String, String> {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return HashMap::new();
    };
    obj.iter()
        .filter_map(|(k, v)| string_value(v).map(|s| (k.clone(), s)))
        .collect()
}

fn resolve_time_series_name(
    field_def: &serde_json::Map<String, Value>,
    frame_name: Option<&str>,
    labels: &HashMap<String, String>,
    label_column: Option<&str>,
    fallback: &str,
) -> String {
    if let Some(lc) = label_column.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(lv) = labels.get(lc).filter(|s| !s.is_empty()) {
            return lv.clone();
        }
    }
    if let Some(cfg) = field_def.get("config").and_then(Value::as_object) {
        if let Some(dn) = value_as_string(cfg.get("displayName")).filter(|s| !s.is_empty()) {
            return dn;
        }
        if let Some(ds) = value_as_string(cfg.get("displayNameFromDS")).filter(|s| !s.is_empty()) {
            return ds;
        }
    }
    if let Some(fnm) = frame_name.filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("value")) {
        return fnm.to_string();
    }
    if let Some(fld) = value_as_string(field_def.get("name"))
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("value"))
    {
        return fld;
    }
    if !labels.is_empty() {
        let mut keys: Vec<&String> = labels.keys().collect();
        keys.sort();
        return keys
            .into_iter()
            .map(|k| format!("{k}={}", labels[k]))
            .collect::<Vec<_>>()
            .join(", ");
    }
    fallback.to_string()
}

fn default_series_id(
    display_name: &str,
    labels: &HashMap<String, String>,
    frame_count: usize,
    value_count: usize,
    meter_id: &MeterId,
    frame_idx: usize,
    val_idx: usize,
) -> String {
    if !labels.is_empty() {
        let mut keys: Vec<&String> = labels.keys().collect();
        keys.sort();
        let sorted = keys
            .into_iter()
            .map(|k| format!("{k}={}", labels[k]))
            .collect::<Vec<_>>()
            .join(",");
        return format!("{display_name}{{{sorted}}}");
    }
    if frame_count == 1 && value_count == 1 {
        meter_id.as_str().to_string()
    } else {
        format!("{display_name}#{frame_idx}-{val_idx}")
    }
}

fn parse_iso8601_duration(s: &str) -> Option<f64> {
    let rest = s.strip_prefix('p')?;
    let (date_part, time_part) = match rest.split_once('t') {
        Some((d, t)) => (d, Some(t)),
        None => (rest, None),
    };
    let mut total = 0.0;
    let mut buf = String::new();
    for ch in date_part.chars() {
        if ch.is_ascii_digit() {
            buf.push(ch);
        } else {
            let n: f64 = buf.parse().ok()?;
            buf.clear();
            match ch {
                'w' => total += n * 604_800.0,
                'd' => total += n * 86_400.0,
                _ => return None,
            }
        }
    }
    if !buf.is_empty() {
        return None;
    }
    if let Some(tp) = time_part {
        for ch in tp.chars() {
            if ch.is_ascii_digit() {
                buf.push(ch);
            } else {
                let n: f64 = buf.parse().ok()?;
                buf.clear();
                match ch {
                    'h' => total += n * 3_600.0,
                    'm' => total += n * 60.0,
                    's' => total += n,
                    _ => return None,
                }
            }
        }
        if !buf.is_empty() {
            return None;
        }
    }
    if total > 0.0 { Some(total) } else { None }
}

fn parse_number_unit(s: &str) -> Option<f64> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let num: f64 = s[start..i].parse().ok()?;
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let unit_start = j;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            let unit = &s[unit_start..j];
            let mult = match unit {
                "h" | "hr" | "hrs" | "hour" | "hours" => Some(3_600.0),
                "d" | "day" | "days" => Some(86_400.0),
                "w" | "wk" | "week" | "weeks" => Some(604_800.0),
                "m" | "min" | "mins" | "minute" | "minutes" => Some(60.0),
                _ => None,
            };
            if let Some(m) = mult {
                return Some(num * m);
            }
        } else {
            i += 1;
        }
    }
    None
}

pub struct GrafanaProvider {
    pub meter_id: MeterId,
    pub client: Arc<dyn GrafanaQuerying>,
    pub thresholds: Thresholds,
    pub bucket_prefix: Option<String>,
    pub bucket_id: Option<String>,
    pub format: Option<GrafanaQueryFormat>,
    pub fields: Option<GrafanaFieldMapping>,
    pub is_custom_query: bool,
    pub lookback_days: i32,
    pub stale_note_age_secs: f64,
    pub source_label: String,
}

#[async_trait]
impl UsageProvider for GrafanaProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        let data = self
            .client
            .query_quota_snapshots(self.lookback_days.clamp(1, 30))
            .await?;
        let mut snapshot = GrafanaQuotaParser::parse(
            &data,
            now,
            &self.thresholds,
            &self.meter_id,
            self.bucket_prefix.as_deref(),
            self.bucket_id.as_deref(),
            self.format,
            self.fields.as_ref(),
            self.is_custom_query,
            &self.source_label,
        )?;
        let age_secs = (now - snapshot.observed_at).num_milliseconds() as f64 / 1000.0;
        if self.stale_note_age_secs > 0.0 && age_secs > self.stale_note_age_secs {
            snapshot.note = Some(format!(
                "Grafana data from {}",
                format_relative(snapshot.observed_at, now)
            ));
        }
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::OsCredentialStore;
    use crate::providers::http_client::HttpResponse;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingTransport {
        calls: AtomicUsize,
        body: Vec<u8>,
    }

    #[async_trait]
    impl HttpTransport for CountingTransport {
        async fn send(&self, _req: HttpRequest) -> Result<HttpResponse, ProviderError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30)).await;
            Ok(HttpResponse {
                status: 200,
                body: self.body.clone(),
            })
        }
    }

    #[test]
    fn sql_identifier_guard_allows_qualified_and_rejects_injection() {
        assert!(is_safe_sql_identifier("quota_snapshots"));
        assert!(is_safe_sql_identifier("public.quota_snapshots"));
        assert!(is_safe_sql_identifier("db.public.quota_snapshots"));
        assert!(!is_safe_sql_identifier(""));
        assert!(!is_safe_sql_identifier("1bad"));
        assert!(!is_safe_sql_identifier("quota_snapshots; DROP TABLE users;"));
        assert!(!is_safe_sql_identifier("a.b.c.d"));
    }

    #[test]
    fn grafana_parser_handles_legacy_custom_sql_prometheus_and_errors() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let reset = 1_800_400_000;

        // 1. Legacy quota_snapshots
        let legacy = serde_json::json!({
            "results": {
                "A": {
                    "frames": [{
                        "schema": {
                            "fields": [
                                {"name": "ts_epoch"},
                                {"name": "bucket_id"},
                                {"name": "group_name"},
                                {"name": "window_kind"},
                                {"name": "remaining_fraction"},
                                {"name": "reset_epoch"}
                            ]
                        },
                        "data": {
                            "values": [
                                [1799990000, 1799995000],
                                ["gemini-pro-weekly", "gemini-pro-weekly"],
                                ["Gemini", "Gemini"],
                                ["weekly", "weekly"],
                                [0.75, 0.60],
                                [reset, reset]
                            ]
                        }
                    }]
                }
            }
        });
        let snap = GrafanaQuotaParser::parse(
            legacy.to_string().as_bytes(),
            now,
            &Thresholds::default(),
            &MeterId::new("gem"),
            Some("gemini-"),
            None,
            None,
            None,
            false,
            "grafana",
        )
        .unwrap();
        assert!((snap.used_percent - 40.0).abs() < 0.01);
        assert_eq!(snap.window_seconds, Some(604_800.0));
        assert_eq!(snap.historical_samples.len(), 2);

        // 2. Custom SQL table frame with filter
        let custom = serde_json::json!({
            "results": {
                "A": {
                    "frames": [{
                        "schema": {
                            "fields": [
                                {"name": "ts", "type": "time"},
                                {"name": "team", "type": "string"},
                                {"name": "pct_left", "type": "number"}
                            ]
                        },
                        "data": {
                            "values": [
                                [1799990000000_i64, 1799995000000_i64],
                                ["alpha", "beta"],
                                [80.0, 25.0]
                            ]
                        }
                    }]
                }
            }
        });
        let fields = GrafanaFieldMapping {
            value_kind: Some(GrafanaValueKind::RemainingPercent),
            filter_column: Some("team".to_string()),
            filter_value: Some("beta".to_string()),
            fixed_window_seconds: Some(604_800.0),
            ..Default::default()
        };
        let custom_snap = GrafanaQuotaParser::parse(
            custom.to_string().as_bytes(),
            now,
            &Thresholds::default(),
            &MeterId::new("team-beta"),
            None,
            None,
            Some(GrafanaQueryFormat::Table),
            Some(&fields),
            true,
            "grafana",
        )
        .unwrap();
        assert!((custom_snap.used_percent - 75.0).abs() < 0.01);

        // 3. Prometheus time-series frame
        let prom = serde_json::json!({
            "results": {
                "A": {
                    "frames": [{
                        "schema": {
                            "fields": [
                                {"name": "Time", "type": "time"},
                                {"name": "Value", "type": "number", "labels": {"model": "sonnet"}}
                            ]
                        },
                        "data": {
                            "values": [
                                [1799990000000_i64, 1799995000000_i64],
                                [0.20, 0.35]
                            ]
                        }
                    }]
                }
            }
        });
        let prom_fields = GrafanaFieldMapping {
            value_kind: Some(GrafanaValueKind::UsedFraction),
            metric_labels: Some(HashMap::from([("model".to_string(), "sonnet".to_string())])),
            fixed_window_seconds: Some(86_400.0),
            ..Default::default()
        };
        let prom_snap = GrafanaQuotaParser::parse(
            prom.to_string().as_bytes(),
            now,
            &Thresholds::default(),
            &MeterId::new("prom"),
            None,
            None,
            Some(GrafanaQueryFormat::TimeSeries),
            Some(&prom_fields),
            true,
            "grafana",
        )
        .unwrap();
        assert!((prom_snap.used_percent - 35.0).abs() < 0.01);
        assert_eq!(prom_snap.window_seconds, Some(86_400.0));

        // 4. Error frame
        let err_json = br#"{"results":{"A":{"error":"db timeout"}}}"#;
        let err = GrafanaQuotaParser::parse(
            err_json,
            now,
            &Thresholds::default(),
            &MeterId::new("err"),
            None,
            None,
            None,
            None,
            false,
            "grafana",
        )
        .unwrap_err();
        assert!(err.to_string().contains("db timeout"));
    }

    #[tokio::test]
    async fn coalescing_grafana_client_deduplicates_concurrent_requests() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let body = serde_json::json!({
            "results": {
                "A": {
                    "frames": [{
                        "schema": {
                            "fields": [
                                {"name": "ts_epoch"},
                                {"name": "bucket_id"},
                                {"name": "remaining_fraction"}
                            ]
                        },
                        "data": {
                            "values": [
                                [1799995000, 1799995000],
                                ["gemini-pro-weekly", "codex-plus-weekly"],
                                [0.55, 0.75]
                            ]
                        }
                    }]
                }
            }
        });
        let transport = Arc::new(CountingTransport {
            calls: AtomicUsize::new(0),
            body: body.to_string().into_bytes(),
        });
        let raw_client = Arc::new(HTTPGrafanaClient::new(
            "https://grafana.example.com",
            "pg-uid",
            None,
            None,
            None,
            None,
            None,
            None,
            Duration::from_secs(20),
            None,
            None,
            transport.clone(),
            Arc::new(OsCredentialStore),
        ));
        let coalescing: Arc<dyn GrafanaQuerying> =
            Arc::new(CoalescingGrafanaClient::new(raw_client, Duration::from_secs(10)));

        let p1 = GrafanaProvider {
            meter_id: MeterId::new("m1"),
            client: Arc::clone(&coalescing),
            thresholds: Thresholds::default(),
            bucket_prefix: Some("gemini-".to_string()),
            bucket_id: None,
            format: None,
            fields: None,
            is_custom_query: false,
            lookback_days: 8,
            stale_note_age_secs: 2700.0,
            source_label: "grafana".to_string(),
        };
        let p2 = GrafanaProvider {
            meter_id: MeterId::new("m2"),
            client: Arc::clone(&coalescing),
            thresholds: Thresholds::default(),
            bucket_prefix: Some("codex-".to_string()),
            bucket_id: None,
            format: None,
            fields: None,
            is_custom_query: false,
            lookback_days: 8,
            stale_note_age_secs: 2700.0,
            source_label: "grafana".to_string(),
        };

        let (r1, r2) = tokio::join!(p1.fetch(now), p2.fetch(now));
        let s1 = r1.unwrap();
        let s2 = r2.unwrap();
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
        assert!((s1.used_percent - 45.0).abs() < 0.01);
        assert!((s2.used_percent - 25.0).abs() < 0.01);
    }
}
