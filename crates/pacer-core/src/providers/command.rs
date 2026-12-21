use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::config::PacerConfig;
use crate::models::{MeterId, UsageSnapshot};
use crate::payload::PacerPayload;

use super::credentials::default_home_dir;
use super::process::{MAX_OUTPUT_BYTES, ProcessRunner};
use super::{ProviderError, UsageProvider};

pub struct CommandProvider {
    pub meter_id: MeterId,
    pub command: Vec<String>,
    pub timeout: Duration,
    pub source_label: String,
    pub runner: Arc<dyn ProcessRunner>,
    pub base_dir: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub sandboxed: bool,
}

#[async_trait]
impl UsageProvider for CommandProvider {
    fn meter_id(&self) -> &MeterId {
        &self.meter_id
    }

    async fn fetch(&self, now: DateTime<Utc>) -> Result<UsageSnapshot, ProviderError> {
        if self.sandboxed {
            return Err(ProviderError::SandboxBlocked(
                "Command sources require the Direct build; in Mac App Store mode use a \"script\" in Application Scripts".to_string(),
            ));
        }

        let raw_exe = self
            .command
            .first()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ProviderError::NotConfigured(format!(
                    "Meter \"{}\" has an empty command",
                    self.meter_id.as_str()
                ))
            })?;

        let home_buf = self.home.clone().unwrap_or_else(default_home_dir);
        let env_fn = |k: &str| std::env::var(k).ok();
        let exe_path = PacerConfig::expand_path(raw_exe, self.base_dir.as_deref(), Some(&home_buf), &env_fn);
        let exe = exe_path.to_string_lossy().into_owned();
        let args: Vec<String> = self.command[1..]
            .iter()
            .map(|arg| {
                if arg.starts_with("~/") {
                    PacerConfig::expand_path(arg, None, Some(&home_buf), &env_fn)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    arg.clone()
                }
            })
            .collect();

        let res = self
            .runner
            .run(&exe, &args, self.timeout, MAX_OUTPUT_BYTES)
            .await?;
        if res.timed_out {
            return Err(ProviderError::Timeout(format!(
                "Command for \"{}\" timed out after {}s",
                self.meter_id.as_str(),
                self.timeout.as_secs()
            )));
        }
        if res.exit_code != 0 {
            let err_text = String::from_utf8_lossy(&res.stderr).trim().to_string();
            let suffix = if err_text.is_empty() {
                String::new()
            } else {
                format!(": {}", err_text.chars().take(160).collect::<String>())
            };
            return Err(ProviderError::CommandFailed(format!(
                "Command exited {}{}",
                res.exit_code, suffix
            )));
        }
        Ok(PacerPayload::parse(
            &res.stdout,
            &self.meter_id,
            &self.source_label,
            now,
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::process::ProcessOutput;

    struct MockRunner(Box<dyn Fn(&str, &[String]) -> ProcessOutput + Send + Sync>);

    #[async_trait]
    impl ProcessRunner for MockRunner {
        async fn run(
            &self,
            executable: &str,
            args: &[String],
            _timeout: Duration,
            _max_bytes: usize,
        ) -> Result<ProcessOutput, ProviderError> {
            Ok((self.0)(executable, args))
        }
    }

    #[tokio::test]
    async fn command_provider_parses_stdout_and_blocks_in_sandbox() {
        let runner = Arc::new(MockRunner(Box::new(|exe, args| {
            assert_eq!(exe, "/usr/local/bin/my-quota");
            assert_eq!(args, &["--json".to_string()]);
            ProcessOutput {
                exit_code: 0,
                stdout: br#"{"usedPercent": 28, "windowSeconds": 18000}"#.to_vec(),
                stderr: Vec::new(),
                timed_out: false,
            }
        })));

        let direct = CommandProvider {
            meter_id: MeterId::new("cli"),
            command: vec![
                "/usr/local/bin/my-quota".to_string(),
                "--json".to_string(),
            ],
            timeout: Duration::from_secs(20),
            source_label: "command".to_string(),
            runner: runner.clone(),
            base_dir: None,
            home: None,
            sandboxed: false,
        };
        let snap = direct.fetch(Utc::now()).await.unwrap();
        assert!((snap.used_percent - 28.0).abs() < 0.01);

        let sandboxed = CommandProvider {
            meter_id: MeterId::new("cli"),
            command: vec!["/usr/local/bin/my-quota".to_string()],
            timeout: Duration::from_secs(20),
            source_label: "command".to_string(),
            runner,
            base_dir: None,
            home: None,
            sandboxed: true,
        };
        let err = sandboxed.fetch(Utc::now()).await.unwrap_err();
        assert!(matches!(err, ProviderError::SandboxBlocked(_)));
    }
}
