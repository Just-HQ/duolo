//! Each task's change count. In a big repository it takes seconds, so it runs in the background and callers (who
//! hold the engine's lock) only take the latest result.
//!
//! A count starts several git processes, so a task is counted only as often as its count is likely to change: every
//! ten seconds while its agent writes or the user looks at it, then less and less often while the count stays the
//! same. What git does there (a commit, a checkout, staging, the base branch moving) shows in [`duolo_git::refs_stamp`]
//! without starting git and is counted within seconds, as is an agent's turn ending ([`Diffs::touch`]).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use duolo_core::TaskId;
use duolo_git::{DiffStat, RefsStamp};

/// The shortest wait between two counts of a task, when something it depends on changed ([`Slot::stale`]).
const GAP: Duration = Duration::from_secs(3);
/// Otherwise the wait starts at this...
/// Slow repositories are counted less often: the wait is at least this many times the last count's duration.
const REST_FACTOR: u32 = 5;
const REFRESH: Duration = Duration::from_secs(10);
/// ...and each count that comes out the same doubles it, up to this while the task is [`Need::Live`]...
const LIVE_MAX: Duration = Duration::from_secs(30);
/// ...and up to this otherwise.
const IDLE_MAX: Duration = Duration::from_secs(300);
/// How often to look at the refs for something git did.
const STAMP_EVERY: Duration = Duration::from_secs(1);

/// How fresh a caller needs the count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    /// Nothing Duolo knows of is changing the task's files.
    Idle,
    /// Its agent is writing, or the user is looking at it.
    Live,
}

#[derive(Debug, Default)]
struct Slot {
    /// The base branch it counts against.
    base: String,
    /// Goes up each time the base changes: a count started before is dropped, even if the base changed back.
    epoch: u64,
    stat: Option<DiffStat>,
    /// When the last count finished; `None` before the first.
    done: Option<Instant>,
    took: Duration,
    running: bool,
    /// Counts in a row that came out the same as the one before.
    unchanged: u32,
    /// The refs at the last look, and when that was.
    stamp: Option<RefsStamp>,
    stamp_at: Option<Instant>,
    /// The commit counted from, while the refs stay as they were when it was found.
    origin: Option<(RefsStamp, String)>,
    /// Something the count depends on changed since the last count started: count again as soon as the wait allows.
    stale: bool,
}

impl Slot {
    fn due(&self, need: Need) -> bool {
        let Some(done) = self.done else { return true };
        let gap = GAP.max(self.took * REST_FACTOR);
        let max = match need {
            Need::Live => LIVE_MAX,
            Need::Idle => IDLE_MAX,
        };
        let wait = REFRESH.saturating_mul(2u32.saturating_pow(self.unchanged)).min(max).max(gap);
        let elapsed = done.elapsed();
        elapsed >= gap && (self.stale || elapsed >= wait)
    }
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Diffs(Arc<Mutex<HashMap<TaskId, Slot>>>);

impl Diffs {
    fn lock(&self) -> MutexGuard<'_, HashMap<TaskId, Slot>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The latest count; when it is due, a new one starts in the background.
    pub(crate) fn get(&self, id: TaskId, worktree: &Path, base: &str, need: Need) -> Option<DiffStat> {
        let mut slots = self.lock();
        let slot = slots.entry(id).or_default();
        if slot.base != base {
            // The base changed: a count against the old one still running doesn't count.
            *slot = Slot { base: base.to_string(), epoch: slot.epoch + 1, ..Slot::default() };
        }
        if slot.running {
            return slot.stat;
        }
        if slot.stamp_at.is_none_or(|at| at.elapsed() >= STAMP_EVERY) {
            let stamp = duolo_git::refs_stamp(worktree, base);
            slot.stale |= slot.stamp_at.is_some() && stamp != slot.stamp;
            slot.stamp = stamp;
            slot.stamp_at = Some(Instant::now());
        }
        if slot.due(need) {
            slot.running = true;
            slot.stale = false;
            let stamp = slot.stamp.clone();
            let origin =
                slot.origin.as_ref().filter(|(at, _)| Some(at) == stamp.as_ref()).map(|(_, from)| from.clone());
            let (diffs, worktree, base, epoch) = (self.clone(), worktree.to_path_buf(), base.to_string(), slot.epoch);
            thread::spawn(move || {
                let started = Instant::now();
                let from = origin.unwrap_or_else(|| duolo_git::diff_origin(&worktree, &base));
                let stat = duolo_git::diff_stat_from(&worktree, &from).ok();
                // The task may have closed meanwhile, or its base changed: then this count is not kept.
                if let Some(slot) = diffs.lock().get_mut(&id).filter(|slot| slot.epoch == epoch) {
                    slot.unchanged = if slot.done.is_some() && slot.stat == stat { slot.unchanged + 1 } else { 0 };
                    slot.stat = stat;
                    slot.done = Some(Instant::now());
                    slot.took = started.elapsed();
                    slot.running = false;
                    slot.origin = stamp.map(|stamp| (stamp, from));
                }
            });
        }
        slot.stat
    }

    /// The task's files may have just changed (its agent finished a turn): count again soon.
    pub(crate) fn touch(&self, id: TaskId) {
        if let Some(slot) = self.lock().get_mut(&id) {
            slot.stale = true;
        }
    }

    /// The first count hasn't finished yet.
    pub(crate) fn pending(&self, id: TaskId) -> bool {
        self.lock().get(&id).is_some_and(|slot| slot.done.is_none() && slot.running)
    }

    pub(crate) fn remove(&self, id: TaskId) {
        self.lock().remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(ago: Duration, unchanged: u32) -> Slot {
        Slot { done: Some(Instant::now() - ago), unchanged, ..Slot::default() }
    }

    #[test]
    fn unchanged_counts_wait_longer_up_to_a_limit() {
        assert!(Slot::default().due(Need::Idle), "never counted");
        assert!(!counted(Duration::from_secs(9), 0).due(Need::Live));
        assert!(counted(Duration::from_secs(10), 0).due(Need::Idle));
        // Two unchanged counts in a row: 40 seconds, but no more than 30 while live.
        assert!(!counted(Duration::from_secs(29), 2).due(Need::Live));
        assert!(counted(Duration::from_secs(30), 2).due(Need::Live));
        assert!(!counted(Duration::from_secs(39), 2).due(Need::Idle));
        // Many: five minutes when idle.
        assert!(!counted(Duration::from_secs(299), 40).due(Need::Idle));
        assert!(counted(Duration::from_secs(300), 40).due(Need::Idle));
    }

    #[test]
    fn a_change_counts_once_the_shortest_wait_is_over() {
        let stale = |ago| Slot { stale: true, ..counted(ago, 40) };
        assert!(!stale(Duration::from_secs(1)).due(Need::Idle));
        assert!(stale(Duration::from_secs(3)).due(Need::Idle));
        // A slow repository rests longer, changed or not.
        let slow = Slot { took: Duration::from_secs(2), ..stale(Duration::from_secs(9)) };
        assert!(!slow.due(Need::Live));
    }
}
