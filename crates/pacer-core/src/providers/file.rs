use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;

use crate::models::{MeterId, UsageSnapshot};
use crate::payload::PacerPayload;

use super::http_client::MAX_BODY_BYTES;
use super::{ProviderError, UsageProvider};

pub struct FileProvider {
    pub meter_id: MeterId,
    pub file_path: PathBuf,
    pub source_label: String,
}

impl FileProvider {
    pub fn new(
        meter_id: impl Into<MeterId>,
        file_path: PathBuf,
        source_label: impl Into<String>,
    ) -> Self {
        Self {
            meter_id: meter_id.into(),
            file_path,
            source_label: source_label.into(),
        }
    }
}

#[async_trait]
impl UsageProvider for FileProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        let file = File::open(&self.file_path).map_err(|e| {
            ProviderError::IoError(format!(
                "Could not read file {}: {e}",
                self.file_path.display()
            ))
        })?;
        let mut data = Vec::new();
        let mut limited = file.take((MAX_BODY_BYTES + 1) as u64);
        limited.read_to_end(&mut data).map_err(|e| {
            ProviderError::IoError(format!(
                "Could not read file {}: {e}",
                self.file_path.display()
            ))
        })?;
        if data.len() > MAX_BODY_BYTES {
            return Err(ProviderError::IoError(format!(
                "File {} exceeded {} bytes",
                self.file_path.display(),
                MAX_BODY_BYTES
            )));
        }

        let mut snapshot = PacerPayload::parse(&data, &self.meter_id, &self.source_label, now)?;
        if snapshot.observed_at == now {
            if let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&data) {
                if !map.contains_key("observedAt") && !map.contains_key("observed_at") {
                    if let Ok(meta) = fs::metadata(&self.file_path) {
                        if let Ok(mtime) = meta.modified() {
                            snapshot.observed_at = DateTime::<Utc>::from(mtime);
                        }
                    }
                }
            }
        }
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn file_provider_reads_pacer_payload() {
        let tmp = std::env::temp_dir().join(format!("sap-file-{}.json", std::process::id()));
        fs::write(
            &tmp,
            r#"{"usedPercent": 61.2, "windowSeconds": 604800, "detail": "Local feed"}"#,
        )
        .unwrap();

        let provider = FileProvider::new("feed", tmp.clone(), "file");
        let snap = provider.fetch(Utc::now()).await.unwrap();
        let _ = fs::remove_file(&tmp);

        assert!((snap.used_percent - 61.2).abs() < 0.01);
        assert_eq!(snap.detail.as_deref(), Some("Local feed"));
        assert_eq!(snap.source, "file");
    }
}
