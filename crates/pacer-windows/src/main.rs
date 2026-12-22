#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod flyout;
mod paths;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod tray;

use std::path::PathBuf;

use pacer_core::agent_prompt::TargetPlatform;
use pacer_core::cli::{run_cli, CliContext};
use pacer_ui::render_preview_pngs;

#[cfg(windows)]
fn attach_parent_console_if_needed() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console_if_needed() {}

fn parse_render_preview_dir(args: &[String]) -> Option<PathBuf> {
    let idx = args.iter().position(|a| a == "--render-preview")?;
    let dir = args.get(idx + 1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    Some(dir)
}

fn has_cli_action(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--help"
                | "-h"
                | "--version"
                | "--schema"
                | "--agent-prompt"
                | "--print-agent-prompt"
                | "--sample-config"
                | "--init-config"
                | "--create-sample-meter"
                | "--validate-config"
                | "--dump"
                | "--diagnose"
                | "--diagnose-json"
        )
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if let Some(out_dir) = parse_render_preview_dir(&args) {
        attach_parent_console_if_needed();
        if let Err(err) = render_preview_pngs(&out_dir) {
            eprintln!("render-preview failed: {err}");
            std::process::exit(1);
        }
        return;
    }

    let resolved = paths::resolve_paths(&args);
    let binary_path = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "SecretAgentPacer".to_string());

    if has_cli_action(&args) {
        attach_parent_console_if_needed();
        let ctx = CliContext {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            app_binary_path: binary_path,
            scripts_dir_path: Some(resolved.scripts_dir.to_string_lossy().to_string()),
            default_sandboxed: false,
            platform: TargetPlatform::current(),
        };
        let outcome = run_cli(&args, &ctx);
        if outcome.handled {
            if !outcome.stdout.is_empty() {
                print!("{}", outcome.stdout);
            }
            if !outcome.stderr.is_empty() {
                eprint!("{}", outcome.stderr);
            }
            std::process::exit(outcome.exit_code);
        }
    }

    #[cfg(windows)]
    {
        if let Err(err) = app::run_tray_app(resolved) {
            eprintln!("SecretAgentPacer error: {err}");
            std::process::exit(1);
        }
    }

    #[cfg(not(windows))]
    {
        let _ = resolved;
        println!(
            "SecretAgentPacer tray UI runs on Windows. Use --render-preview <dir> or --help on this host."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_render_preview_extracts_target_dir() {
        let args = vec![
            "SecretAgentPacer".to_string(),
            "--render-preview".to_string(),
            "/tmp/out".to_string(),
        ];
        assert_eq!(parse_render_preview_dir(&args), Some(PathBuf::from("/tmp/out")));
        assert!(!has_cli_action(&args));
    }

    #[test]
    fn cli_action_flags_are_detected() {
        assert!(has_cli_action(&[
            "SecretAgentPacer".to_string(),
            "--version".to_string()
        ]));
        assert!(has_cli_action(&[
            "SecretAgentPacer".to_string(),
            "--validate-config".to_string()
        ]));
        assert!(has_cli_action(&[
            "SecretAgentPacer".to_string(),
            "--diagnose".to_string()
        ]));
        assert!(has_cli_action(&[
            "SecretAgentPacer".to_string(),
            "--diagnose-json".to_string()
        ]));
        assert!(!has_cli_action(&["SecretAgentPacer".to_string()]));
    }
}
