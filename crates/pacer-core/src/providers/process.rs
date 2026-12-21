use async_trait::async_trait;
#[cfg(unix)]
use std::path::{Path, PathBuf};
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

#[cfg(unix)]
fn normalize_path_entry(entry: &str) -> &str {
    let trimmed = entry.trim_end_matches('/');
    if trimmed.is_empty() && !entry.is_empty() {
        "/"
    } else {
        trimmed
    }
}

#[cfg(unix)]
fn enriched_unix_path(
    existing_path: Option<&str>,
    executable: &str,
    home: Option<&Path>,
) -> String {
    const FALLBACK_SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
    let base = existing_path
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(FALLBACK_SYSTEM_PATH);

    let mut entries: Vec<String> = Vec::new();
    let mut push_unique = |candidate: &str| {
        if candidate.is_empty() {
            return;
        }
        let norm = normalize_path_entry(candidate);
        if !entries.iter().any(|e| normalize_path_entry(e) == norm) {
            entries.push(candidate.to_string());
        }
    };

    for segment in base.split(':') {
        push_unique(segment);
    }

    if let Some(parent) = Path::new(executable).parent() {
        let dir = parent.to_string_lossy();
        if !dir.is_empty() {
            push_unique(&dir);
        }
    }

    push_unique("/opt/homebrew/bin");
    push_unique("/usr/local/bin");
    if let Some(home_dir) = home {
        if !home_dir.as_os_str().is_empty() {
            let local_bin = home_dir.join(".local").join("bin");
            push_unique(&local_bin.to_string_lossy());
        }
    }

    entries.join(":")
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
            let existing_path = std::env::var("PATH").ok();
            let home_dir = std::env::var_os("HOME").map(PathBuf::from);
            let new_path = enriched_unix_path(
                existing_path.as_deref(),
                executable,
                home_dir.as_deref(),
            );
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

    #[cfg(unix)]
    #[test]
    fn enriched_unix_path_appends_missing_standard_dirs_to_minimal_path() {
        let path = enriched_unix_path(
            Some("/usr/bin:/bin:/usr/sbin:/sbin"),
            "python3",
            Some(Path::new("/Users/alice")),
        );
        assert_eq!(
            path,
            "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin:/Users/alice/.local/bin"
        );
    }

    #[cfg(unix)]
    #[test]
    fn enriched_unix_path_preserves_existing_order_without_duplicates() {
        let path = enriched_unix_path(
            Some("/custom/shims:/Users/alice/.local/bin:/usr/local/bin/:/usr/bin:/bin"),
            "python3",
            Some(Path::new("/Users/alice")),
        );
        assert_eq!(
            path,
            "/custom/shims:/Users/alice/.local/bin:/usr/local/bin/:/usr/bin:/bin:/opt/homebrew/bin"
        );
    }

    #[cfg(unix)]
    #[test]
    fn enriched_unix_path_falls_back_when_unset_and_appends_executable_parent() {
        let path = enriched_unix_path(None, "/custom/tools/collector", None);
        assert_eq!(
            path,
            "/usr/bin:/bin:/usr/sbin:/sbin:/custom/tools:/opt/homebrew/bin:/usr/local/bin"
        );
    }
}
