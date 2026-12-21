use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::sync::Arc;
use std::time::Duration;

use crate::models::{MeterId, UsageSnapshot};
use crate::payload::PacerPayload;

use super::script_runner::ScriptRunner;
use super::{ProviderError, UsageProvider};

pub struct ScriptProvider {
    pub meter_id: MeterId,
    pub script_name: String,
    pub arguments: Vec<String>,
    pub timeout: Duration,
    pub source_label: String,
    pub runner: Arc<dyn ScriptRunner>,
}

#[async_trait]
impl UsageProvider for ScriptProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        let output = self
            .runner
            .run_script(&self.script_name, &self.arguments, self.timeout)
            .await?;
        Ok(PacerPayload::parse(
            &output,
            &self.meter_id,
            &self.source_label,
            now,
        )?)
    }
}
