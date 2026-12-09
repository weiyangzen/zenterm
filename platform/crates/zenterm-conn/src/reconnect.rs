//! Bounded exponential-backoff reconnect policy (`V15` §2.2).
use std::time::Duration;

/// Reconnect schedule: `1s -> 2s -> 4s -> 8s -> 15s` with bounded jitter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub initial: Duration,
    pub max: Duration,
    pub max_attempts: Option<u32>,
    attempt: u32,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(15),
            max_attempts: None,
            attempt: 0,
        }
    }
}

impl ReconnectPolicy {
    pub fn attempt(&self) -> u32 {
        self.attempt
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    /// Compute the next backoff delay (advancing internal attempt counter), or `None`
    /// if `max_attempts` has been exhausted.
    pub fn next_delay(&mut self) -> Option<Duration> {
        if let Some(limit) = self.max_attempts
            && self.attempt >= limit
        {
            return None;
        }
        let shift = self.attempt.min(4);
        let base_ms = self
            .initial
            .as_millis()
            .saturating_mul(1u128 << shift)
            .min(self.max.as_millis());
        self.attempt = self.attempt.saturating_add(1);
        // Deterministic small jitter (+/- ~10%) derived from attempt count so reconnect
        // storms desynchronize without pulling an extra RNG dependency.
        let jitter_pct: u128 = match self.attempt % 5 {
            1 => 95,
            2 => 105,
            3 => 90,
            4 => 110,
            _ => 100,
        };
        let ms = ((base_ms * jitter_pct) / 100).min(self.max.as_millis());
        Some(Duration::from_millis(u64::try_from(ms).unwrap_or(15_000)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_bounded_and_resets() {
        let mut p = ReconnectPolicy::default();
        let delays: Vec<u64> = (0..6)
            .map(|_| p.next_delay().unwrap().as_millis() as u64)
            .collect();
        assert!(delays[0] <= 1100 && delays[0] >= 900);
        assert!(delays[4] <= 15_000);
        assert!(delays[5] <= 15_000);
        p.reset();
        assert_eq!(p.attempt(), 0);
    }
}
