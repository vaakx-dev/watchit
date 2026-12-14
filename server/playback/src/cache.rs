use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::OnceCell;
use watchit_core::AppResult;

struct Entry<V> {
    cell: Arc<OnceCell<V>>,
    last_used: u64,
}

struct State<K, V> {
    clock: u64,
    entries: HashMap<K, Entry<V>>,
}

pub struct BoundedCache<K, V> {
    capacity: usize,
    state: Mutex<State<K, V>>,
}

impl<K, V> BoundedCache<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            state: Mutex::new(State {
                clock: 0,
                entries: HashMap::new(),
            }),
        }
    }

    pub fn get_cached(&self, key: &K) -> Option<V> {
        let mut state = self.lock();
        let tick = state.clock.wrapping_add(1);
        let value = state.entries.get_mut(key).and_then(|entry| {
            let value = entry.cell.get().cloned()?;
            entry.last_used = tick;
            Some(value)
        })?;
        state.clock = tick;
        Some(value)
    }

    pub async fn get_or_try_init<F, Fut>(&self, key: &K, init: F) -> AppResult<V>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = AppResult<V>>,
    {
        let cell = self.lookup_or_insert(key);
        match cell.get_or_try_init(init).await {
            Ok(value) => Ok(value.clone()),
            Err(error) => {
                self.remove_if_empty(key, &cell);
                Err(error)
            }
        }
    }

    fn lookup_or_insert(&self, key: &K) -> Arc<OnceCell<V>> {
        let mut state = self.lock();
        state.clock = state.clock.wrapping_add(1);
        let tick = state.clock;
        if let Some(entry) = state.entries.get_mut(key) {
            entry.last_used = tick;
            return entry.cell.clone();
        }
        let cell = Arc::new(OnceCell::new());
        state.entries.insert(
            key.clone(),
            Entry {
                cell: cell.clone(),
                last_used: tick,
            },
        );
        evict_excess(&mut state, self.capacity, key);
        cell
    }

    fn remove_if_empty(&self, key: &K, cell: &Arc<OnceCell<V>>) {
        let mut state = self.lock();
        let should_remove = state
            .entries
            .get(key)
            .is_some_and(|entry| Arc::ptr_eq(&entry.cell, cell) && !entry.cell.initialized());
        if should_remove {
            state.entries.remove(key);
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<K, V>> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn evict_excess<K, V>(state: &mut State<K, V>, capacity: usize, keep: &K)
where
    K: Eq + Hash + Clone,
{
    while state.entries.len() > capacity {
        let victim = state
            .entries
            .iter()
            .filter(|(key, _)| *key != keep)
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone());
        match victim {
            Some(key) => {
                state.entries.remove(&key);
            }
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use watchit_core::AppError;

    struct SeededRng(u64);

    impl SeededRng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }
    }

    #[tokio::test]
    async fn evicts_least_recently_used_entry() {
        let cache: BoundedCache<u32, u32> = BoundedCache::new(2);
        let loads = Arc::new(AtomicUsize::new(0));
        let load = |value: u32, loads: Arc<AtomicUsize>| async move {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(value * 10)
        };

        assert_eq!(cache.get_or_try_init(&1, || load(1, loads.clone())).await.unwrap(), 10);
        assert_eq!(cache.get_or_try_init(&2, || load(2, loads.clone())).await.unwrap(), 20);
        assert_eq!(cache.get_or_try_init(&1, || load(1, loads.clone())).await.unwrap(), 10);
        assert_eq!(loads.load(Ordering::SeqCst), 2);

        assert_eq!(cache.get_or_try_init(&3, || load(3, loads.clone())).await.unwrap(), 30);
        assert_eq!(cache.lock().entries.len(), 2);
        assert!(cache.lock().entries.contains_key(&1));
        assert!(cache.lock().entries.contains_key(&3));
        assert!(!cache.lock().entries.contains_key(&2));
    }

    #[tokio::test]
    async fn failed_init_does_not_occupy_slot_and_retries_cleanly() {
        let cache: BoundedCache<u32, u32> = BoundedCache::new(2);
        let attempt = Arc::new(AtomicUsize::new(0));

        let first = cache
            .get_or_try_init(&7, || {
                let attempt = attempt.clone();
                async move {
                    attempt.fetch_add(1, Ordering::SeqCst);
                    Err(AppError::internal("transient"))
                }
            })
            .await;
        assert!(first.is_err());
        assert_eq!(cache.lock().entries.len(), 0);

        let second = cache
            .get_or_try_init(&7, || {
                let attempt = attempt.clone();
                async move {
                    attempt.fetch_add(1, Ordering::SeqCst);
                    Ok(70)
                }
            })
            .await
            .unwrap();
        assert_eq!(second, 70);
        assert_eq!(attempt.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn deduplicates_concurrent_lookups_for_same_key() {
        let cache = Arc::new(BoundedCache::<u32, u32>::new(4));
        let loads = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..8 {
            let cache = cache.clone();
            let loads = loads.clone();
            let started = started.clone();
            let release = release.clone();
            tasks.spawn(async move {
                cache
                    .get_or_try_init(&42, || async move {
                        loads.fetch_add(1, Ordering::SeqCst);
                        started.notify_one();
                        release.notified().await;
                        Ok(420)
                    })
                    .await
                    .unwrap()
            });
        }
        started.notified().await;
        tokio::task::yield_now().await;
        release.notify_waiters();
        while let Some(result) = tasks.join_next().await {
            assert_eq!(result.unwrap(), 420);
        }
        assert_eq!(loads.load(Ordering::SeqCst), 1);
        assert_eq!(cache.get_cached(&42), Some(420));
        assert_eq!(cache.get_cached(&99), None);
    }

    #[tokio::test]
    async fn property_cache_never_exceeds_capacity() {
        let mut rng = SeededRng(0x5eed_cafe_1234_5678);
        for capacity in [1usize, 2, 4, 8, 16] {
            let cache: BoundedCache<u32, u32> = BoundedCache::new(capacity);
            let key_space = (capacity as u32) * 3 + 2;
            for _ in 0..120 {
                let key = (rng.next_u64() % u64::from(key_space)) as u32;
                let fail = rng.next_u64().is_multiple_of(7);
                let _ = cache
                    .get_or_try_init(&key, || async move {
                        if fail {
                            Err(AppError::internal("fail"))
                        } else {
                            Ok(key)
                        }
                    })
                    .await;
                assert!(cache.lock().entries.len() <= capacity);
            }
        }
    }
}
