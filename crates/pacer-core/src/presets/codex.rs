use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::config::PacerConfig;
use crate::format::{format_clock, format_relative};
use crate::models::{MeterId, UsageSnapshot};
use crate::providers::http_client::{HttpRequest, HttpTransport, http_error_summary};
use crate::providers::{ProviderError, UsageProvider};

use super::codex_parser::{CodexAuth, CodexParser};

pub struct CodexProvider {
    pub meter_id: MeterId,
    pub home: PathBuf,
    pub auth_path: Option<String>,
    pub sessions_dir: Option<String>,
    pub sandboxed: bool,
    pub local_offset_secs: i32,
    pub transport: Arc<dyn HttpTransport>,
}

impl CodexProvider {
    pub fn resolved_auth_path(&self) -> Option<PathBuf> {
        match self.auth_path.as_deref().map(str::trim) {
            None => Some(self.home.join(".codex").join("auth.json")),
            Some("") => None,
            Some(p) => {
                let env_fn = |k: &str| std::env::var(k).ok();
                Some(PacerConfig::expand_path(p, None, Some(&self.home), &env_fn))
            }
        }
    }

    pub fn resolved_sessions_dir(&self) -> Option<PathBuf> {
        match self.sessions_dir.as_deref().map(str::trim) {
            None => Some(self.home.join(".codex").join("sessions")),
            Some("") => None,
            Some(p) => {
                let env_fn = |k: &str| std::env::var(k).ok();
                Some(PacerConfig::expand_path(p, None, Some(&self.home), &env_fn))
            }
        }
    }

    pub fn select_freshest<'a>(
        candidates: &[Option<&'a CodexAuth>],
        now: DateTime<Utc>,
    ) -> Option<&'a CodexAuth> {
        let cutoff = now + ChronoDuration::seconds(60);
        for c in candidates.iter().flatten() {
            if c.expires_at.is_none_or(|exp| exp > cutoff) {
                return Some(c);
            }
        }
        None
    }
}

#[async_trait]
impl UsageProvider for CodexProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        if self.sandboxed {
            return Err(ProviderError::SandboxBlocked(
                "Built-in Codex preset requires the Direct build; in App Store mode use a script or file feed".to_string(),
            ));
        }

        let auth_path = self.resolved_auth_path();
        let file_candidate = auth_path
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|d| CodexParser::parse_auth(&d).ok());

        let live_error: String;
        if let Some(auth) = Self::select_freshest(&[file_candidate.as_ref()], now) {
            let mut headers = HashMap::new();
            headers.insert(
                "Authorization".to_string(),
                format!("Bearer {}", auth.access_token),
            );
            if let Some(ref account_id) = auth.account_id {
                headers.insert("ChatGPT-Account-Id".to_string(), account_id.clone());
            }
            let req = HttpRequest {
                method: "GET".to_string(),
                url: "https://chatgpt.com/backend-api/wham/usage".to_string(),
                headers,
                body: None,
                timeout: Duration::from_secs(20),
            };
            match self.transport.send(req).await {
                Ok(resp) => match resp.status {
                    200 => return CodexParser::parse_wham_usage(&resp.body, &self.meter_id, now),
                    401 | 403 => {
                        live_error = format!(
                            "Codex rejected the token (HTTP {}) — run `codex` to refresh login",
                            resp.status
                        );
                    }
                    code => {
                        live_error = format!(
                            "Codex usage HTTP {code} {}",
                            http_error_summary(&resp.body)
                        );
                    }
                },
                Err(e) => {
                    live_error = e.to_string();
                }
            }
        } else if file_candidate.is_none() {
            if let Some(ref p) = auth_path {
                live_error = format!("Not logged in to Codex ({} missing)", p.display());
            } else {
                live_error = "Not logged in to Codex (no auth file configured)".to_string();
            }
        } else {
            let exp = file_candidate.as_ref().and_then(|c| c.expires_at);
            live_error = exp
                .map(|d| {
                    format!(
                        "Codex login expired {} — run `codex` once to refresh it",
                        format_relative(d, now)
                    )
                })
                .unwrap_or_else(|| {
                    "Codex login expired — run `codex` once to refresh it".to_string()
                });
        }

        let Some(dir) = self.resolved_sessions_dir() else {
            return Err(ProviderError::AuthMissing(live_error));
        };
        let Some(mut snap) =
            CodexParser::latest_session_snapshot(&dir, &self.meter_id, now, 10)
        else {
            return Err(ProviderError::AuthMissing(live_error));
        };

        if snap.resets_at.is_none_or(|r| r > now) {
            snap.note = Some(format!("{live_error} (showing last session log)"));
            return Ok(snap);
        }

        Err(ProviderError::AuthMissing(format!(
            "{live_error}. Last session log ({}) is from a window that has already reset.",
            format_clock(snap.observed_at, now, self.local_offset_secs)
        )))
    }
}
