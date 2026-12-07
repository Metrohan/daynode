use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Lightweight in-memory sliding-window rate limiter for login attempts.
/// No background threads; prunes stale entries opportunistically.
#[derive(Debug)]
pub struct LoginRateLimiter {
    max_attempts: usize,
    window: Duration,
    max_keys: usize,
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl LoginRateLimiter {
    pub fn new(max_attempts: usize, window: Duration) -> Self {
        Self {
            max_attempts,
            window,
            max_keys: 256,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_limited(&self, key: &str) -> bool {
        let now = Instant::now();
        let Ok(mut map) = self.buckets.lock() else {
            return false;
        };
        if let Some(times) = map.get_mut(key) {
            prune_deque(times, now, self.window);
            times.len() >= self.max_attempts
        } else {
            false
        }
    }

    pub fn record_failure(&self, key: &str) {
        let now = Instant::now();
        let Ok(mut map) = self.buckets.lock() else {
            return;
        };

        if map.len() >= self.max_keys && !map.contains_key(key) {
            map.retain(|_, times| {
                prune_deque(times, now, self.window);
                !times.is_empty()
            });
            if map.len() >= self.max_keys {
                if let Some(oldest_key) = map.keys().next().cloned() {
                    map.remove(&oldest_key);
                }
            }
        }

        let entry = map.entry(key.to_string()).or_default();
        prune_deque(entry, now, self.window);
        entry.push_back(now);
    }

    pub fn clear(&self, key: &str) {
        if let Ok(mut map) = self.buckets.lock() {
            map.remove(key);
        }
    }
}

fn prune_deque(times: &mut VecDeque<Instant>, now: Instant, window: Duration) {
    while let Some(&front) = times.front() {
        if now.duration_since(front) > window {
            times.pop_front();
        } else {
            break;
        }
    }
}
