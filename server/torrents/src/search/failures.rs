use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FAILURE_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_FAILURES: usize = 512;

#[derive(Clone)]
pub struct Failures {
    ttl: Duration,
    max_entries: usize,
    entries: Arc<Mutex<HashMap<String, Instant>>>,
}

impl Default for Failures {
    fn default() -> Self {
        Self::new(FAILURE_TTL, MAX_FAILURES)
    }
}

impl Failures {
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        Self {
            ttl,
            max_entries: max_entries.max(1),
            entries: Arc::default(),
        }
    }

    pub fn record(&self, info_hash: &str) {
        self.record_at(info_hash, Instant::now());
    }

    pub fn record_at(&self, info_hash: &str, now: Instant) {
        let key = info_hash.to_ascii_lowercase();
        let mut entries = self.entries.lock().expect("failures lock");
        entries.retain(|_, failed_at| now.saturating_duration_since(*failed_at) < self.ttl);
        if !entries.contains_key(&key) && entries.len() >= self.max_entries
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, failed_at)| *failed_at)
                .map(|(oldest_key, _)| oldest_key.clone())
        {
            entries.remove(&oldest);
        }
        entries.insert(key, now);
    }

    pub fn clear(&self, info_hash: &str) {
        let key = info_hash.to_ascii_lowercase();
        self.entries.lock().expect("failures lock").remove(&key);
    }

    pub fn is_failed(&self, info_hash: &str) -> bool {
        self.is_failed_at(info_hash, Instant::now())
    }

    pub fn is_failed_at(&self, info_hash: &str, now: Instant) -> bool {
        let key = info_hash.to_ascii_lowercase();
        let mut entries = self.entries.lock().expect("failures lock");
        let Some(&failed_at) = entries.get(&key) else {
            return false;
        };
        if now.saturating_duration_since(failed_at) >= self.ttl {
            entries.remove(&key);
            return false;
        }
        true
    }

    pub fn active(&self) -> HashSet<String> {
        self.active_at(Instant::now())
    }

    pub fn active_at(&self, now: Instant) -> HashSet<String> {
        let mut entries = self.entries.lock().expect("failures lock");
        entries.retain(|_, failed_at| now.saturating_duration_since(*failed_at) < self.ttl);
        entries.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_clears_and_bounds_capacity() {
        let failures = Failures::new(Duration::from_secs(60), 2);
        let start = Instant::now();

        failures.record_at("AAAA", start);
        assert!(failures.is_failed_at("aaaa", start + Duration::from_secs(30)));
        assert!(!failures.is_failed_at("aaaa", start + Duration::from_secs(60)));

        failures.record_at("h1", start);
        failures.record_at("h2", start + Duration::from_secs(10));
        failures.record_at("h3", start + Duration::from_secs(20));
        let active = failures.active_at(start + Duration::from_secs(25));
        assert!(!active.contains("h1"));
        assert!(active.contains("h2"));
        assert!(active.contains("h3"));

        failures.clear("H2");
        assert!(!failures.is_failed_at("h2", start + Duration::from_secs(25)));
    }
}
