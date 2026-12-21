use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::path::{Path, PathBuf};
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

fn resolve_executable(
    raw_exe: &str,
    base_dir: Option<&Path>,
    home: &Path,
    env_fn: &impl Fn(&str) -> Option<String>,
) -> String {
    if raw_exe.contains('/') || raw_exe.contains('\\') || raw_exe.starts_with('~') {
        return PacerConfig::expand_path(raw_exe, base_dir, Some(home), env_fn)
            .to_string_lossy()
            .into_owned();
    }

    if let Some(base) = base_dir {
        let candidate = base.join(raw_exe);
        if candidate.is_file() {
            return candidate.to_string_lossy().into_owned();
        }
    }

    raw_exe.to_string()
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
        let exe = resolve_executable(raw_exe, self.base_dir.as_deref(), &home_buf, &env_fn);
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

    fn ok_payload_runner(expected_exe: String) -> Arc<MockRunner> {
        Arc::new(MockRunner(Box::new(move |exe, _args| {
            assert_eq!(exe, expected_exe);
            ProcessOutput {
                exit_code: 0,
                stdout: br#"{"usedPercent": 42, "windowSeconds": 18000}"#.to_vec(),
                stderr: Vec::new(),
                timed_out: false,
            }
        })))
    }

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pacer-cmd-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn command_provider_preserves_bare_executable_for_path_lookup() {
        let base = unique_temp_dir("bare-path");
        for bare in ["python3", "powershell"] {
            let provider = CommandProvider {
                meter_id: MeterId::new("cli"),
                command: vec![bare.to_string(), "script.py".to_string()],
                timeout: Duration::from_secs(10),
                source_label: "command".to_string(),
                runner: ok_payload_runner(bare.to_string()),
                base_dir: Some(base.clone()),
                home: None,
                sandboxed: false,
            };
            let snap = provider.fetch(Utc::now()).await.unwrap();
            assert!((snap.used_percent - 42.0).abs() < 0.01);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn command_provider_resolves_bare_file_in_base_dir_but_not_directory() {
        let base = unique_temp_dir("bare-file-vs-dir");
        let local_file = base.join("collector");
        std::fs::write(&local_file, "#!/bin/sh\n").unwrap();
        std::fs::create_dir_all(base.join("python3")).unwrap();

        let file_provider = CommandProvider {
            meter_id: MeterId::new("cli"),
            command: vec!["collector".to_string()],
            timeout: Duration::from_secs(10),
            source_label: "command".to_string(),
            runner: ok_payload_runner(local_file.to_string_lossy().into_owned()),
            base_dir: Some(base.clone()),
            home: None,
            sandboxed: false,
        };
        file_provider.fetch(Utc::now()).await.unwrap();

        let dir_provider = CommandProvider {
            meter_id: MeterId::new("cli"),
            command: vec!["python3".to_string()],
            timeout: Duration::from_secs(10),
            source_label: "command".to_string(),
            runner: ok_payload_runner("python3".to_string()),
            base_dir: Some(base.clone()),
            home: None,
            sandboxed: false,
        };
        dir_provider.fetch(Utc::now()).await.unwrap();

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn command_provider_expands_relative_paths_with_separator_against_base_dir() {
        let base = unique_temp_dir("relative-sep");
        for rel in ["./collector.sh", "scripts/collector.sh"] {
            let expected = base.join(rel).to_string_lossy().into_owned();
            let provider = CommandProvider {
                meter_id: MeterId::new("cli"),
                command: vec![rel.to_string()],
                timeout: Duration::from_secs(10),
                source_label: "command".to_string(),
                runner: ok_payload_runner(expected),
                base_dir: Some(base.clone()),
                home: None,
                sandboxed: false,
            };
            provider.fetch(Utc::now()).await.unwrap();
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn command_provider_expands_tilde_paths_against_home() {
        let home = PathBuf::from("/tmp/pacer-fake-home");
        let expected = home.join("bin/collector.sh").to_string_lossy().into_owned();
        let provider = CommandProvider {
            meter_id: MeterId::new("cli"),
            command: vec!["~/bin/collector.sh".to_string()],
            timeout: Duration::from_secs(10),
            source_label: "command".to_string(),
            runner: ok_payload_runner(expected),
            base_dir: Some(PathBuf::from("/tmp/pacer-config-dir")),
            home: Some(home),
            sandboxed: false,
        };
        provider.fetch(Utc::now()).await.unwrap();
    }
}
