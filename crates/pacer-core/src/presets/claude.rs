use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::config::PacerConfig;
use crate::format::format_relative;
use crate::models::{MeterId, UsageSnapshot};
use crate::providers::credentials::{CredentialStore, default_home_dir};
use crate::providers::http_client::{HttpRequest, HttpTransport, http_error_summary};
use crate::providers::{ProviderError, UsageProvider};

use super::claude_parser::{ClaudeCredentials, ClaudeParser};

pub const DEFAULT_CLAUDE_KEYCHAIN_SERVICE: &str = "Claude Code-credentials";

pub struct ClaudeProvider {
    pub meter_id: MeterId,
    pub home: PathBuf,
    pub credentials_path: Option<String>,
    pub keychain_service: Option<String>,
    pub sandboxed: bool,
    pub transport: Arc<dyn HttpTransport>,
    pub creds: Arc<dyn CredentialStore>,
}

impl ClaudeProvider {
    pub fn resolved_credentials_path(&self) -> Option<PathBuf> {
        match self.credentials_path.as_deref().map(str::trim) {
            None => Some(self.home.join(".claude").join(".credentials.json")),
            Some("") => None,
            Some(p) => {
                let env_fn = |k: &str| std::env::var(k).ok();
                Some(PacerConfig::expand_path(p, None, Some(&self.home), &env_fn))
            }
        }
    }

    pub fn resolved_keychain_service(&self) -> Option<&str> {
        match self.keychain_service.as_deref().map(str::trim) {
            None => Some(DEFAULT_CLAUDE_KEYCHAIN_SERVICE),
            Some("") => None,
            Some(s) => Some(s),
        }
    }

    pub fn select_freshest<'a>(
        candidates: &[Option<&'a ClaudeCredentials>],
        now: DateTime<Utc>,
    ) -> Option<&'a ClaudeCredentials> {
        let cutoff = now + ChronoDuration::seconds(60);
        for c in candidates.iter().flatten() {
            if c.expires_at.is_none_or(|exp| exp > cutoff) {
                return Some(c);
            }
        }
        None
    }

    pub fn claude_code_user_agent(home: &std::path::Path) -> String {
        let dir = home.join(".local/share/claude/versions");
        let Ok(entries) = fs::read_dir(dir) else {
            return "claude-code/2.1.328".to_string();
        };
        let mut versions: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.chars().next().is_some_and(|c| c.is_ascii_digit()))
            .collect();
        versions.sort();
        let newest = versions.last().map(String::as_str).unwrap_or("2.1.328");
        format!("claude-code/{newest}")
    }
}

#[async_trait]
impl UsageProvider for ClaudeProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        if self.sandboxed {
            return Err(ProviderError::SandboxBlocked(
                "Built-in Claude preset requires the Direct build; in App Store mode use a script or file feed".to_string(),
            ));
        }

        let file_candidate = self
            .resolved_credentials_path()
            .and_then(|p| fs::read(p).ok())
            .and_then(|d| ClaudeParser::parse_credentials(&d).ok());

        let mut kc_with_user: Option<ClaudeCredentials> = None;
        let mut kc_no_user: Option<ClaudeCredentials> = None;
        if let Some(service) = self.resolved_keychain_service() {
            let user = std::env::var("USER")
                .or_else(|_| std::env::var("USERNAME"))
                .unwrap_or_default();
            if !user.is_empty() {
                if let Ok(Some(raw)) = self.creds.read(service, &user) {
                    kc_with_user = ClaudeParser::parse_credentials(raw.as_bytes()).ok();
                }
            }
            if let Ok(Some(raw)) = self.creds.read(service, "") {
                kc_no_user = ClaudeParser::parse_credentials(raw.as_bytes()).ok();
            }
        }

        let candidates = [
            kc_with_user.as_ref(),
            kc_no_user.as_ref(),
            file_candidate.as_ref(),
        ];
        let Some(chosen) = Self::select_freshest(&candidates, now) else {
            if candidates.iter().all(|c| c.is_none()) {
                if let Some(service) = self.resolved_keychain_service() {
                    return Err(ProviderError::AuthMissing(format!(
                        "Not logged in to Claude Code (no Keychain item \"{service}\")"
                    )));
                }
                return Err(ProviderError::AuthMissing(
                    "Not logged in to Claude Code (no credentials found)".to_string(),
                ));
            }
            let expires_at = candidates.iter().flatten().next().and_then(|c| c.expires_at);
            let relative = expires_at
                .map(|exp| format_relative(exp, now))
                .unwrap_or_else(|| "already".to_string());
            return Err(ProviderError::AuthMissing(format!(
                "Claude token expired {relative} — run `claude` to refresh"
            )));
        };

        let subscription_type = chosen
            .subscription_type
            .clone()
            .or_else(|| kc_with_user.as_ref().and_then(|c| c.subscription_type.clone()))
            .or_else(|| kc_no_user.as_ref().and_then(|c| c.subscription_type.clone()))
            .or_else(|| file_candidate.as_ref().and_then(|c| c.subscription_type.clone()));

        let mut headers = HashMap::new();
        headers.insert(
            "Authorization".to_string(),
            format!("Bearer {}", chosen.access_token),
        );
        headers.insert(
            "anthropic-beta".to_string(),
            "oauth-2025-04-20".to_string(),
        );
        headers.insert(
            "User-Agent".to_string(),
            Self::claude_code_user_agent(&self.home),
        );

        let req = HttpRequest {
            method: "GET".to_string(),
            url: "https://api.anthropic.com/api/oauth/usage".to_string(),
            headers,
            body: None,
            timeout: Duration::from_secs(20),
        };
        let resp = self.transport.send(req).await?;
        match resp.status {
            200 => {
                let mut snap = ClaudeParser::parse_usage(&resp.body, &self.meter_id, now)?;
                snap.detail = subscription_type.map(|s| format!("plan: {s}"));
                Ok(snap)
            }
            401 | 403 => Err(ProviderError::AuthMissing(format!(
                "Claude rejected the token (HTTP {}) — run `claude` to refresh it",
                resp.status
            ))),
            429 => Err(ProviderError::HttpStatus {
                code: 429,
                body: "Anthropic rate-limited the usage query (HTTP 429); will retry".to_string(),
            }),
            code => Err(ProviderError::HttpStatus {
                code,
                body: http_error_summary(&resp.body),
            }),
        }
    }
}

pub fn default_claude_home() -> PathBuf {
    default_home_dir()
}
