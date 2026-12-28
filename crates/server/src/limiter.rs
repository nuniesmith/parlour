//! A1: login rate limiting — per-IP and per-account backoff, for
//! passwords and PINs wherever one is asked for (R25-30).
//!
//! In-memory on purpose: it only needs to slow down password
//! guessing on this one process, and a restart clearing the
//! counters is acceptable (the counters are not a security
//! boundary, the password check is). After `FREE_FAILURES`
//! consecutive failures the key locks for 60s, doubling per
//! further failure, capped at an hour. A success clears the key.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::error::AppError;

const FREE_FAILURES: u32 = 4;
const BASE_LOCK: Duration = Duration::from_secs(60);
const MAX_LOCK: Duration = Duration::from_secs(3600);

/// The key of an account's password. No name is longer than 32 characters
/// (`auth::validate_username`), so a made-up one takes no more room.
pub fn user_key(username: &str) -> String {
    let name: String = username.chars().take(33).collect();
    format!("user:{}", name.to_lowercase())
}

/// The key of the address `what` is guessed from.
pub fn ip_key(what: &str, ip: Option<IpAddr>) -> String {
    format!("{what}:{}", ip.map(|ip| ip.to_string()).unwrap_or_default())
}

#[derive(Default)]
struct Attempt {
    failures: u32,
    locked_until: Option<Instant>,
}

#[derive(Default)]
pub struct LoginLimiter {
    attempts: Mutex<HashMap<String, Attempt>>,
}

impl LoginLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Count a try as a failure before the secret is checked, or refuse it
    /// (429) while one of `keys` is locked. Checking takes a while, so tries
    /// sent all at once would get through if they were counted afterwards.
    /// A right one is followed by [`Self::succeeded`].
    pub fn attempt(&self, keys: &[&str], now: Instant) -> Result<(), AppError> {
        let mut map = self.attempts.lock().expect("limiter lock");
        let locked = keys
            .iter()
            .filter_map(|key| map.get(*key)?.locked_until)
            .find(|until| *until > now);
        if let Some(until) = locked {
            return Err(AppError::RateLimited((until - now).as_secs().max(1)));
        }
        for key in keys {
            let attempt = map.entry(key.to_string()).or_default();
            attempt.failures += 1;
            if attempt.failures > FREE_FAILURES {
                let over = attempt.failures - FREE_FAILURES - 1;
                let factor = 2u32.saturating_pow(over.min(6));
                let lock = (BASE_LOCK * factor).min(MAX_LOCK);
                attempt.locked_until = Some(now + lock);
            }
        }
        Ok(())
    }

    /// The secret was right: `keys` start again from nothing.
    pub fn succeeded(&self, keys: &[&str]) {
        let mut map = self.attempts.lock().expect("limiter lock");
        for key in keys {
            map.remove(*key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seconds a refused try still has to wait.
    fn wait(tried: Result<(), AppError>) -> Option<u64> {
        match tried {
            Ok(()) => None,
            Err(AppError::RateLimited(secs)) => Some(secs),
            Err(e) => panic!("{e:?}"),
        }
    }

    #[test]
    fn first_failures_are_free_then_lockout_doubles() {
        let limiter = LoginLimiter::new();
        let t0 = Instant::now();
        let at = |secs| wait(limiter.attempt(&["k"], t0 + Duration::from_secs(secs)));
        // None of these waits for an answer, as when they come all at once.
        for _ in 0..FREE_FAILURES + 1 {
            assert_eq!(at(0), None);
        }
        assert_eq!(at(0), Some(60));
        // A refused try isn't counted.
        assert_eq!(at(30), Some(30));
        assert_eq!(at(61), None);
        assert_eq!(at(61), Some(120));
        assert_eq!(wait(limiter.attempt(&["other"], t0)), None);
    }

    #[test]
    fn a_try_needs_all_of_its_keys() {
        let limiter = LoginLimiter::new();
        let t0 = Instant::now();
        for _ in 0..FREE_FAILURES + 1 {
            assert_eq!(wait(limiter.attempt(&["ip", "ada"], t0)), None);
        }
        assert_eq!(wait(limiter.attempt(&["ip", "bob"], t0)), Some(60));
        // Bob's own count hasn't moved.
        for _ in 0..FREE_FAILURES + 1 {
            assert_eq!(wait(limiter.attempt(&["home", "bob"], t0)), None);
        }
    }

    #[test]
    fn success_clears_the_counter() {
        let limiter = LoginLimiter::new();
        let t0 = Instant::now();
        for _ in 0..FREE_FAILURES + 1 {
            assert_eq!(wait(limiter.attempt(&["ip", "ada"], t0)), None);
        }
        limiter.succeeded(&["ip", "ada"]);
        for _ in 0..FREE_FAILURES + 1 {
            assert_eq!(wait(limiter.attempt(&["ip", "ada"], t0)), None);
        }
        assert!(wait(limiter.attempt(&["ip", "ada"], t0)).is_some());
    }

    #[test]
    fn a_name_no_account_can_have_takes_little_room() {
        assert_eq!(user_key("Ada"), "user:ada");
        let longest = "x".repeat(32);
        assert_ne!(user_key(&longest), user_key(&"x".repeat(5000)));
        assert!(user_key(&"x".repeat(5000)).len() < 50);
    }
}
