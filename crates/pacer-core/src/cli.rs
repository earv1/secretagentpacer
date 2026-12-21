use chrono::Utc;
use std::fs;
use std::sync::Arc;

use crate::agent_prompt::{AgentPrompt, TargetPlatform};
use crate::config::PacerConfig;
use crate::dump_formatter::DumpFormatter;
use crate::history::UsageHistoryStore;
use crate::providers::factory::{ProviderFactory, ProviderFactoryContext, default_scripts_dir};
use crate::providers::store::MeterStore;
use crate::sample_meter::SampleMeterTemplate;

#[derive(Debug, Clone)]
pub struct CliContext {
    pub app_version: String,
    pub app_binary_path: String,
    pub scripts_dir_path: Option<String>,
    pub default_sandboxed: bool,
    pub platform: TargetPlatform,
}

impl Default for CliContext {
    fn default() -> Self {
        Self {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            app_binary_path: "pacer".to_string(),
            scripts_dir_path: Some(default_scripts_dir().to_string_lossy().to_string()),
            default_sandboxed: false,
            platform: TargetPlatform::current(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutcome {
    pub handled: bool,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CliOutcome {
    fn ok(stdout: impl Into<String>) -> Self {
        Self {
            handled: true,
            exit_code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn err(stderr: impl Into<String>) -> Self {
        Self {
            handled: true,
            exit_code: 1,
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }

    fn unhandled() -> Self {
        Self {
            handled: false,
            exit_code: 0,
            stdout: String::new(),
            stderr: String::new(),
        }
    }
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

pub fn run_cli(args: &[String], ctx: &CliContext) -> CliOutcome {
    let sandboxed = ctx.default_sandboxed || has_flag(args, "--sandbox-sim");
    let env_fn = |k: &str| std::env::var(k).ok();
    let home = crate::providers::credentials::default_home_dir();
    let config_path = PacerConfig::cli_config_path(args, sandboxed, env_fn, Some(&home));

    if has_flag(args, "--help") || has_flag(args, "-h") {
        return CliOutcome::ok(format!(
            "SecretAgentPacer {} — burn-down pace tracker for AI quotas and resetting limits\n\n\
            Usage:\n\
              pacer                                  Launch desktop/app or show help\n\
              pacer --config <path>                  Use a custom config.json path\n\
              pacer --init-config [--force]          Write starter config.json\n\
              pacer --sample-config                  Print a starter config.json to stdout\n\
              pacer --create-sample-meter            Add/update a sample file meter and feed JSON\n\
              pacer --validate-config                Validate config.json & zero-secrets policy\n\
              pacer --dump                           Fetch all enabled meters once and print results\n\
              pacer --schema                         Print JSON Schema for config.json & PacerPayload\n\
              pacer --agent-prompt                   Print the Agent Setup Prompt to stdout\n\
              pacer --print-agent-prompt             Alias for --agent-prompt\n\
              pacer --sandbox-sim                    Simulate Mac App Store sandboxed validation\n\
              pacer --version                        Print version\n",
            ctx.app_version
        ));
    }

    if has_flag(args, "--version") {
        return CliOutcome::ok(format!("{}\n", ctx.app_version));
    }

    if has_flag(args, "--schema") {
        return CliOutcome::ok(format!("{}\n", PacerConfig::json_schema()));
    }

    if has_flag(args, "--agent-prompt") || has_flag(args, "--print-agent-prompt") {
        let prompt = AgentPrompt::render(
            sandboxed,
            &config_path.to_string_lossy(),
            ctx.scripts_dir_path.as_deref(),
            &ctx.app_binary_path,
            ctx.platform,
        );
        return CliOutcome::ok(format!("{prompt}\n"));
    }

    if has_flag(args, "--sample-config") {
        let cfg = PacerConfig::default_config(sandboxed);
        return match cfg.encode_pretty() {
            Ok(json) => CliOutcome::ok(json),
            Err(e) => CliOutcome::err(format!("config error: {e}\n")),
        };
    }

    if has_flag(args, "--init-config") {
        let force = has_flag(args, "--force");
        if !force && config_path.exists() {
            return CliOutcome::err(format!(
                "config error: file already exists at {} (pass --force to overwrite)\n",
                config_path.display()
            ));
        }
        let cfg = PacerConfig::default_config(sandboxed);
        return match cfg.save(&config_path) {
            Ok(()) => CliOutcome::ok(format!("{}\n", config_path.display())),
            Err(e) => CliOutcome::err(format!("config error: {e}\n")),
        };
    }

    if has_flag(args, "--create-sample-meter") {
        let base_cfg = match PacerConfig::load(&config_path, sandboxed) {
            Ok(c) => c,
            Err(e) => return CliOutcome::err(format!("config error: {e}\n")),
        };
        let next_cfg = SampleMeterTemplate::upserting_sample_meter(&base_cfg);
        let Some(base_dir) = config_path.parent() else {
            return CliOutcome::err("config error: invalid config path\n");
        };
        let feed_path = base_dir.join(SampleMeterTemplate::RELATIVE_FEED_PATH);
        if let Some(parent) = feed_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                return CliOutcome::err(format!("config error: {e}\n"));
            }
        }
        if !feed_path.exists() {
            let payload = match SampleMeterTemplate::payload_json(Utc::now()) {
                Ok(p) => p,
                Err(e) => return CliOutcome::err(format!("config error: {e}\n")),
            };
            if let Err(e) = fs::write(&feed_path, payload) {
                return CliOutcome::err(format!("config error: {e}\n"));
            }
        }
        return match next_cfg.save(&config_path) {
            Ok(()) => CliOutcome::ok(format!(
                "{}\n{}\n",
                config_path.display(),
                feed_path.display()
            )),
            Err(e) => CliOutcome::err(format!("config error: {e}\n")),
        };
    }

    if has_flag(args, "--validate-config") {
        let cfg = match PacerConfig::load(&config_path, sandboxed) {
            Ok(c) => c,
            Err(e) => return CliOutcome::err(format!("config error: {e}\n")),
        };
        let issues = cfg.validate(sandboxed);
        if !issues.is_empty() {
            let mut stderr = String::new();
            for issue in issues {
                stderr.push_str(&format!("validation error: {issue}\n"));
            }
            return CliOutcome {
                handled: true,
                exit_code: 1,
                stdout: String::new(),
                stderr,
            };
        }
        return CliOutcome::ok(format!(
            "OK ({}): {} meter(s), {} active\n",
            config_path.display(),
            cfg.meters.len(),
            cfg.effective_meters().len()
        ));
    }

    if has_flag(args, "--dump") {
        let cfg = match PacerConfig::load(&config_path, sandboxed) {
            Ok(c) => c,
            Err(e) => return CliOutcome::err(format!("config error: {e}\n")),
        };
        let issues = cfg.validate(sandboxed);
        if !issues.is_empty() {
            return CliOutcome::err(format!("config error: {}\n", issues.join("; ")));
        }

        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => return CliOutcome::err(format!("runtime error: {e}\n")),
        };

        let now = Utc::now();
        let thresholds = cfg.resolved_thresholds();
        let base_dir = config_path.parent().map(|p| p.to_path_buf());
        let ctx_factory = ProviderFactoryContext::new(base_dir, sandboxed, thresholds.clone());
        let history = Arc::new(UsageHistoryStore::new(None));
        let mut store = MeterStore::new(&cfg, history, ProviderFactory, &ctx_factory);
        rt.block_on(store.refresh_all(now, true));

        let mut out = String::new();
        for meter in cfg.displayed_all_meters() {
            if !cfg.is_enabled() || (!cfg.is_demo_mode() && !meter.is_enabled()) {
                out.push_str(&DumpFormatter::disabled_line(&meter));
                out.push('\n');
                continue;
            }
            let line = match store.states.get(&meter.id) {
                Some(st) => {
                    if let Some(err) = &st.error {
                        DumpFormatter::line(&meter, Err(err.as_str()), now, &thresholds)
                    } else if let Some(snap) = &st.snapshot {
                        DumpFormatter::line(&meter, Ok(snap), now, &thresholds)
                    } else {
                        DumpFormatter::line(&meter, Err("no data"), now, &thresholds)
                    }
                }
                None => DumpFormatter::line(&meter, Err("no data"), now, &thresholds),
            };
            out.push_str(&line);
            out.push('\n');
        }
        return CliOutcome::ok(out);
    }

    CliOutcome::unhandled()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx() -> CliContext {
        CliContext {
            app_version: "0.1.3".to_string(),
            app_binary_path: "pacer".to_string(),
            scripts_dir_path: None,
            default_sandboxed: false,
            platform: TargetPlatform::Linux,
        }
    }

    #[test]
    fn cli_version_schema_and_sample_config() {
        let ctx = test_ctx();

        let ver = run_cli(&["pacer".into(), "--version".into()], &ctx);
        assert!(ver.handled);
        assert_eq!(ver.exit_code, 0);
        assert_eq!(ver.stdout.trim(), "0.1.3");

        let schema = run_cli(&["pacer".into(), "--schema".into()], &ctx);
        assert!(schema.handled);
        assert_eq!(schema.exit_code, 0);
        let parsed: serde_json::Value = serde_json::from_str(&schema.stdout).unwrap();
        assert!(parsed.is_object());

        let sample = run_cli(&["pacer".into(), "--sample-config".into()], &ctx);
        assert!(sample.handled);
        assert_eq!(sample.exit_code, 0);
        let parsed_cfg = PacerConfig::parse(sample.stdout.as_bytes()).unwrap();
        assert!(parsed_cfg.validate(false).is_empty());
    }

    #[test]
    fn cli_init_create_sample_validate_and_dump() {
        let ctx = test_ctx();
        let dir = std::env::temp_dir().join(format!("pacer-cli-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        let cfg_str = cfg_path.to_string_lossy().to_string();

        let init = run_cli(
            &["pacer".into(), "--init-config".into(), "--config".into(), cfg_str.clone()],
            &ctx,
        );
        assert_eq!(init.exit_code, 0);
        assert!(cfg_path.exists());

        // Second init without --force fails
        let init_dup = run_cli(
            &["pacer".into(), "--init-config".into(), "--config".into(), cfg_str.clone()],
            &ctx,
        );
        assert_eq!(init_dup.exit_code, 1);

        // Create sample meter
        let create = run_cli(
            &[
                "pacer".into(),
                "--create-sample-meter".into(),
                "--config".into(),
                cfg_str.clone(),
            ],
            &ctx,
        );
        assert_eq!(create.exit_code, 0);
        assert!(dir.join(SampleMeterTemplate::RELATIVE_FEED_PATH).exists());

        // Validate config
        let val = run_cli(
            &[
                "pacer".into(),
                "--validate-config".into(),
                "--config".into(),
                cfg_str.clone(),
            ],
            &ctx,
        );
        assert_eq!(val.exit_code, 0);
        assert!(val.stdout.contains("OK ("));

        // Dump
        let dump = run_cli(
            &["pacer".into(), "--dump".into(), "--config".into(), cfg_str],
            &ctx,
        );
        assert_eq!(dump.exit_code, 0);
        assert!(dump.stdout.contains("sample  used=42.0%"));
    }
}
