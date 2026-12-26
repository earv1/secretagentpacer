use chrono::Utc;
use std::fs;
use std::sync::Arc;

use crate::agent_prompt::{AgentPrompt, TargetPlatform};
use crate::config::PacerConfig;
use crate::diagnostics::{
    DiagnosticBundle, build_last_status_report, last_status_path, read_last_status,
    read_redacted_config, redact_text, render_troubleshooting_markdown,
};
use crate::dump_formatter::DumpFormatter;
use crate::history::UsageHistoryStore;
use crate::presenter::controller::PlatformKind;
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
              pacer --diagnose                       Print redacted troubleshooting report (Markdown)\n\
              pacer --diagnose-json                  Print redacted troubleshooting report (JSON)\n\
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

    if has_flag(args, "--diagnose") || has_flag(args, "--diagnose-json") {
        let now = Utc::now();
        let platform_kind = match ctx.platform {
            TargetPlatform::MacOS => {
                if sandboxed {
                    PlatformKind::MacOSSandboxed
                } else {
                    PlatformKind::MacOSDirect
                }
            }
            TargetPlatform::Windows => PlatformKind::Windows,
            TargetPlatform::Linux => PlatformKind::Linux,
        };

        let gui_last_status = read_last_status(&config_path);
        let redacted = read_redacted_config(&config_path);

        let (cfg, config_load_failed, config_error, validation_issues) =
            match PacerConfig::load(&config_path, sandboxed) {
                Ok(loaded) => {
                    let issues = loaded.validate(sandboxed);
                    let err = if issues.is_empty() {
                        None
                    } else {
                        Some(issues.join("; "))
                    };
                    (loaded, false, err, issues)
                }
                Err(e) => (
                    PacerConfig::default_config(sandboxed),
                    true,
                    Some(redact_text(&e.to_string())),
                    Vec::new(),
                ),
            };

        let thresholds = cfg.resolved_thresholds();
        let mut states = std::collections::HashMap::new();
        let mut samples = std::collections::HashMap::new();

        if !config_load_failed && !cfg.effective_meters().is_empty() {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                let base_dir = config_path.parent().map(|p| p.to_path_buf());
                let ctx_factory =
                    ProviderFactoryContext::new(base_dir, sandboxed, thresholds.clone());
                let history = Arc::new(UsageHistoryStore::new(None));
                let mut store = MeterStore::new(&cfg, history, ProviderFactory, &ctx_factory);
                rt.block_on(store.refresh_all(now, true));
                samples = store.all_samples();
                states = store.states;
            }
        }

        let status = build_last_status_report(
            &cfg,
            &config_path,
            config_load_failed,
            config_error.as_deref(),
            validation_issues,
            &states,
            &samples,
            platform_kind,
            &ctx.app_version,
            now,
            &thresholds,
        );

        let bundle = DiagnosticBundle {
            generated_at: now,
            source: "cli".to_string(),
            app_version: ctx.app_version.clone(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            platform: platform_kind,
            sandboxed,
            config_path: config_path.to_string_lossy().to_string(),
            last_status_path: last_status_path(&config_path)
                .to_string_lossy()
                .to_string(),
            scripts_dir: ctx.scripts_dir_path.clone(),
            status,
            gui_last_status,
            redacted_config: redacted.content,
            config_read_error: redacted.read_error,
        };

        if has_flag(args, "--diagnose-json") {
            let mut json = serde_json::to_string_pretty(&bundle)
                .unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}"));
            if !json.ends_with('\n') {
                json.push('\n');
            }
            return CliOutcome::ok(json);
        } else {
            let mut md = render_troubleshooting_markdown(&bundle);
            if !md.ends_with('\n') {
                md.push('\n');
            }
            return CliOutcome::ok(md);
        }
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
            app_version: "0.2.1".to_string(),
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
        assert_eq!(ver.stdout.trim(), "0.2.1");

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

    #[test]
    fn cli_diagnose_and_diagnose_json_handle_valid_missing_broken_and_secret_configs() {
        use crate::diagnostics::{
            DiagnosticBundle, LAST_STATUS_SCHEMA_VERSION, LastStatusReport, MeterDiagnosticEntry,
            write_last_status,
        };
        use crate::presenter::PlatformKind;

        let ctx = test_ctx();
        let dir = std::env::temp_dir().join(format!(
            "pacer-cli-diagnose-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. Missing config -> exits 0
        let missing_cfg = dir.join("missing/config.json");
        let missing_str = missing_cfg.to_string_lossy().to_string();
        let res_missing = run_cli(
            &[
                "pacer".into(),
                "--diagnose-json".into(),
                "--config".into(),
                missing_str.clone(),
            ],
            &ctx,
        );
        assert!(res_missing.handled);
        assert_eq!(res_missing.exit_code, 0);
        let bundle_missing: DiagnosticBundle =
            serde_json::from_str(&res_missing.stdout).expect("parse missing diagnose json");
        assert!(!bundle_missing.status.config_exists);

        let res_missing_md = run_cli(
            &[
                "pacer".into(),
                "--diagnose".into(),
                "--config".into(),
                missing_str,
            ],
            &ctx,
        );
        assert!(res_missing_md.handled);
        assert_eq!(res_missing_md.exit_code, 0);
        assert!(res_missing_md.stdout.contains("## Environment"));
        assert!(res_missing_md.stdout.contains("## Config Status"));

        // 2. Valid config with sample meter + last-status.json -> exits 0 & includes guiLastStatus
        let valid_dir = dir.join("valid");
        fs::create_dir_all(&valid_dir).unwrap();
        let valid_cfg = valid_dir.join("config.json");
        let valid_str = valid_cfg.to_string_lossy().to_string();
        let create = run_cli(
            &[
                "pacer".into(),
                "--create-sample-meter".into(),
                "--config".into(),
                valid_str.clone(),
            ],
            &ctx,
        );
        assert_eq!(create.exit_code, 0);

        let gui_status = LastStatusReport {
            schema_version: LAST_STATUS_SCHEMA_VERSION,
            updated_at: Utc::now(),
            app_version: "0.2.1".to_string(),
            platform: PlatformKind::Linux,
            sandboxed: false,
            config_path: valid_str.clone(),
            config_exists: true,
            config_load_failed: false,
            config_error: None,
            validation_issues: vec![],
            widget_enabled: true,
            demo_mode: false,
            configured_meter_count: 1,
            active_meter_count: 1,
            meters: vec![MeterDiagnosticEntry {
                id: "sample".to_string(),
                name: "Sample Meter".to_string(),
                source_type: "file".to_string(),
                enabled: true,
                status: "ok".to_string(),
                error: None,
                last_success_at: Some(Utc::now()),
                last_updated_at: Some(Utc::now()),
                remaining_percent: Some(58.0),
                window_label: Some("7d".to_string()),
                resets_at: None,
                pace_level: None,
                sample_count: 1,
            }],
        };
        write_last_status(&valid_cfg, &gui_status);

        let res_valid_json = run_cli(
            &[
                "pacer".into(),
                "--diagnose-json".into(),
                "--config".into(),
                valid_str.clone(),
            ],
            &ctx,
        );
        assert!(res_valid_json.handled);
        assert_eq!(res_valid_json.exit_code, 0);
        let bundle_valid: DiagnosticBundle =
            serde_json::from_str(&res_valid_json.stdout).expect("parse valid diagnose json");
        assert!(bundle_valid.status.config_exists);
        assert!(bundle_valid.status.config_error.is_none());
        assert!(bundle_valid.gui_last_status.is_some());
        assert!(
            bundle_valid
                .status
                .meters
                .iter()
                .any(|m| m.id == "sample" && m.status == "ok")
        );

        let res_valid_md = run_cli(
            &[
                "pacer".into(),
                "--diagnose".into(),
                "--config".into(),
                valid_str,
            ],
            &ctx,
        );
        assert_eq!(res_valid_md.exit_code, 0);
        assert!(res_valid_md.stdout.contains("Sample Meter"));
        assert!(res_valid_md.stdout.contains("## Running App Last Status"));

        // 3. Broken JSON config containing a raw secret -> exits 0, secret redacted
        let broken_cfg = dir.join("broken.json");
        let raw_broken_secret = "ghp_1234567890abcdefghijklmnopqrstuvwx";
        fs::write(
            &broken_cfg,
            format!(r#"{{ "version": 1, "apiKey": "{raw_broken_secret}", BROKEN"#),
        )
        .unwrap();
        let broken_str = broken_cfg.to_string_lossy().to_string();
        let res_broken = run_cli(
            &[
                "pacer".into(),
                "--diagnose-json".into(),
                "--config".into(),
                broken_str.clone(),
            ],
            &ctx,
        );
        assert_eq!(res_broken.exit_code, 0);
        assert!(!res_broken.stdout.contains(raw_broken_secret));
        let bundle_broken: DiagnosticBundle =
            serde_json::from_str(&res_broken.stdout).expect("parse broken diagnose json");
        assert!(bundle_broken.status.config_load_failed);
        assert!(bundle_broken.status.config_error.is_some());

        let res_broken_md = run_cli(
            &[
                "pacer".into(),
                "--diagnose".into(),
                "--config".into(),
                broken_str,
            ],
            &ctx,
        );
        assert_eq!(res_broken_md.exit_code, 0);
        assert!(!res_broken_md.stdout.contains(raw_broken_secret));
        assert!(res_broken_md.stdout.contains("[REDACTED]"));

        // 4. Secret-rejected valid JSON config -> exits 0, secret redacted
        let secret_cfg = dir.join("secret.json");
        let raw_api_secret = "sk-ant-api03-supersecret9876543210";
        fs::write(
            &secret_cfg,
            format!(
                r#"{{
  "version": 1,
  "meters": [{{
    "id": "m1",
    "name": "API",
    "source": {{
      "type": "http",
      "url": "https://api.example.com/usage?api_key={raw_api_secret}",
      "headers": {{ "Authorization": "Bearer {raw_api_secret}" }}
    }}
  }}]
}}"#
            ),
        )
        .unwrap();
        let secret_str = secret_cfg.to_string_lossy().to_string();
        let res_secret_md = run_cli(
            &[
                "pacer".into(),
                "--diagnose".into(),
                "--config".into(),
                secret_str.clone(),
            ],
            &ctx,
        );
        assert_eq!(res_secret_md.exit_code, 0);
        assert!(!res_secret_md.stdout.contains(raw_api_secret));
        assert!(res_secret_md.stdout.contains("[REDACTED]"));

        let res_secret_json = run_cli(
            &[
                "pacer".into(),
                "--diagnose-json".into(),
                "--config".into(),
                secret_str,
            ],
            &ctx,
        );
        assert_eq!(res_secret_json.exit_code, 0);
        assert!(!res_secret_json.stdout.contains(raw_api_secret));
        let bundle_secret: DiagnosticBundle =
            serde_json::from_str(&res_secret_json.stdout).expect("parse secret diagnose json");
        assert!(bundle_secret.status.config_load_failed);
        assert!(bundle_secret.status.config_error.is_some());

        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn cli_diagnose_handles_multibyte_utf8_in_config_and_last_status() {
        let dir = std::env::temp_dir().join(format!(
            "pacer-cli-diagnose-utf8-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let cfg_path = dir.join("config.json");
        let cfg_str = cfg_path.to_string_lossy().to_string();
        fs::write(
            &cfg_path,
            r#"{
  "version": 1,
  "meters": [
    {
      "id": "codex-utf8",
      "name": "Codex — 日本語 … 🔑",
      "source": {
        "type": "demo",
        "percent": 42,
        "label": "Codex login expired 127d 4h ago — run `codex` once to refresh it."
      }
    }
  ]
}"#,
        )
        .unwrap();

        let ctx = CliContext::default();
        let res_md = run_cli(
            &[
                "pacer".into(),
                "--diagnose".into(),
                "--config".into(),
                cfg_str.clone(),
            ],
            &ctx,
        );
        assert_eq!(res_md.exit_code, 0);
        assert!(res_md.stdout.contains("Codex — 日本語 … 🔑"));

        let res_json = run_cli(
            &[
                "pacer".into(),
                "--diagnose-json".into(),
                "--config".into(),
                cfg_str,
            ],
            &ctx,
        );
        assert_eq!(res_json.exit_code, 0);
        let bundle: DiagnosticBundle =
            serde_json::from_str(&res_json.stdout).expect("parse utf8 diagnose json");
        assert_eq!(bundle.status.meters.len(), 1);
        assert_eq!(bundle.status.meters[0].name, "Codex — 日本語 … 🔑");

        let _ = fs::remove_dir_all(&dir);
    }
}
