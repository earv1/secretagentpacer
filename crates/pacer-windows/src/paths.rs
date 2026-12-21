use std::path::{Path, PathBuf};

use pacer_core::config::PacerConfig;
use pacer_core::providers::credentials::default_home_dir;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsPaths {
    pub config_path: PathBuf,
    pub history_path: PathBuf,
    pub scripts_dir: PathBuf,
}

pub fn resolve_paths(args: &[String]) -> WindowsPaths {
    let home = default_home_dir();
    resolve_paths_with(
        args,
        |key| std::env::var(key).ok(),
        Some(&home),
        |p| p.exists(),
    )
}

pub fn resolve_paths_with(
    args: &[String],
    env_lookup: impl Fn(&str) -> Option<String>,
    home_dir: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> WindowsPaths {
    let appdata_dir = env_lookup("APPDATA")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| PathBuf::from(s).join("SecretAgentPacer"));

    let home = home_dir
        .map(Path::to_path_buf)
        .or_else(|| env_lookup("USERPROFILE").map(PathBuf::from))
        .or_else(|| env_lookup("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));

    let dotfiles_config = home
        .join(".config")
        .join("secretagentpacer")
        .join("config.json");

    let config_path = if let Some(idx) = args.iter().position(|a| a == "--config") {
        if let Some(raw) = args.get(idx + 1) {
            PacerConfig::expand_path(raw, None, Some(&home), &env_lookup)
        } else {
            default_config_path(&appdata_dir, &dotfiles_config, &env_lookup, &home, &exists)
        }
    } else if let Some(override_path) = env_lookup(PacerConfig::CONFIG_ENV_VAR)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        PacerConfig::expand_path(&override_path, None, Some(&home), &env_lookup)
    } else {
        default_config_path(&appdata_dir, &dotfiles_config, &env_lookup, &home, &exists)
    };

    let base_data_dir = appdata_dir.unwrap_or_else(|| {
        config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| home.join(".config").join("secretagentpacer"))
    });

    WindowsPaths {
        config_path,
        history_path: base_data_dir.join("history.json"),
        scripts_dir: base_data_dir.join("scripts"),
    }
}

fn default_config_path(
    appdata_dir: &Option<PathBuf>,
    dotfiles_config: &Path,
    _env_lookup: &impl Fn(&str) -> Option<String>,
    _home: &Path,
    exists: &impl Fn(&Path) -> bool,
) -> PathBuf {
    if let Some(dir) = appdata_dir {
        let appdata_config = dir.join("config.json");
        if !exists(&appdata_config) && exists(dotfiles_config) {
            return dotfiles_config.to_path_buf();
        }
        return appdata_config;
    }
    dotfiles_config.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_config_flag_wins_over_env_and_appdata() {
        let args = vec![
            "SecretAgentPacer.exe".to_string(),
            "--config".to_string(),
            "C:\\custom\\cfg.json".to_string(),
        ];
        let paths = resolve_paths_with(
            &args,
            |k| match k {
                "SECRETAGENTPACER_CONFIG" => Some("C:\\env\\cfg.json".to_string()),
                "APPDATA" => Some("C:\\Users\\earv1\\AppData\\Roaming".to_string()),
                _ => None,
            },
            Some(Path::new("C:\\Users\\earv1")),
            |_| true,
        );
        assert_eq!(paths.config_path, PathBuf::from("C:\\custom\\cfg.json"));
        assert_eq!(
            paths.history_path,
            PathBuf::from("C:\\Users\\earv1\\AppData\\Roaming")
                .join("SecretAgentPacer")
                .join("history.json")
        );
        assert_eq!(
            paths.scripts_dir,
            PathBuf::from("C:\\Users\\earv1\\AppData\\Roaming")
                .join("SecretAgentPacer")
                .join("scripts")
        );
    }

    #[test]
    fn env_var_wins_over_appdata() {
        let args = vec!["SecretAgentPacer.exe".to_string()];
        let paths = resolve_paths_with(
            &args,
            |k| match k {
                "SECRETAGENTPACER_CONFIG" => Some("~/my-pacer.json".to_string()),
                "APPDATA" => Some("C:\\Users\\earv1\\AppData\\Roaming".to_string()),
                _ => None,
            },
            Some(Path::new("/home/earv1")),
            |_| false,
        );
        assert_eq!(
            paths.config_path,
            PathBuf::from("/home/earv1/my-pacer.json")
        );
    }

    #[test]
    fn falls_back_to_dotfiles_when_appdata_config_absent_and_dotfiles_present() {
        let args = vec!["SecretAgentPacer.exe".to_string()];
        let home = PathBuf::from("/users/earv1");
        let dotfiles = home.join(".config").join("secretagentpacer").join("config.json");
        let paths = resolve_paths_with(
            &args,
            |k| match k {
                "APPDATA" => Some("/users/earv1/AppData/Roaming".to_string()),
                _ => None,
            },
            Some(&home),
            |p| p == dotfiles,
        );
        assert_eq!(paths.config_path, dotfiles);
    }

    #[test]
    fn prefers_appdata_when_both_or_neither_exist() {
        let args = vec!["SecretAgentPacer.exe".to_string()];
        let home = PathBuf::from("/users/earv1");
        let paths = resolve_paths_with(
            &args,
            |k| match k {
                "APPDATA" => Some("/users/earv1/AppData/Roaming".to_string()),
                _ => None,
            },
            Some(&home),
            |_| false,
        );
        assert_eq!(
            paths.config_path,
            PathBuf::from("/users/earv1/AppData/Roaming")
                .join("SecretAgentPacer")
                .join("config.json")
        );
    }
}
