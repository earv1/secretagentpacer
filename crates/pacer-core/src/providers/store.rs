use chrono::{DateTime, Utc};
use futures::future::join_all;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::config::{MeterConfig, MeterSourceType, PacerConfig};
use crate::history::UsageHistoryStore;
use crate::models::{MeterId, ProviderState, UsageSample, UsageSnapshot};
use crate::providers::{ProviderError, UsageProvider};
use crate::providers::factory::{ProviderFactory, ProviderFactoryContext};
use crate::thresholds::Thresholds;

pub const MIN_FETCH_GAP_SECS: f64 = 30.0;

pub struct MeterStore {
    pub meters: Vec<MeterConfig>,
    pub providers: HashMap<MeterId, Arc<dyn UsageProvider>>,
    pub states: HashMap<MeterId, ProviderState>,
    pub history: Arc<UsageHistoryStore>,
    pub factory: ProviderFactory,
    pub thresholds: Thresholds,
    in_flight: HashSet<MeterId>,
}

impl MeterStore {
    pub fn new(
        config: &PacerConfig,
        history: Arc<UsageHistoryStore>,
        factory: ProviderFactory,
        context: &ProviderFactoryContext,
    ) -> Self {
        let active_meters = config.effective_meters();
        let providers = factory.make_providers(&active_meters, context);
        let mut store = Self {
            meters: active_meters,
            providers,
            states: HashMap::new(),
            history,
            factory,
            thresholds: config.resolved_thresholds(),
            in_flight: HashSet::new(),
        };
        store.hydrate_from_history();
        store
    }

    pub fn is_refreshing(&self) -> bool {
        !self.in_flight.is_empty()
    }

    pub fn apply_config(&mut self, config: &PacerConfig, context: &ProviderFactoryContext) {
        let active_meters = config.effective_meters();
        let active_ids: HashSet<MeterId> = active_meters.iter().map(|m| m.id.clone()).collect();
        self.meters = active_meters;
        self.thresholds = config.resolved_thresholds();
        self.providers = self.factory.make_providers(&self.meters, context);
        self.states.retain(|id, _| active_ids.contains(id));
        self.hydrate_from_history();
    }

    pub fn samples(&self, meter_id: &MeterId) -> Vec<UsageSample> {
        let Some(snapshot) = self.states.get(meter_id).and_then(|s| s.snapshot.as_ref()) else {
            return Vec::new();
        };
        if snapshot.source == "demo" {
            return snapshot.historical_samples.clone();
        }
        self.history.samples(meter_id, snapshot)
    }

    pub fn all_samples(&self) -> HashMap<MeterId, Vec<UsageSample>> {
        let mut result = HashMap::new();
        for (id, state) in &self.states {
            if let Some(snapshot) = &state.snapshot {
                let samples = if snapshot.source == "demo" {
                    snapshot.historical_samples.clone()
                } else {
                    self.history.samples(id, snapshot)
                };
                result.insert(id.clone(), samples);
            }
        }
        result
    }

    fn hydrate_from_history(&mut self) {
        for meter in &self.meters {
            if meter.source.source_type == MeterSourceType::Demo {
                continue;
            }
            if self
                .states
                .get(&meter.id)
                .and_then(|s| s.snapshot.as_ref())
                .is_some()
            {
                continue;
            }
            if let Some(cached) = self.history.fallback_snapshot(&meter.id) {
                let entry = self.states.entry(meter.id.clone()).or_default();
                entry.snapshot = Some(cached);
            }
        }
    }

    pub async fn refresh_all(&mut self, now: DateTime<Utc>, force: bool) {
        self.refresh(None, now, force).await;
    }

    pub fn begin_refresh(
        &mut self,
        meter_ids: Option<&HashSet<MeterId>>,
        now: DateTime<Utc>,
        force: bool,
    ) -> Vec<Arc<dyn UsageProvider>> {
        let mut due: Vec<Arc<dyn UsageProvider>> = Vec::new();
        for meter in &self.meters {
            let id = &meter.id;
            if let Some(filter) = meter_ids {
                if !filter.contains(id) {
                    continue;
                }
            }
            let Some(provider) = self.providers.get(id) else {
                continue;
            };
            if self.in_flight.contains(id) {
                continue;
            }
            if !force {
                if let Some(last) = self.states.get(id).and_then(|s| s.last_attempt) {
                    let age_secs = (now - last).num_milliseconds() as f64 / 1000.0;
                    if (0.0..MIN_FETCH_GAP_SECS).contains(&age_secs) {
                        continue;
                    }
                }
            }
            due.push(provider.clone());
        }

        for p in &due {
            self.in_flight.insert(p.meter_id().clone());
        }
        due
    }

