use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::Mutex;

use tokio::sync::watch;

pub struct Singleflight<K, V> {
    flights: Mutex<HashMap<K, watch::Receiver<Option<V>>>>,
}

impl<K, V> Singleflight<K, V> {
    pub fn new() -> Self {
        Self {
            flights: Mutex::new(HashMap::new()),
        }
    }
}

impl<K, V> Default for Singleflight<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

struct Guard<'a, K: Eq + Hash, V> {
    flights: &'a Mutex<HashMap<K, watch::Receiver<Option<V>>>>,
    key: Option<K>,
}

impl<K: Eq + Hash, V> Drop for Guard<'_, K, V> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.flights.lock().unwrap().remove(&key);
        }
    }
}

impl<K, V> Singleflight<K, V>
where
    K: Eq + Hash + Clone,
    V: Clone,
{
    pub async fn run<F, Fut>(&self, key: K, work: F) -> V
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = V>,
    {
        loop {
            let existing = {
                let mut flights = self.flights.lock().unwrap();
                match flights.get(&key) {
                    Some(receiver) => Ok(receiver.clone()),
                    None => {
                        let (sender, receiver) = watch::channel(None);
                        flights.insert(key.clone(), receiver);
                        Err(sender)
                    }
                }
            };
            match existing {
                Ok(mut receiver) => {
                    if let Ok(value) = receiver.wait_for(Option::is_some).await
                        && let Some(value) = value.clone()
                    {
                        return value;
                    }
                }
                Err(sender) => {
                    let guard = Guard {
                        flights: &self.flights,
                        key: Some(key),
                    };
                    let value = work().await;
                    drop(guard);
                    let _ = sender.send(Some(value.clone()));
                    return value;
                }
            }
        }
    }
}
