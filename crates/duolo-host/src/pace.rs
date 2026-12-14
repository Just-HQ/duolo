//! When the snapshot loop looks again (docs/performance.md).
//!
//! A round takes in what changed, rebuilds every task's snapshot and hands it to the UI, phones and plugins: a few
//! milliseconds under the engine's lock. It runs when something says it may have changed
//! (`duolo_engine::Engine::changes`), at most every [`MIN_GAP`], so an agent writing is shown as quickly as before.
//! Without a raise it still runs now and then, for what is due by the clock (a retry, a change count, a reminder
//! settling in a plugin): often right after a change, then less and less often the longer nothing changes. In between,
//! [`PEEK_EVERY`] it looks at what other processes change (`duolo_engine::Engine::outside_stamp`), which costs a few
//! `stat`s.

use std::time::{Duration, Instant};

/// Rounds are at least this far apart: a burst of output is one snapshot, at most four a second.
pub(crate) const MIN_GAP: Duration = Duration::from_millis(250);
/// After a change, rounds stay [`MIN_GAP`] apart this long: an agent's status settles by the clock after its last
/// output (quiet for 1.5 s, then stable for 1.5 s), and nothing raises then.
const DENSE_FOR: Duration = Duration::from_secs(4);
/// Then the wait is this part of the time since the change: a plugin settling a reminder over 8 s gets it within about
/// 2 s, and an idle host looks every [`IDLE_MAX`].
const QUIET_SHARE: u32 = 4;
/// The longest wait while someone looks: the window is open or a phone is connected.
pub(crate) const IDLE_MAX: Duration = Duration::from_secs(5);
/// The longest wait otherwise.
pub(crate) const HIDDEN_MAX: Duration = Duration::from_secs(20);
/// How often to look at what other processes change between rounds.
pub(crate) const PEEK_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy)]
pub(crate) struct Pace {
    round: Instant,
    change: Instant,
}

impl Pace {
    pub(crate) fn new(now: Instant) -> Self {
        Self { round: now, change: now }
    }

    /// A round ran at `now`. `changed`: it found something new, or something is due by the clock
    /// (`Engine::busy`). `output` is how long ago an agent last wrote (`Engine::output_quiet_for`): that counts as
    /// a change, since its status may change by the clock after, with nothing to raise.
    pub(crate) fn ran(&mut self, now: Instant, changed: bool, output: Option<Duration>) {
        self.round = now;
        if changed {
            self.change = now;
        }
        if let Some(wrote) = output.and_then(|quiet| now.checked_sub(quiet)) {
            self.change = self.change.max(wrote);
        }
    }

    /// When the next round is due without a raise, waiting at most `max`.
    pub(crate) fn next(&self, max: Duration) -> Instant {
        let quiet = self.round.saturating_duration_since(self.change);
        let wait = if quiet < DENSE_FOR { MIN_GAP } else { (quiet / QUIET_SHARE).clamp(MIN_GAP, max.max(MIN_GAP)) };
        self.round + wait
    }

    /// The earliest a raise may start the next round.
    pub(crate) fn earliest(&self) -> Instant {
        self.round + MIN_GAP
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rounds from `start` without raises or changes, up to `until`.
    fn rounds(mut pace: Pace, max: Duration, until: Duration) -> Vec<Duration> {
        let start = pace.change;
        let mut at = Vec::new();
        loop {
            let next = pace.next(max);
            if next - start > until {
                return at;
            }
            pace.ran(next, false, None);
            at.push(next - start);
        }
    }

    #[test]
    fn rounds_stay_close_after_a_change_then_spread_out() {
        let start = Instant::now();
        let all = rounds(Pace::new(start), IDLE_MAX, Duration::from_secs(120));
        let dense = all.iter().take_while(|at| **at <= DENSE_FOR).count();
        assert_eq!(dense, 16, "every quarter second for the first four seconds");
        let gaps: Vec<_> = all.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.windows(2).all(|w| w[1] >= w[0]), "never closer together again: {gaps:?}");
        assert_eq!(*gaps.last().unwrap(), IDLE_MAX);
        // A plugin settling a reminder 8 s after the change sees a round soon after.
        let after = all.iter().find(|at| **at >= Duration::from_secs(8)).unwrap();
        assert!(*after <= Duration::from_secs(10), "{after:?}");
        assert!(all.len() < 50, "a couple of minutes idle costs few rounds: {}", all.len());
    }

    #[test]
    fn hidden_waits_longer_and_a_change_starts_over() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let hidden = rounds(pace, HIDDEN_MAX, Duration::from_secs(600));
        let gaps: Vec<_> = hidden.windows(2).map(|w| w[1] - w[0]).collect();
        assert_eq!(*gaps.last().unwrap(), HIDDEN_MAX);
        pace.ran(start + Duration::from_secs(600), true, None);
        assert_eq!(pace.next(HIDDEN_MAX), start + Duration::from_secs(600) + MIN_GAP);
        assert_eq!(pace.earliest(), start + Duration::from_secs(600) + MIN_GAP);
    }

    #[test]
    fn an_agent_writing_counts_as_a_change() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let now = start + Duration::from_secs(60);
        pace.ran(now, false, Some(Duration::from_secs(1)));
        assert_eq!(pace.next(IDLE_MAX), now + MIN_GAP, "it wrote a second ago: its status may still settle");
        let later = now + Duration::from_secs(60);
        pace.ran(later, false, Some(Duration::from_secs(61)));
        assert_eq!(pace.next(IDLE_MAX), later + IDLE_MAX, "quiet for a minute");
    }
}
