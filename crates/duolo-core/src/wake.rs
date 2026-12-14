//! Waking a background loop when something it shows may have changed, instead of having it look on a fixed beat
//! (docs/performance.md).
//!
//! Whoever changes something calls [`Signal::raise`] (an agent's output, a saved state, a command); the loop sleeps in
//! [`Signal::wait`] until then, or until its own fallback time. Raises that come while the loop works are kept for its
//! next wait, and many in a row cost one wake: an agent writing raises on every bit of output.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

#[derive(Debug, Default)]
pub struct Signal {
    raised: Mutex<bool>,
    ready: Condvar,
    /// Raised and not waited for yet: the raises after the first skip the lock.
    pending: AtomicBool,
}

impl Signal {
    pub fn new() -> Self {
        Self::default()
    }

    /// Something changed: the loop waiting (or the next wait) returns.
    pub fn raise(&self) {
        if self.pending.swap(true, Ordering::AcqRel) {
            return;
        }
        *self.raised.lock().unwrap_or_else(|p| p.into_inner()) = true;
        self.ready.notify_all();
    }

    /// Waits until raised or `timeout` passes; true when raised. A raise since the last wait returns at once.
    pub fn wait(&self, timeout: Duration) -> bool {
        let raised = self.raised.lock().unwrap_or_else(|p| p.into_inner());
        let (mut raised, _) =
            self.ready.wait_timeout_while(raised, timeout, |raised| !*raised).unwrap_or_else(|p| p.into_inner());
        // Under the lock, before taking the flag: a raise that skipped the lock was preceded by one that will set it.
        self.pending.store(false, Ordering::Release);
        std::mem::take(&mut *raised)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn a_raise_ends_the_wait() {
        let signal = Arc::new(Signal::new());
        let raiser = Arc::clone(&signal);
        let started = Instant::now();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            raiser.raise();
        });
        assert!(signal.wait(Duration::from_secs(10)));
        assert!(started.elapsed() < Duration::from_secs(5));
        thread.join().unwrap();
    }

    #[test]
    fn raises_are_kept_for_the_next_wait_and_counted_once() {
        let signal = Signal::new();
        signal.raise();
        signal.raise();
        assert!(signal.wait(Duration::ZERO));
        assert!(!signal.wait(Duration::from_millis(10)), "both raises were taken by one wait");
        signal.raise();
        assert!(signal.wait(Duration::ZERO), "raises after a wait count again");
    }
}
