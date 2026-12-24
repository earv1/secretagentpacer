use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::config::PacerConfig;
use crate::models::{MeterId, UsageSample, UsageSnapshot, WindowSecondsLimit};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeterWindowHistory {
    pub window_seconds: f64,
    pub resets_at: DateTime<Utc>,
    #[serde(default)]
    pub samples: Vec<UsageSample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl MeterWindowHistory {
    pub fn matches(&self, other_window: f64, other_resets_at: DateTime<Utc>) -> bool {
        let window_tol = (other_window * 0.05).max(60.0);
        if (self.window_seconds - other_window).abs() > window_tol {
            return false;
        }
        let reset_tol = (other_window * 0.02).max(300.0).min(900.0);
        let diff_secs = ((self.resets_at - other_resets_at).num_milliseconds() as f64 / 1000.0).abs();
        diff_secs <= reset_tol
    }
}

pub struct UsageHistoryStore {
    file_path: Option<PathBuf>,
    histories: Mutex<HashMap<String, MeterWindowHistory>>,
}

impl UsageHistoryStore {
    pub const MAX_SAMPLES_PER_METER: usize = 1000;

    pub fn default_path() -> PathBuf {
        Self::default_path_with(|k| std::env::var(k).ok(), None)
    }

    pub fn default_path_with(
        env_lookup: impl Fn(&str) -> Option<String>,
        home_dir: Option<&Path>,
    ) -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = home_dir
                .map(Path::to_path_buf)
                .or_else(|| env_lookup("HOME").filter(|s| !s.is_empty()).map(PathBuf::from))
            {
                return home
                    .join("Library")
                    .join("Application Support")
                    .join("SecretAgentPacer")
                    .join("history.json");
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(appdata) = env_lookup("APPDATA").filter(|s| !s.is_empty()) {
                return PathBuf::from(appdata)
                    .join("SecretAgentPacer")
                    .join("history.json");
            }
        }
        if let Some(xdg) = env_lookup("XDG_DATA_HOME").filter(|s| !s.is_empty()) {
            return PathBuf::from(xdg)
                .join("secretagentpacer")
                .join("history.json");
        }
        let home = home_dir
            .map(Path::to_path_buf)
            .or_else(|| env_lookup("HOME").filter(|s| !s.is_empty()).map(PathBuf::from))
            .or_else(|| env_lookup("USERPROFILE").filter(|s| !s.is_empty()).map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".local")
            .join("share")
            .join("secretagentpacer")
            .join("history.json")
    }

    /// Resolves the `history.json` path for a given config path.
    ///
    /// When `config_path` differs from `default_config_path` (i.e. a custom `--config`
    /// or `SECRETAGENTPACER_CONFIG` override is active), `history.json` is isolated
    /// alongside the custom config file (`<config-parent-dir>/history.json`).
    /// Otherwise, `default_history_path` is returned unchanged.
    pub fn path_for_config(
        config_path: &Path,
        default_config_path: &Path,
        default_history_path: &Path,
    ) -> PathBuf {
        if normalize_lexical(config_path) == normalize_lexical(default_config_path) {
            return default_history_path.to_path_buf();
        }
        match config_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join("history.json"),
            Some(_) => PathBuf::from("history.json"),
            None => default_history_path.to_path_buf(),
        }
    }

    /// Resolves the `history.json` path for `config_path` against the standard
    /// default config and history paths for the given environment.
    ///
    /// Sandboxed builds always keep the default history path unchanged.
    pub fn resolve_path_for_config(
        config_path: &Path,
        sandboxed: bool,
        env_lookup: impl Fn(&str) -> Option<String>,
        home_dir: Option<&Path>,
    ) -> PathBuf {
        let default_history = Self::default_path_with(&env_lookup, home_dir);
        if sandboxed {
            return default_history;
        }
        let default_config = PacerConfig::standard_default_path(false, &env_lookup, home_dir);
        Self::path_for_config(config_path, &default_config, &default_history)
    }

    pub fn new(file_path: Option<PathBuf>) -> Self {
        let loaded = file_path
            .as_deref()
            .map(Self::load_from)
            .unwrap_or_default();
        Self {
            file_path,
            histories: Mutex::new(loaded),
        }
    }

    pub fn record(&self, snapshot: &UsageSnapshot, now: DateTime<Utc>) {
        let (Some(window), Some(resets_at)) = (
            WindowSecondsLimit::validated(snapshot.window_seconds),
            snapshot.resets_at,
        ) else {
            return;
        };

        let key = snapshot.meter_id.as_str().to_string();
        let sample_time = snapshot.observed_at.min(now);
        let used = snapshot.used_percent.clamp(0.0, 100.0);
        let window_start = resets_at - Duration::milliseconds((window * 1000.0).round() as i64);

        if sample_time < window_start - Duration::seconds(300)
            || sample_time > resets_at + Duration::seconds(300)
        {
            return;
        }

        let mut histories = self.histories.lock().unwrap_or_else(|e| e.into_inner());
        let mut metadata_changed = false;
        let mut history = if let Some(existing) = histories.get(&key) {
            if existing.matches(window, resets_at) {
                let mut h = existing.clone();
                if h.resets_at != resets_at
                    || h.window_seconds != window
                    || h.detail != snapshot.detail
                    || h.source.as_deref() != Some(snapshot.source.as_str())
                {
                    h.resets_at = resets_at;
                    h.window_seconds = window;
                    h.detail = snapshot.detail.clone();
                    h.source = Some(snapshot.source.clone());
                    metadata_changed = true;
                }
                h
            } else {
                metadata_changed = true;
                MeterWindowHistory {
                    window_seconds: window,
                    resets_at,
                    samples: Vec::new(),
                    detail: snapshot.detail.clone(),
                    source: Some(snapshot.source.clone()),
                }
            }
        } else {
            metadata_changed = true;
            MeterWindowHistory {
                window_seconds: window,
                resets_at,
                samples: Vec::new(),
                detail: snapshot.detail.clone(),
                source: Some(snapshot.source.clone()),
            }
        };

        if !snapshot.historical_samples.is_empty() {
            let min_sample_time = window_start - Duration::seconds(300);
            let max_sample_time = (resets_at + Duration::seconds(300)).min(now + Duration::seconds(60));
            let mut combined = history.samples.clone();
            combined.extend(snapshot.historical_samples.iter().cloned());
            combined.push(UsageSample::new(sample_time, used));

            let mut filtered: Vec<UsageSample> = combined
                .into_iter()
                .filter(|s| s.timestamp >= min_sample_time && s.timestamp <= max_sample_time)
                .map(|s| UsageSample::new(s.timestamp, s.used_percent.clamp(0.0, 100.0)))
                .collect();
            filtered.sort_by_key(|s| s.timestamp);

            let unchanged_interval = (window / 200.0).min(1800.0).max(300.0);
            let mut merged: Vec<UsageSample> = Vec::with_capacity(filtered.len());
            for candidate in filtered {
                if let Some(last) = merged.last() {
                    if last.used_percent >= 25.0 && candidate.used_percent < last.used_percent - 20.0 {
                        merged = vec![candidate];
                        continue;
                    }
                    if last.used_percent >= 100.0 && candidate.used_percent >= 100.0 {
                        continue;
                    }
                    if candidate.timestamp <= last.timestamp {
                        continue;
                    }
                    let delta = (candidate.used_percent - last.used_percent).abs();
                    let elapsed = (candidate.timestamp - last.timestamp).num_milliseconds() as f64 / 1000.0;
                    let should_keep = candidate.used_percent >= 100.0
                        || delta >= 0.1
                        || elapsed >= unchanged_interval;
                    if !should_keep {
                        continue;
                    }
                }
                merged.push(candidate);
            }
            if merged.len() > Self::MAX_SAMPLES_PER_METER {
                merged = Self::compact_samples(&merged, Self::MAX_SAMPLES_PER_METER);
            }
            if merged != history.samples || metadata_changed {
                history.samples = merged;
                histories.insert(key, history);
                self.save_if_needed(&histories);
            }
            return;
        }

        if let Some(last) = history.samples.last() {
            if last.used_percent >= 25.0 && used < last.used_percent - 20.0 {
                history.samples.clear();
            }
        }

        if let Some(last) = history.samples.last() {
            if last.used_percent >= 100.0 && used >= 100.0 {
                histories.insert(key, history);
                if metadata_changed {
                    self.save_if_needed(&histories);
                }
                return;
            }
            if sample_time <= last.timestamp {
                histories.insert(key, history);
                if metadata_changed {
                    self.save_if_needed(&histories);
                }
                return;
            }
            let delta = (used - last.used_percent).abs();
            let unchanged_interval = (window / 200.0).min(1800.0).max(300.0);
            let elapsed = (sample_time - last.timestamp).num_milliseconds() as f64 / 1000.0;
            let should_record = used >= 100.0 || delta >= 0.1 || elapsed >= unchanged_interval;
            if !should_record {
                histories.insert(key, history);
                if metadata_changed {
                    self.save_if_needed(&histories);
                }
                return;
            }
        }

        history.samples.push(UsageSample::new(sample_time, used));
        if history.samples.len() > Self::MAX_SAMPLES_PER_METER {
            history.samples = Self::compact_samples(&history.samples, Self::MAX_SAMPLES_PER_METER);
        }
        histories.insert(key, history);
        self.save_if_needed(&histories);
    }

    pub fn samples(&self, meter_id: &MeterId, snapshot: &UsageSnapshot) -> Vec<UsageSample> {
        let (Some(window), Some(resets_at)) = (
            WindowSecondsLimit::validated(snapshot.window_seconds),
            snapshot.resets_at,
        ) else {
            return Vec::new();
        };
        let histories = self.histories.lock().unwrap_or_else(|e| e.into_inner());
        let Some(history) = histories.get(meter_id.as_str()) else {
            return Vec::new();
        };
        if !history.matches(window, resets_at) {
            return Vec::new();
        }
        history.samples.clone()
    }

    pub fn stored_history(&self, meter_id: &MeterId) -> Option<MeterWindowHistory> {
        let histories = self.histories.lock().unwrap_or_else(|e| e.into_inner());
        histories.get(meter_id.as_str()).cloned()
    }

    pub fn fallback_snapshot(&self, meter_id: &MeterId) -> Option<UsageSnapshot> {
        let histories = self.histories.lock().unwrap_or_else(|e| e.into_inner());
        let history = histories.get(meter_id.as_str())?;
        WindowSecondsLimit::validated(Some(history.window_seconds))?;
        let last = history.samples.last()?;
        Some(UsageSnapshot {
            meter_id: meter_id.clone(),
            used_percent: last.used_percent,
            window_seconds: Some(history.window_seconds),
            window_inferred: false,
            resets_at: Some(history.resets_at),
            detail: history.detail.clone(),
            source: history.source.clone().unwrap_or_else(|| "cached".to_string()),
            note: None,
            observed_at: last.timestamp,
            fetched_at: last.timestamp,
            others: Vec::new(),
            historical_samples: Vec::new(),
        })
    }

    fn compact_samples(samples: &[UsageSample], limit: usize) -> Vec<UsageSample> {
        if samples.len() <= limit || limit < 2 {
            return samples.to_vec();
        }
        let inner_count = limit - 2;
        let source_inner = samples.len() - 2;
        let mut result = Vec::with_capacity(limit);
        result.push(samples[0].clone());
        for i in 0..inner_count {
            let idx = 1
                + (((i as f64) / (inner_count.saturating_sub(1).max(1) as f64))
                    * ((source_inner.saturating_sub(1)) as f64)) as usize;
            result.push(samples[idx].clone());
        }
        result.push(samples[samples.len() - 1].clone());
        result
    }

    fn load_from(path: &Path) -> HashMap<String, MeterWindowHistory> {
        let Ok(bytes) = fs::read(path) else {
            return HashMap::new();
        };
        let decoded: HashMap<String, MeterWindowHistory> = serde_json::from_slice(&bytes).unwrap_or_default();
        decoded
            .into_iter()
            .filter(|(_, h)| WindowSecondsLimit::validated(Some(h.window_seconds)).is_some())
            .collect()
    }

    fn save_if_needed(&self, histories: &HashMap<String, MeterWindowHistory>) {
        let Some(path) = self.file_path.as_deref() else {
            return;
        };
        let Ok(mut json) = serde_json::to_string_pretty(histories) else {
            return;
        };
        if !json.ends_with('\n') {
            json.push('\n');
        }
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("history.json");
        let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
        if fs::write(&tmp_path, json.as_bytes()).is_ok() {
            let _ = fs::rename(&tmp_path, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_huge_window_and_persists_valid_samples() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let store = UsageHistoryStore::new(None);
        let bad_snap = UsageSnapshot {
            meter_id: MeterId::from("m"),
            used_percent: 10.0,
            window_seconds: Some(1e300),
            window_inferred: false,
            resets_at: Some(now + Duration::seconds(3600)),
            detail: None,
            source: "t".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others: Vec::new(),
            historical_samples: Vec::new(),
        };
        store.record(&bad_snap, now);
        assert!(store.stored_history(&MeterId::from("m")).is_none());

        let tmp = std::env::temp_dir().join(format!("sap-hist-{}.json", std::process::id()));
        let _ = fs::remove_file(&tmp);
        let disk_store = UsageHistoryStore::new(Some(tmp.clone()));
        let good_snap = UsageSnapshot {
            meter_id: MeterId::from("m"),
            used_percent: 22.0,
            window_seconds: Some(86_400.0),
            window_inferred: false,
            resets_at: Some(now + Duration::seconds(43_200)),
            detail: Some("Daily".to_string()),
            source: "file".to_string(),
            note: None,
            observed_at: now,
            fetched_at: now,
            others: Vec::new(),
            historical_samples: Vec::new(),
        };
        disk_store.record(&good_snap, now);
        let reloaded = UsageHistoryStore::new(Some(tmp.clone()));
        let fallback = reloaded.fallback_snapshot(&MeterId::from("m")).unwrap();
        assert_eq!(fallback.used_percent, 22.0);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn path_for_config_keeps_default_when_unchanged_and_isolates_custom() {
        let default_cfg = Path::new("/Users/earv1/.config/secretagentpacer/config.json");
        let default_hist =
            Path::new("/Users/earv1/Library/Application Support/SecretAgentPacer/history.json");

        // Default config path -> default history path
        assert_eq!(
            UsageHistoryStore::path_for_config(default_cfg, default_cfg, default_hist),
            default_hist
        );

        // Lexically equivalent custom path equal to default -> default history path
        let equivalent_cfg =
            Path::new("/Users/earv1/.config/secretagentpacer/./sub/../config.json");
        assert_eq!(
            UsageHistoryStore::path_for_config(equivalent_cfg, default_cfg, default_hist),
            default_hist
        );

        // Custom config path -> isolated next to custom config
        let custom_cfg = Path::new("/Users/earv1/.config/secretagentpacer-test/config.json");
        assert_eq!(
            UsageHistoryStore::path_for_config(custom_cfg, default_cfg, default_hist),
            PathBuf::from("/Users/earv1/.config/secretagentpacer-test/history.json")
        );
    }

    #[test]
    fn resolve_path_for_config_handles_default_cli_env_equal_and_sandboxed() {
        let home = Path::new("/Users/earv1");
        let no_env = |_: &str| -> Option<String> { None };
        let default_hist = UsageHistoryStore::default_path_with(no_env, Some(home));
        let default_cfg = PacerConfig::standard_default_path(false, no_env, Some(home));

        // 1. Default config (no override)
        let resolved_default = PacerConfig::cli_config_path(&["pacer".into()], false, no_env, Some(home));
        assert_eq!(
            UsageHistoryStore::resolve_path_for_config(&resolved_default, false, no_env, Some(home)),
            default_hist
        );

        // 2. Custom --config flag
        let cli_args = vec![
            "pacer".into(),
            "--config".into(),
            "~/.config/secretagentpacer-test/config.json".into(),
        ];
        let resolved_cli = PacerConfig::cli_config_path(&cli_args, false, no_env, Some(home));
        assert_eq!(
            UsageHistoryStore::resolve_path_for_config(&resolved_cli, false, no_env, Some(home)),
            home.join(".config")
                .join("secretagentpacer-test")
                .join("history.json")
        );

        // 3. Custom SECRETAGENTPACER_CONFIG env var
        let env_override = |k: &str| match k {
            "SECRETAGENTPACER_CONFIG" => Some("~/alt-pacer/custom.json".to_string()),
            _ => None,
        };
        let resolved_env = PacerConfig::cli_config_path(&["pacer".into()], false, env_override, Some(home));
        assert_eq!(
            UsageHistoryStore::resolve_path_for_config(&resolved_env, false, env_override, Some(home)),
            home.join("alt-pacer").join("history.json")
        );

        // 4. Custom --config equal to default config path -> keeps default history path
        let equal_args = vec![
            "pacer".into(),
            "--config".into(),
            default_cfg.to_string_lossy().to_string(),
        ];
        let resolved_equal = PacerConfig::cli_config_path(&equal_args, false, no_env, Some(home));
        assert_eq!(
            UsageHistoryStore::resolve_path_for_config(&resolved_equal, false, no_env, Some(home)),
            default_hist
        );

        // 5. Sandboxed build always keeps default history path even with a different config path
        assert_eq!(
            UsageHistoryStore::resolve_path_for_config(&resolved_cli, true, no_env, Some(home)),
            default_hist
        );
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut parts: Vec<Component<'_>> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                _ => parts.push(comp),
            },
            other => parts.push(other),
        }
    }
    let mut out = PathBuf::new();
    for part in parts {
        out.push(part.as_os_str());
    }
    out
}
