//! The live status file shared by the desktop and CLI.
use crate::events::now_millis;
use anyhow::Result;
use duolo_core::{wire::TaskState, Paths, TaskId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::time::{Duration, Instant};

/// The live file this old means the desktop isn't open: only where the desktop can't hold [`Paths::live_lock`] (a file
/// system without locks), and for desktops from before it, which wrote it every [`LIVE_EVERY_MS`].
const LIVE_STALE_MS: u64 = 10_000;
/// How often the file is written again although nothing changed, where the desktop can't hold the lock.
pub const LIVE_EVERY_MS: u64 = 2_000;

/// 桌面应用写下的一个任务的实时状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveTask {
    pub state: TaskState,
    /// 正在审阅。
    #[serde(default)]
    pub reviewing: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LiveFile {
    /// Unix 毫秒。
    at: u64,
    tasks: BTreeMap<u64, LiveTask>,
}

/// Writes each task's live state.
pub fn write_live(paths: &Paths, tasks: impl IntoIterator<Item = (TaskId, LiveTask)>) -> Result<()> {
    write_file(paths, tasks.into_iter().map(|(id, live)| (id.0, live)).collect())
}

fn write_file(paths: &Paths, tasks: BTreeMap<u64, LiveTask>) -> Result<()> {
    let file = LiveFile { at: now_millis(), tasks };
    let path = paths.live_file();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&file)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// What the desktop app (or `duolo serve`) keeps while it runs: [`Paths::live_lock`], which tells the command line
/// it is open, and the states it last wrote, so the file is written only when they change rather than every couple of
/// seconds as a heartbeat.
#[derive(Debug)]
pub struct LiveWriter {
    /// None where the file system has no locks (or another process holds it): then the file is the heartbeat.
    lock: Option<File>,
    last: Option<BTreeMap<u64, LiveTask>>,
    written_at: Option<Instant>,
}

impl LiveWriter {
    pub fn open(paths: &Paths) -> Self {
        Self { lock: take_lock(paths), last: None, written_at: None }
    }

    /// Writes the states when they changed since the last write (or the heartbeat is due, see [`LiveWriter::due_in`]).
    /// Without the lock it tries to take it again first: right after a restart (an update) the old process may hold it
    /// for a moment still.
    pub fn write(&mut self, paths: &Paths, tasks: impl IntoIterator<Item = (TaskId, LiveTask)>) -> Result<()> {
        if self.lock.is_none() {
            self.lock = take_lock(paths);
        }
        let tasks: BTreeMap<u64, LiveTask> = tasks.into_iter().map(|(id, live)| (id.0, live)).collect();
        if self.last.as_ref() == Some(&tasks) && self.due_in().is_none_or(|due| !due.is_zero()) {
            return Ok(());
        }
        write_file(paths, tasks.clone())?;
        self.last = Some(tasks);
        self.written_at = Some(Instant::now());
        Ok(())
    }

    /// How soon the file must be written again though nothing changed: only without the lock, where its time is
    /// how the command line tells the desktop is open.
    pub fn due_in(&self) -> Option<Duration> {
        if self.lock.is_some() {
            return None;
        }
        let every = Duration::from_millis(LIVE_EVERY_MS);
        Some(self.written_at.map_or(Duration::ZERO, |at| every.saturating_sub(at.elapsed())))
    }
}

fn take_lock(paths: &Paths) -> Option<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(paths.live_lock()).ok()?;
    file.try_lock().is_ok().then_some(file)
}

/// The live states the desktop wrote; None when it isn't open (nobody holds the lock and the file is old, or there is
/// no file).
pub fn read_live(paths: &Paths) -> Option<BTreeMap<TaskId, LiveTask>> {
    let file: LiveFile = serde_json::from_slice(&std::fs::read(paths.live_file()).ok()?).ok()?;
    if now_millis().saturating_sub(file.at) > LIVE_STALE_MS && !desktop_open(paths) {
        return None;
    }
    Some(file.tasks.into_iter().map(|(id, live)| (TaskId(id), live)).collect())
}

/// Someone holds [`Paths::live_lock`]. The system lets go of it when the holder exits, however it exits.
fn desktop_open(paths: &Paths) -> bool {
    let Ok(file) = File::open(paths.live_lock()) else { return false };
    matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_states_are_read_only_while_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path());
        assert!(read_live(&paths).is_none());
        let live = LiveTask { state: TaskState::Writing, reviewing: false };
        write_live(&paths, [(TaskId(3), live)]).unwrap();
        assert_eq!(read_live(&paths).unwrap()[&TaskId(3)], live);
        let old = serde_json::json!({"at": 1, "tasks": {}});
        std::fs::write(paths.live_file(), old.to_string()).unwrap();
        assert!(read_live(&paths).is_none(), "stale desktop heartbeat");
    }

    #[test]
    fn a_running_desktop_writes_only_changes_and_is_open_while_it_holds_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path());
        let mut writer = LiveWriter::open(&paths);
        assert_eq!(writer.due_in(), None, "this file system has locks");
        let writing = LiveTask { state: TaskState::Writing, reviewing: false };
        writer.write(&paths, [(TaskId(3), writing)]).unwrap();
        // Written long ago: still open, since the lock is held.
        let old = serde_json::json!({"at": 1, "tasks": {"3": {"state": "writing"}}});
        std::fs::write(paths.live_file(), old.to_string()).unwrap();
        assert_eq!(read_live(&paths).unwrap()[&TaskId(3)], writing);
        writer.write(&paths, [(TaskId(3), writing)]).unwrap();
        assert!(std::fs::read_to_string(paths.live_file()).unwrap().contains(r#""at":1,"#), "the same states again");
        let written = LiveTask { state: TaskState::Written, reviewing: false };
        writer.write(&paths, [(TaskId(3), written)]).unwrap();
        assert_eq!(read_live(&paths).unwrap()[&TaskId(3)], written);
        std::fs::write(paths.live_file(), old.to_string()).unwrap();
        drop(writer);
        assert!(read_live(&paths).is_none(), "closed: the lock is gone and the file is old");
    }

    #[test]
    fn a_restarted_desktop_takes_the_lock_once_the_old_one_lets_go() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path());
        let old = LiveWriter::open(&paths);
        let mut new = LiveWriter::open(&paths);
        assert!(new.due_in().is_some(), "still held by the process being replaced: a heartbeat meanwhile");
        drop(old);
        let idle = LiveTask { state: TaskState::Written, reviewing: false };
        new.write(&paths, [(TaskId(1), idle)]).unwrap();
        assert_eq!(new.due_in(), None, "taken at the next write");
    }
}
