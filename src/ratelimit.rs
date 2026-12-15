//! Token-bucket rate limiting per application.

use std::{collections::HashMap, sync::Mutex, time::Instant};

pub struct RateLimiter {
    per_minute: u32,
    buckets: Mutex<HashMap<i64, Bucket>>,
}

struct Bucket {
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    /// `per_minute == 0` disables limiting. Bursts of up to `per_minute` messages are allowed.
    pub fn new(per_minute: u32) -> Self {
        Self { per_minute, buckets: Mutex::new(HashMap::new()) }
    }

    /// Consumes one token for `key`. On failure returns the seconds until a token is available.
    pub fn check(&self, key: i64) -> Result<(), u64> {
        self.check_at(key, Instant::now())
    }

    fn check_at(&self, key: i64, now: Instant) -> Result<(), u64> {
        if self.per_minute == 0 {
            return Ok(());
        }
        let capacity = f64::from(self.per_minute);
        let rate = capacity / 60.0;
        let mut buckets = self.buckets.lock().expect("rate limiter lock poisoned");
        let bucket = buckets.entry(key).or_insert(Bucket { tokens: capacity, last: now });
        let elapsed = now.saturating_duration_since(bucket.last).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * rate).min(capacity);
        bucket.last = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            Err(((1.0 - bucket.tokens) / rate).ceil().max(1.0) as u64)
        }
    }

    pub fn forget(&self, key: i64) {
        self.buckets.lock().expect("rate limiter lock poisoned").remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn allows_burst_then_limits_then_refills() {
        let rl = RateLimiter::new(60); // one per second
        let t0 = Instant::now();
        for _ in 0..60 {
            assert!(rl.check_at(1, t0).is_ok());
        }
        assert_eq!(rl.check_at(1, t0), Err(1));
        assert!(rl.check_at(2, t0).is_ok(), "buckets are per key");
        assert!(rl.check_at(1, t0 + Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn zero_disables() {
        let rl = RateLimiter::new(0);
        for _ in 0..10_000 {
            assert!(rl.check(1).is_ok());
        }
    }
}
