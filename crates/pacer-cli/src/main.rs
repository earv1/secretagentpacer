use pacer_core::agent_prompt::TargetPlatform;
use pacer_core::cli::{CliContext, run_cli};
use pacer_core::providers::factory::default_scripts_dir;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let binary_path = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "pacer".to_string());

    let ctx = CliContext {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        app_binary_path: binary_path,
        scripts_dir_path: Some(default_scripts_dir().to_string_lossy().to_string()),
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

    // No CLI action flag passed: print help and exit 0.
    let help = run_cli(&["pacer".to_string(), "--help".to_string()], &ctx);
    print!("{}", help.stdout);
}
