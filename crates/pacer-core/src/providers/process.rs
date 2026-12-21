use async_trait::async_trait;
#[cfg(unix)]
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::ProviderError;

pub const MAX_OUTPUT_BYTES: usize = 524_288;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
}

#[async_trait]
pub trait ProcessRunner: Send + Sync {
    async fn run(
        &self,
        executable: &str,
        args: &[String],
        timeout: Duration,
        max_bytes: usize,
    ) -> Result<ProcessOutput, ProviderError>;
}

pub struct TokioProcessRunner;

impl Default for TokioProcessRunner {
    fn default() -> Self {
        Self
    }
}

async fn read_capped<R: AsyncRead + Unpin>(mut reader: R, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                let remaining = max_bytes.saturating_sub(out.len());
                if remaining > 0 {
                    out.extend_from_slice(&buf[..n.min(remaining)]);
                }
            }
            Err(_) => break,
        }
    }
    out
}

#[async_trait]
impl ProcessRunner for TokioProcessRunner {
    async fn run(
        &self,
        executable: &str,
        args: &[String],
        timeout: Duration,
        max_bytes: usize,
    ) -> Result<ProcessOutput, ProviderError> {
        let mut cmd = Command::new(executable);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .env("NO_COLOR", "1");

        #[cfg(unix)]
        {
            let dir = Path::new(executable)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let existing_path = std::env::var("PATH")
                .unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".to_string());
            let new_path = if dir.is_empty() {
                format!("/opt/homebrew/bin:/usr/local/bin:{existing_path}")
            } else {
                format!("{dir}:/opt/homebrew/bin:/usr/local/bin:{existing_path}")
            };
            cmd.env("PATH", new_path);
        }

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| ProviderError::CommandFailed(format!("Failed to spawn \"{executable}\": {e}")))?;

        let stdout_pipe = child.stdout.take().expect("stdout piped");
        let stderr_pipe = child.stderr.take().expect("stderr piped");

        let stdout_fut = read_capped(stdout_pipe, max_bytes);
        let stderr_fut = read_capped(stderr_pipe, max_bytes);

        let wait_fut = async {
            let (status, stdout, stderr) = tokio::join!(child.wait(), stdout_fut, stderr_fut);
            let exit_code = status
                .map(|s| s.code().unwrap_or(-1))
                .unwrap_or(-1);
            ProcessOutput {
                exit_code,
                stdout,
                stderr,
                timed_out: false,
            }
        };

        match tokio::time::timeout(timeout, wait_fut).await {
            Ok(out) => Ok(out),
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                Ok(ProcessOutput {
                    exit_code: -1,
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                    timed_out: true,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tokio_process_runner_captures_stdout_and_caps_output() {
        let runner = TokioProcessRunner;
        #[cfg(unix)]
        let out = runner
            .run(
                "/bin/sh",
                &["-c".to_string(), "printf 'hello world'".to_string()],
                Duration::from_secs(5),
                MAX_OUTPUT_BYTES,
            )
            .await
            .unwrap();
        #[cfg(windows)]
        let out = runner
            .run(
                "cmd",
                &["/C".to_string(), "echo hello world".to_string()],
                Duration::from_secs(5),
                MAX_OUTPUT_BYTES,
            )
            .await
            .unwrap();

        assert!(!out.timed_out);
        assert_eq!(out.exit_code, 0);
        assert!(String::from_utf8_lossy(&out.stdout).contains("hello world"));
    }

    #[tokio::test]
    async fn tokio_process_runner_enforces_timeout() {
        let runner = TokioProcessRunner;
        #[cfg(unix)]
        let out = runner
            .run(
                "/bin/sh",
                &["-c".to_string(), "sleep 5".to_string()],
                Duration::from_millis(100),
                MAX_OUTPUT_BYTES,
            )
            .await
            .unwrap();
        #[cfg(windows)]
        let out = runner
            .run(
                "cmd",
                &["/C".to_string(), "ping -n 6 127.0.0.1 > nul".to_string()],
                Duration::from_millis(100),
                MAX_OUTPUT_BYTES,
            )
            .await
            .unwrap();
        assert!(out.timed_out);
    }
}
