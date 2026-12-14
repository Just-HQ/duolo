//! The engine's lock, timed: nothing slow belongs inside it (git, waiting for a process, the network; see AGENTS.md),
//! since every key press, phone command and snapshot waits for it. A hold longer than [`SLOW_HOLD`] is logged with
//! where it was taken, to find what froze the UI.

use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::Engine;

/// Holds longer than this are logged.
pub const SLOW_HOLD: Duration = Duration::from_secs(1);

/// The engine, locked; see [`lock`].
#[derive(Debug)]
pub struct Held<'a> {
    guard: MutexGuard<'a, Engine>,
    since: Instant,
    at: &'static Location<'static>,
}

/// Locks the engine, a poisoned lock included (a panic elsewhere leaves the state as it was saved).
#[track_caller]
pub fn lock(engine: &Mutex<Engine>) -> Held<'_> {
    let at = Location::caller();
    let guard = engine.lock().unwrap_or_else(|p| p.into_inner());
    Held { guard, since: Instant::now(), at }
}

impl Deref for Held<'_> {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        &self.guard
    }
}

impl DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut Engine {
        &mut self.guard
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let held = self.since.elapsed();
        if held > SLOW_HOLD {
            eprintln!("engine: held for {held:?}, taken at {}:{}", self.at.file(), self.at.line());
        }
    }
}
