use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use url::Url;

use crate::config::{HTTPAuthConfig, HTTPExtractConfig};
use crate::json_helpers::{epoch_or_iso, json_path_extract, value_as_f64, value_as_string};
use crate::models::{MeterId, UsageSample, UsageSnapshot, WindowSecondsLimit};
use crate::payload::PacerPayload;

use super::credentials::{CredentialStore, resolve_auth_token};
use super::http_client::{HttpRequest, HttpTransport, http_error_summary};
use super::{ProviderError, UsageProvider};

pub struct HTTPProvider {
    pub meter_id: MeterId,
    pub url: Url,
    pub method: String,
    pub headers: HashMap<String, String>,
    pub body: Option<Vec<u8>>,
    pub auth: Option<HTTPAuthConfig>,
    pub extract: Option<HTTPExtractConfig>,
    pub timeout: Duration,
    pub source_label: String,
    pub base_dir: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub transport: Arc<dyn HttpTransport>,
    pub creds: Arc<dyn CredentialStore>,
    pub env_override: Option<HashMap<String, String>>,
}

impl HTTPProvider {
    pub fn parse_extracted(
        data: &[u8],
        extract: &HTTPExtractConfig,
        meter_id: &MeterId,
        source_label: &str,
        now: DateTime<Utc>,
    ) -> Result<UsageSnapshot, ProviderError> {
        let root: Value = serde_json::from_slice(data).map_err(|e| {
            ProviderError::ParseError(format!(
                "HTTP meter \"{}\": invalid JSON ({e})",
                meter_id.as_str()
            ))
        })?;
        let scale = extract.percent_scale.unwrap_or(1.0);

        let used_percent = if let Some(ref path) = extract.used_percent {
            let v = json_path_extract(&root, path)
                .and_then(|v| value_as_f64(Some(v)))
                .ok_or_else(|| {
                    ProviderError::ParseError(format!(
                        "HTTP extract for \"{}\" could not resolve usedPercent",
                        meter_id.as_str()
                    ))
                })?;
            v * scale
        } else if let Some(ref path) = extract.remaining_percent {
            let v = json_path_extract(&root, path)
                .and_then(|v| value_as_f64(Some(v)))
                .ok_or_else(|| {
                    ProviderError::ParseError(format!(
                        "HTTP extract for \"{}\" could not resolve remainingPercent",
                        meter_id.as_str()
                    ))
                })?;
            100.0 - (v * scale)
        } else if let (Some(used_path), Some(limit_path)) = (&extract.used, &extract.limit) {
            let used = json_path_extract(&root, used_path).and_then(|v| value_as_f64(Some(v)));
            let limit = json_path_extract(&root, limit_path).and_then(|v| value_as_f64(Some(v)));
            match (used, limit) {
                (Some(u), Some(l)) if l > 0.0 => (u / l) * 100.0,
                _ => {
                    return Err(ProviderError::ParseError(format!(
                        "HTTP extract for \"{}\" could not resolve usedPercent, remainingPercent, or used/limit",
                        meter_id.as_str()
                    )));
                }
            }
        } else {
            return Err(ProviderError::ParseError(format!(
                "HTTP extract for \"{}\" could not resolve usedPercent, remainingPercent, or used/limit",
                meter_id.as_str()
            )));
        };

        if !used_percent.is_finite() {
            return Err(ProviderError::ParseError(format!(
                "HTTP extract for \"{}\" produced non-finite usedPercent",
                meter_id.as_str()
            )));
        }

        let window_seconds = extract
            .window_seconds
            .as_deref()
            .and_then(|p| json_path_extract(&root, p))
            .and_then(|v| WindowSecondsLimit::validated(value_as_f64(Some(v))))
            .or_else(|| WindowSecondsLimit::validated(extract.fixed_window_seconds));

        let resets_at = extract
            .resets_at
            .as_deref()
            .and_then(|p| epoch_or_iso(json_path_extract(&root, p)));
        let observed_at = extract
            .observed_at
            .as_deref()
            .and_then(|p| epoch_or_iso(json_path_extract(&root, p)))
            .unwrap_or(now);
        let detail = extract
            .detail
            .as_deref()
            .and_then(|p| value_as_string(json_path_extract(&root, p)));
        let note = extract
            .note
            .as_deref()
            .and_then(|p| value_as_string(json_path_extract(&root, p)));

        let mut history = Vec::new();
        if let (Some(ts_path), Some(val_path)) =
            (&extract.history_timestamps, &extract.history_values)
        {
            if let (Some(Value::Array(ts_arr)), Some(Value::Array(val_arr))) = (
                json_path_extract(&root, ts_path),
                json_path_extract(&root, val_path),
            ) {
                let is_remaining = extract.history_values_are_remaining.unwrap_or(false);
                for (ts_v, val_v) in ts_arr.iter().zip(val_arr.iter()) {
                    let Some(ts) = epoch_or_iso(Some(ts_v)) else {
                        continue;
                    };
                    let Some(raw_val) = value_as_f64(Some(val_v)) else {
                        continue;
                    };
                    let scaled = raw_val * scale;
                    let u = if is_remaining { 100.0 - scaled } else { scaled };
                    if u.is_finite() {
                        history.push(UsageSample::new(ts, u));
                    }
                }
            }
        }

        Ok(UsageSnapshot {
            meter_id: meter_id.clone(),
            used_percent,
            window_seconds,
            window_inferred: false,
            resets_at,
            detail,
            source: source_label.to_string(),
            note,
            observed_at,
            fetched_at: now,
            others: Vec::new(),
            historical_samples: history,
        })
    }
}

