use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::ProviderError;
use super::process::{MAX_OUTPUT_BYTES, ProcessRunner};

#[async_trait]
pub trait ScriptRunner: Send + Sync {
    async fn run_script(
        &self,
        script_name: &str,
        args: &[String],
        timeout: Duration,
    ) -> Result<Vec<u8>, ProviderError>;
}

pub fn validate_script_name(script_name: &str) -> Result<(), ProviderError> {
    if script_name.is_empty()
        || script_name.contains('/')
        || script_name.contains('\\')
        || script_name.contains("..")
        || script_name.contains('\0')
    {
        return Err(ProviderError::ScriptFailed(format!(
            "Invalid script filename \"{script_name}\""
        )));
    }
    Ok(())
}

pub struct DirectScriptRunner {
    scripts_dir: PathBuf,
    process_runner: Arc<dyn ProcessRunner>,
    max_bytes: usize,
}

impl DirectScriptRunner {
    pub fn new(scripts_dir: PathBuf, process_runner: Arc<dyn ProcessRunner>) -> Self {
        Self {
            scripts_dir,
            process_runner,
            max_bytes: MAX_OUTPUT_BYTES,
        }
    }
}

#[async_trait]
impl ScriptRunner for DirectScriptRunner {
    async fn run_script(
        &self,
        script_name: &str,
        args: &[String],
        timeout: Duration,
    ) -> Result<Vec<u8>, ProviderError> {
        validate_script_name(script_name)?;
        let script_path = self.scripts_dir.join(script_name);
        if !script_path.exists() {
            return Err(ProviderError::ScriptFailed(format!(
                "Script \"{script_name}\" not found in {}",
                self.scripts_dir.display()
            )));
        }
        let exe = script_path.to_string_lossy().into_owned();
        let res = self
            .process_runner
            .run(&exe, args, timeout, self.max_bytes)
            .await?;
        if res.timed_out {
            return Err(ProviderError::Timeout(format!(
                "Script \"{script_name}\" timed out after {}s",
                timeout.as_secs()
            )));
        }
        if res.exit_code != 0 {
            let err_text = String::from_utf8_lossy(&res.stderr).trim().to_string();
            let suffix = if err_text.is_empty() {
                format!("exit {}", res.exit_code)
            } else {
                err_text.chars().take(160).collect()
            };
            return Err(ProviderError::ScriptFailed(format!(
                "Script \"{script_name}\" failed: {suffix}"
            )));
        }
        Ok(res.stdout)
    }
}

pub type ScriptCallback =
    Arc<dyn Fn(&str, &[String], Duration) -> Result<Vec<u8>, ProviderError> + Send + Sync>;

pub struct CallbackScriptRunner {
    callback: ScriptCallback,
}

impl CallbackScriptRunner {
    pub fn new(callback: ScriptCallback) -> Self {
        Self { callback }
    }
}

#[async_trait]
impl ScriptRunner for CallbackScriptRunner {
    async fn run_script(
        &self,
        script_name: &str,
        args: &[String],
        timeout: Duration,
    ) -> Result<Vec<u8>, ProviderError> {
        validate_script_name(script_name)?;
        let cb = Arc::clone(&self.callback);
        let name = script_name.to_string();
        let args = args.to_vec();
        tokio::task::spawn_blocking(move || cb(&name, &args, timeout))
            .await
            .map_err(|e| ProviderError::ScriptFailed(format!("Script task panicked: {e}")))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::process::TokioProcessRunner;

    #[test]
    fn validate_script_name_rejects_traversal() {
        assert!(validate_script_name("").is_err());
        assert!(validate_script_name("../evil.sh").is_err());
        assert!(validate_script_name("sub/script.sh").is_err());
        assert!(validate_script_name("sub\\script.sh").is_err());
        assert!(validate_script_name("..").is_err());
        assert!(validate_script_name("ok-script.sh").is_ok());
    }

    #[tokio::test]
    async fn direct_script_runner_rejects_traversal_and_missing() {
        let runner = DirectScriptRunner::new(
            std::env::temp_dir(),
            Arc::new(TokioProcessRunner),
        );
        let err = runner
            .run_script("../bad.sh", &[], Duration::from_secs(1))
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::ScriptFailed(_)));
    }
}
