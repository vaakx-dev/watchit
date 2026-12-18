use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use watchit_core::Viewer;

const DEFAULT_TTL: Duration = Duration::from_secs(30);
const MAX_ENTRIES: usize = 256;

#[derive(Clone, Copy)]
struct CachedViewer {
    viewer: Viewer,
    expires_at: Instant,
}

#[derive(Clone, Copy)]
enum InvalidationScope {
    Token([u8; 32]),
    Profile(i64),
    All,
}

#[derive(Default)]
struct CacheState {
    sessions: HashMap<[u8; 32], CachedViewer>,
    profiles: HashMap<i64, CachedViewer>,
    generation: u64,
    in_flight: usize,
}

pub(crate) enum LookupResult {
    Hit(Viewer),
    Miss { generation: u64 },
}

#[derive(Clone)]
pub(crate) struct ViewerCache {
    inner: Arc<Mutex<CacheState>>,
    ttl: Duration,
    capacity: usize,
}

pub struct MutationGuard {
    inner: Arc<Mutex<CacheState>>,
    scope: InvalidationScope,
}

fn lock_state(mutex: &Mutex<CacheState>) -> MutexGuard<'_, CacheState> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn evict_scope(state: &mut CacheState, scope: InvalidationScope) {
    match scope {
        InvalidationScope::Token(digest) => {
            state.sessions.remove(&digest);
        }
        InvalidationScope::Profile(profile) => {
            state.profiles.remove(&profile);
            state.sessions.retain(|_, entry| entry.viewer.profile != profile);
        }
        InvalidationScope::All => {
            state.sessions.clear();
            state.profiles.clear();
        }
    }
}

fn evict_if_full<K: Eq + Hash + Copy>(
    entries: &mut HashMap<K, CachedViewer>,
    key: &K,
    capacity: usize,
    now: Instant,
) {
    if entries.len() < capacity || entries.contains_key(key) {
        return;
    }
    entries.retain(|_, entry| entry.expires_at > now);
    if entries.len() < capacity {
        return;
    }
    if let Some((&oldest, _)) = entries.iter().min_by_key(|(_, entry)| entry.expires_at) {
        entries.remove(&oldest);
    }
}

fn lookup_entry<K: Eq + Hash>(
    entries: &mut HashMap<K, CachedViewer>,
    key: &K,
    now: Instant,
    generation: u64,
) -> LookupResult {
    match entries.get(key) {
        Some(entry) if entry.expires_at > now => LookupResult::Hit(entry.viewer),
        Some(_) => {
            entries.remove(key);
            LookupResult::Miss { generation }
        }
        None => LookupResult::Miss { generation },
    }
}

impl ViewerCache {
    pub(crate) fn new() -> Self {
        Self::with_ttl_and_capacity(DEFAULT_TTL, MAX_ENTRIES)
    }

    pub(crate) fn with_ttl_and_capacity(ttl: Duration, capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CacheState::default())),
            ttl,
            capacity,
        }
    }

    pub(crate) fn lookup_session(&self, digest: &[u8; 32], now: Instant) -> LookupResult {
        let mut state = lock_state(&self.inner);
        let generation = state.generation;
        lookup_entry(&mut state.sessions, digest, now, generation)
    }

    pub(crate) fn lookup_profile(&self, profile: i64, now: Instant) -> LookupResult {
        let mut state = lock_state(&self.inner);
        let generation = state.generation;
        lookup_entry(&mut state.profiles, &profile, now, generation)
    }

    pub(crate) fn store_session(&self, digest: [u8; 32], viewer: Viewer, generation: u64, now: Instant) {
        if self.ttl.is_zero() || self.capacity == 0 {
            return;
        }
        let mut state = lock_state(&self.inner);
        if state.in_flight > 0 || state.generation != generation {
            return;
        }
        evict_if_full(&mut state.sessions, &digest, self.capacity, now);
        state.sessions.insert(
            digest,
            CachedViewer {
                viewer,
                expires_at: now + self.ttl,
            },
        );
    }

    pub(crate) fn store_profile(&self, profile: i64, viewer: Viewer, generation: u64, now: Instant) {
        if self.ttl.is_zero() || self.capacity == 0 {
            return;
        }
        let mut state = lock_state(&self.inner);
        if state.in_flight > 0 || state.generation != generation {
            return;
        }
        evict_if_full(&mut state.profiles, &profile, self.capacity, now);
        state.profiles.insert(
            profile,
            CachedViewer {
                viewer,
                expires_at: now + self.ttl,
            },
        );
    }

    pub(crate) fn begin_token_mutation(&self, digest: [u8; 32]) -> MutationGuard {
        self.begin_mutation(InvalidationScope::Token(digest))
    }

    pub(crate) fn begin_profile_mutation(&self, profile: i64) -> MutationGuard {
        self.begin_mutation(InvalidationScope::Profile(profile))
    }

    pub(crate) fn begin_all_mutation(&self) -> MutationGuard {
        self.begin_mutation(InvalidationScope::All)
    }

    pub(crate) fn invalidate_profile(&self, profile: i64) {
        self.invalidate(InvalidationScope::Profile(profile));
    }

    pub(crate) fn invalidate_all(&self) {
        self.invalidate(InvalidationScope::All);
    }

    fn begin_mutation(&self, scope: InvalidationScope) -> MutationGuard {
        let mut state = lock_state(&self.inner);
        state.in_flight += 1;
        state.generation = state.generation.wrapping_add(1);
        evict_scope(&mut state, scope);
        MutationGuard {
            inner: Arc::clone(&self.inner),
            scope,
        }
    }

    fn invalidate(&self, scope: InvalidationScope) {
        let mut state = lock_state(&self.inner);
        state.generation = state.generation.wrapping_add(1);
        evict_scope(&mut state, scope);
    }
}

impl Drop for MutationGuard {
    fn drop(&mut self) {
        let mut state = lock_state(&self.inner);
        state.in_flight = state.in_flight.saturating_sub(1);
        state.generation = state.generation.wrapping_add(1);
        evict_scope(&mut state, self.scope);
    }
}
