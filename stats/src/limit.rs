//! When a request may be sent, and what to do with its answer. Time is passed in, so that all of
//! this can be tested without waiting.

use std::collections::VecDeque;

/// Riot allows 20 requests per second and 100 per two minutes. The numbers and times here are a
/// little stricter, because Riot measures when a request arrives, not when it leaves.
const WINDOWS: [(usize, u64); 2] = [(18, 1_100), (97, 121_000)];

/// The requests sent to one routing value, such as `euw1` or `europe`.
#[derive(Default)]
pub struct Limiter {
    sent: VecDeque<u64>,
}

impl Limiter {
    /// Milliseconds to wait before the next request may be sent. Zero means now.
    pub fn wait(&mut self, now: u64) -> u64 {
        let longest = WINDOWS[1].1;
        while self.sent.front().is_some_and(|&at| at + longest <= now) {
            self.sent.pop_front();
        }
        WINDOWS
            .iter()
            .map(|&(most, span)| match self.sent.len().checked_sub(most) {
                Some(oldest) => (self.sent[oldest] + span).saturating_sub(now),
                None => 0,
            })
            .max()
            .unwrap_or(0)
    }

    pub fn sent(&mut self, now: u64) {
        self.sent.push_back(now);
    }
}

/// How often one request is tried when Riot or the connection fails.
pub const TRIES: u32 = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Use,
    /// The key is wrong or has expired, so no request will work.
    Refused,
    /// Sent too much. Waiting this many milliseconds does not count as a failed try.
    Slow(u64),
    Again(u64),
    /// Nothing more to be had from this request.
    GiveUp,
}

/// `status` is `None` when there was no answer at all. `failed` counts the earlier failures.
pub fn next(status: Option<u32>, retry_after: Option<u32>, failed: u32) -> Next {
    match status {
        Some(200) => Next::Use,
        Some(401 | 403) => Next::Refused,
        Some(429) => Next::Slow(u64::from(retry_after.unwrap_or(10).max(1)) * 1000),
        None | Some(500..) if failed + 1 < TRIES => Next::Again(2000 << failed),
        _ => Next::GiveUp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(limiter: &mut Limiter, now: &mut u64) {
        *now += limiter.wait(*now);
        assert_eq!(limiter.wait(*now), 0);
        limiter.sent(*now);
    }

    #[test]
    fn keeps_both_windows() {
        let mut limiter = Limiter::default();
        let mut now = 5_000;
        let mut times = Vec::new();
        for _ in 0..500 {
            send(&mut limiter, &mut now);
            times.push(now);
        }
        for (most, span) in [(20, 1_000), (100, 120_000)] {
            for pair in times.windows(most + 1) {
                assert!(pair[most] - pair[0] > span);
            }
        }
        // The limits are used, not just obeyed: 97 requests every 121 seconds.
        assert_eq!(times[97] - times[0], 121_000);
        assert_eq!(times[18] - times[0], 1_100);
    }

    #[test]
    fn a_pause_frees_the_window() {
        let mut limiter = Limiter::default();
        for _ in 0..18 {
            limiter.sent(0);
        }
        assert_eq!(limiter.wait(0), 1_100);
        assert_eq!(limiter.wait(600), 500);
        assert_eq!(limiter.wait(1_100), 0);
        assert_eq!(limiter.wait(200_000), 0);
        assert!(limiter.sent.is_empty());
    }

    #[test]
    fn decides_about_answers() {
        assert_eq!(next(Some(200), None, 0), Next::Use);
        assert_eq!(next(Some(401), None, 0), Next::Refused);
        assert_eq!(next(Some(403), None, 0), Next::Refused);
        assert_eq!(next(Some(429), Some(7), 9), Next::Slow(7_000));
        assert_eq!(next(Some(429), None, 0), Next::Slow(10_000));
        assert_eq!(next(Some(503), None, 0), Next::Again(2_000));
        assert_eq!(next(None, None, 3), Next::Again(16_000));
        assert_eq!(next(None, None, 4), Next::GiveUp);
        assert_eq!(next(Some(500), None, 4), Next::GiveUp);
        assert_eq!(next(Some(404), None, 0), Next::GiveUp);
        assert_eq!(next(Some(302), None, 0), Next::GiveUp);
    }
}