#[async_trait]
impl UsageProvider for HTTPProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        let mut headers = self.headers.clone();
        if let Some(ref body) = self.body {
            let has_ct = headers
                .keys()
                .any(|k| k.eq_ignore_ascii_case("content-type"));
            if !has_ct {
                headers.insert("Content-Type".to_string(), "application/json".to_string());
            }
            let _ = body;
        }
        if let Some(ref auth) = self.auth {
            let env_fn = |k: &str| -> Option<String> {
                if let Some(ref map) = self.env_override {
                    map.get(k).cloned()
                } else {
                    std::env::var(k).ok()
                }
            };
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

        let req = HttpRequest {
            method: self.method.to_ascii_uppercase(),
            url: self.url.to_string(),
            headers,
            body: self.body.clone(),
            timeout: self.timeout,
        };
        let resp = self.transport.send(req).await?;
        if !(200..=299).contains(&resp.status) {
            let detail = http_error_summary(&resp.body);
            let host = self
                .url
                .host_str()
                .unwrap_or_else(|| self.url.as_str());
            let suffix = if detail.is_empty() {
                String::new()
            } else {
                format!(" ({detail})")
            };
            return Err(ProviderError::HttpStatus {
                code: resp.status,
                body: format!("from {host}{suffix}"),
            });
        }

        if let Some(ref extract) = self.extract {
            Self::parse_extracted(
                &resp.body,
                extract,
                &self.meter_id,
                &self.source_label,
                now,
            )
        } else {
            Ok(PacerPayload::parse(
                &resp.body,
                &self.meter_id,
                &self.source_label,
                now,
            )?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::OsCredentialStore;
    use crate::providers::http_client::HttpResponse;
    use std::fs;

    struct MockTransport(Box<dyn Fn(&HttpRequest) -> Result<HttpResponse, ProviderError> + Send + Sync>);

    #[async_trait]
    impl HttpTransport for MockTransport {
        async fn send(&self, req: HttpRequest) -> Result<HttpResponse, ProviderError> {
            (self.0)(&req)
        }
    }

    #[tokio::test]
    async fn http_provider_extract_and_token_file_auth() {
        let tmp_dir = std::env::temp_dir().join(format!("sap-http-{}", std::process::id()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let token_path = tmp_dir.join("api.token");
        fs::write(&token_path, "secret-value-123\n").unwrap();

        let transport = Arc::new(MockTransport(Box::new(|req| {
            assert_eq!(
                req.headers.get("Authorization").map(String::as_str),
                Some("Bearer secret-value-123")
            );
            let body = r#"{
              "data": {
                "usage": 45,
                "limit": 100,
                "reset_at": "2027-01-22T00:00:00Z",
                "series": {
                  "times": [1799900000000, 1799903600000],
                  "remaining": [0.70, 0.55]
                }
              }
            }"#;
            Ok(HttpResponse {
                status: 200,
                body: body.as_bytes().to_vec(),
            })
        })));

        let provider = HTTPProvider {
            meter_id: MeterId::new("budget"),
            url: Url::parse("https://api.example.com/usage").unwrap(),
            method: "GET".to_string(),
            headers: HashMap::new(),
            body: None,
            auth: Some(HTTPAuthConfig {
                token_file: Some("api.token".to_string()),
                ..Default::default()
            }),
            extract: Some(HTTPExtractConfig {
                used: Some("data.usage".to_string()),
                limit: Some("data.limit".to_string()),
                percent_scale: Some(100.0),
                fixed_window_seconds: Some(604_800.0),
                resets_at: Some("data.reset_at".to_string()),
                history_timestamps: Some("data.series.times".to_string()),
                history_values: Some("data.series.remaining".to_string()),
                history_values_are_remaining: Some(true),
                ..Default::default()
            }),
            timeout: Duration::from_secs(20),
            source_label: "http".to_string(),
            base_dir: Some(tmp_dir.clone()),
            home: None,
            transport,
            creds: Arc::new(OsCredentialStore),
            env_override: None,
        };

        let now = DateTime::from_timestamp(1_799_910_000, 0).unwrap();
        let snap = provider.fetch(now).await.unwrap();
        let _ = fs::remove_dir_all(&tmp_dir);

        assert!((snap.used_percent - 45.0).abs() < 0.01);
        assert_eq!(snap.window_seconds, Some(604_800.0));
        assert_eq!(snap.historical_samples.len(), 2);
        assert!((snap.historical_samples[0].used_percent - 30.0).abs() < 0.01);
        assert!((snap.historical_samples[1].used_percent - 45.0).abs() < 0.01);
    }
}
