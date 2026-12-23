// Integration tests for the HTTP layer: rate limiter, client-IP resolution,
// and the auth gate. These exercise the real `RateLimiter` and the real
// `client_ip` logic — no mocks.

use mcp_todolist::auth::RateLimiter;
use std::time::Duration;

#[test]
fn rate_limiter_blocks_after_limit() {
    let limiter = RateLimiter::new(3);
    assert!(!limiter.is_blocked("1.2.3.4"));
    for _ in 0..3 {
        limiter.record_failure("1.2.3.4");
    }
    assert!(limiter.is_blocked("1.2.3.4"));
    // A different IP is unaffected.
    assert!(!limiter.is_blocked("5.6.7.8"));
}

#[test]
fn rate_limiter_success_resets_counter() {
    let limiter = RateLimiter::new(2);
    limiter.record_failure("1.2.3.4");
    limiter.record_failure("1.2.3.4");
    assert!(limiter.is_blocked("1.2.3.4"));
    limiter.record_success("1.2.3.4");
    assert!(!limiter.is_blocked("1.2.3.4"));
}

#[test]
fn rate_limiter_window_expires() {
    // A 1-failure limit with a short window: after the window the block lifts.
    let limiter = RateLimiter::with_window(1, Duration::from_millis(50));
    limiter.record_failure("1.2.3.4");
    assert!(limiter.is_blocked("1.2.3.4"));
    std::thread::sleep(Duration::from_millis(80));
    assert!(!limiter.is_blocked("1.2.3.4"));
}

#[test]
fn rate_limiter_counts_per_ip() {
    let limiter = RateLimiter::new(2);
    limiter.record_failure("a");
    limiter.record_failure("b");
    limiter.record_failure("b");
    assert!(!limiter.is_blocked("a"));
    assert!(limiter.is_blocked("b"));
}
