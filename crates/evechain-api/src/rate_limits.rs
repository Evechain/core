use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_TRACKED_IPS: usize = 10_000;
const MIN_WINDOW_SECS: u64 = 1;

#[derive(Debug, Clone, Copy)]
struct WindowBucket {
    window_started: Instant,
    last_seen: Instant,
    requests: usize,
}

#[derive(Debug)]
pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Mutex<HashMap<IpAddr, WindowBucket>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window_secs: u64) -> Self {
        Self {
            max_requests,
            window: Duration::from_secs(window_secs.max(MIN_WINDOW_SECS)),
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn allow(&self, ip: IpAddr) -> bool {
        self.allow_at(ip, Instant::now())
    }

    fn allow_at(&self, ip: IpAddr, now: Instant) -> bool {
        if self.max_requests == 0 {
            return false;
        }

        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(bucket) = buckets.get_mut(&ip) {
            if now.saturating_duration_since(bucket.window_started) >= self.window {
                bucket.window_started = now;
                bucket.requests = 0;
            }
            bucket.last_seen = now;
            if bucket.requests >= self.max_requests {
                return false;
            }
            bucket.requests += 1;
            return true;
        }

        // Keep per-client memory bounded even when callers can present many
        // distinct source addresses. A bucket stores a counter, not one
        // timestamp per request.
        if buckets.len() >= MAX_TRACKED_IPS {
            buckets
                .retain(|_, bucket| now.saturating_duration_since(bucket.last_seen) < self.window);
        }
        // Do not evict an active client's bucket: otherwise an attacker with
        // many source addresses could churn the table and reset other clients.
        if buckets.len() >= MAX_TRACKED_IPS {
            return false;
        }

        buckets.insert(
            ip,
            WindowBucket {
                window_started: now,
                last_seen: now,
                requests: 1,
            },
        );
        true
    }

    #[cfg(test)]
    fn tracked_ip_count(&self) -> usize {
        self.buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn ipv4(last: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, last))
    }

    #[test]
    fn enforces_per_ip_window_and_resets_after_window() {
        let limiter = RateLimiter::new(2, 60);
        let start = Instant::now();
        assert!(limiter.allow_at(ipv4(1), start));
        assert!(limiter.allow_at(ipv4(1), start + Duration::from_secs(1)));
        assert!(!limiter.allow_at(ipv4(1), start + Duration::from_secs(2)));
        assert!(limiter.allow_at(ipv4(1), start + Duration::from_secs(60)));
    }

    #[test]
    fn isolates_clients_and_denies_zero_limit() {
        let limiter = RateLimiter::new(1, 60);
        let start = Instant::now();
        assert!(limiter.allow_at(ipv4(1), start));
        assert!(!limiter.allow_at(ipv4(1), start));
        assert!(limiter.allow_at(ipv4(2), start));

        let deny_all = RateLimiter::new(0, 60);
        assert!(!deny_all.allow_at(ipv4(3), start));
    }

    #[test]
    fn clamps_zero_length_windows_to_one_second() {
        let limiter = RateLimiter::new(1, 0);
        let start = Instant::now();
        assert!(limiter.allow_at(ipv4(1), start));
        assert!(!limiter.allow_at(ipv4(1), start + Duration::from_millis(500)));
        assert!(limiter.allow_at(ipv4(1), start + Duration::from_secs(1)));
    }

    #[test]
    fn source_address_cardinality_is_bounded() {
        let limiter = RateLimiter::new(10, 60);
        let start = Instant::now();
        for value in 0..MAX_TRACKED_IPS {
            limiter.allow_at(IpAddr::V6(Ipv6Addr::from(value as u128)), start);
        }
        assert_eq!(limiter.tracked_ip_count(), MAX_TRACKED_IPS);

        assert!(!limiter.allow_at(
            IpAddr::V6(Ipv6Addr::from((MAX_TRACKED_IPS + 1) as u128)),
            start
        ));
        assert_eq!(limiter.tracked_ip_count(), MAX_TRACKED_IPS);
    }
}
