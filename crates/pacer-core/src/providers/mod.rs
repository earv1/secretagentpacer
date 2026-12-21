use async_trait::async_trait;
use chrono::{DateTime, Utc};
use thiserror::Error;

use crate::models::{MeterId, UsageSnapshot};
use crate::payload::PayloadError;

pub mod command;
pub mod credentials;
pub mod demo;
pub mod file;
pub mod factory;
pub mod grafana;
pub mod http;
pub mod http_client;
pub mod process;
pub mod script;
pub mod script_runner;
pub mod store;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProviderError {
    #[error("{0}")]
    NotConfigured(String),
    #[error("{0}")]
    AuthMissing(String),
    #[error("HTTP {code}: {body}")]
    HttpStatus { code: u16, body: String },
    #[error("Network error: {0}")]
    Network(String),
    #[error("Command failed: {0}")]
    CommandFailed(String),
    #[error("Script failed: {0}")]
    ScriptFailed(String),
    #[error("{0}")]
    ParseError(String),
    #[error("I/O error: {0}")]
    IoError(String),
    #[error("{0}")]
    SandboxBlocked(String),
    #[error("{0}")]
    Timeout(String),
}

impl From<PayloadError> for ProviderError {
    fn from(err: PayloadError) -> Self {
        Self::ParseError(err.0)
    }
}

#[async_trait]
pub trait UsageProvider: Send + Sync {
    fn meter_id(&self) -> &MeterId;
    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError>;
}