    pub async fn execute_refresh_tasks(
        due: Vec<Arc<dyn UsageProvider>>,
        now: DateTime<Utc>,
    ) -> Vec<(MeterId, Result<UsageSnapshot, ProviderError>)> {
        join_all(due.into_iter().map(|provider| async move {
            let id = provider.meter_id().clone();
            let res = provider.fetch(now).await;
            (id, res)
        }))
        .await
    }

    pub fn finish_refresh(
        &mut self,
        results: Vec<(MeterId, Result<UsageSnapshot, ProviderError>)>,
        now: DateTime<Utc>,
    ) {
        let active_ids: HashSet<MeterId> = self.meters.iter().map(|m| m.id.clone()).collect();
        for (id, res) in results {
            self.in_flight.remove(&id);
            if !active_ids.contains(&id) {
                continue;
            }
            let state = self.states.entry(id.clone()).or_default();
            state.last_attempt = Some(now);
            match res {
                Ok(snapshot) => {
                    let is_demo = snapshot.source == "demo";
                    if !is_demo {
                        self.history.record(&snapshot, now);
                    }
                    state.snapshot = Some(snapshot);
                    state.error = None;
                }
                Err(err) => {
                    state.error = Some(err.to_string());
                    if state.snapshot.is_none() {
                        state.snapshot = self.history.fallback_snapshot(&id);
                    }
                }
            }
        }
    }

    pub async fn refresh(
        &mut self,
        meter_ids: Option<&HashSet<MeterId>>,
        now: DateTime<Utc>,
        force: bool,
    ) {
        let due = self.begin_refresh(meter_ids, now, force);
        if due.is_empty() {
            return;
        }
        let results = Self::execute_refresh_tasks(due, now).await;
        self.finish_refresh(results, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MeterSourceConfig;

    #[tokio::test]
    async fn meter_store_refreshes_demo_and_respects_min_fetch_gap() {
        let cfg = PacerConfig::default_config(false).with_demo_mode(true);
        let history = Arc::new(UsageHistoryStore::new(None));
        let ctx = ProviderFactoryContext::new(None, false, cfg.resolved_thresholds());
        let mut store = MeterStore::new(&cfg, history, ProviderFactory, &ctx);

        let now = Utc::now();
        store.refresh_all(now, false).await;
        assert_eq!(store.states.len(), 3);
        for meter in &store.meters {
            let st = store.states.get(&meter.id).unwrap();
            assert!(st.error.is_none());
            assert!(st.snapshot.is_some());
        }

        // Within MIN_FETCH_GAP_SECS without force: should skip
        let t1 = now + chrono::Duration::seconds(10);
        store.refresh_all(t1, false).await;
        for meter in &store.meters {
            assert_eq!(store.states[&meter.id].last_attempt, Some(now));
        }

        // With force: should update last_attempt
        store.refresh_all(t1, true).await;
        for meter in &store.meters {
            assert_eq!(store.states[&meter.id].last_attempt, Some(t1));
        }
    }

    #[tokio::test]
    async fn meter_store_falls_back_to_history_on_error() {
        let dir = std::env::temp_dir().join(format!("pacer-store-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let missing_path = dir.join("missing.json");
        let mut src = MeterSourceConfig::new(MeterSourceType::File);
        src.path = Some(missing_path.to_string_lossy().to_string());

        let mut cfg = PacerConfig::default_config(false).with_demo_mode(false);
        cfg.meters = vec![MeterConfig {
            id: MeterId::new("m1"),
            name: "Meter 1".to_string(),
            enabled: Some(true),
            source: src,
        }];

        let history = Arc::new(UsageHistoryStore::new(None));
        let cached = crate::models::UsageSnapshot {
            meter_id: MeterId::new("m1"),
            used_percent: 33.0,
            window_seconds: Some(604_800.0),
            window_inferred: false,
            resets_at: Some(Utc::now() + chrono::Duration::days(3)),
            detail: None,
            source: "file".to_string(),
            note: None,
            observed_at: Utc::now() - chrono::Duration::minutes(5),
            fetched_at: Utc::now() - chrono::Duration::minutes(5),
            others: vec![],
            historical_samples: vec![],
        };
        history.record(&cached, cached.fetched_at);

        let ctx = ProviderFactoryContext::new(None, false, cfg.resolved_thresholds());
        let mut store = MeterStore::new(&cfg, history, ProviderFactory, &ctx);
        assert!(store.states.get(&MeterId::new("m1")).and_then(|s| s.snapshot.as_ref()).is_some());

        store.refresh_all(Utc::now(), true).await;
        let st = store.states.get(&MeterId::new("m1")).unwrap();
        assert!(st.error.is_some());
        assert_eq!(st.snapshot.as_ref().unwrap().used_percent, 33.0);
    }
}
