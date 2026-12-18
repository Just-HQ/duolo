//! 会话存在数据库里的 Agent：用它自己的命令列出会话（插件的 `[session_list]`），认出这次的会话编号。
//! 公开的命令比直接读它的数据库稳：数据库是它内部的东西，升级就可能变。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use duolo_core::process::{output_within, OneShot, Prompted};
use serde_json::Value;

use super::{is_session_id, Sessions};
use crate::manifest::SessionListSpec;

/// 还没认出来时多久问一次；认出来以后（用户可能新开了会话）多久问一次。
const UNTIL_FOUND: Duration = Duration::from_secs(3);
const AFTER_FOUND: Duration = Duration::from_secs(15);
const TIMEOUT: Duration = Duration::from_secs(10);

/// What the asking thread shares with its [`super::Watch`]: the other sessions' ids, and the id it recognised.
type Shared = (Arc<Mutex<Vec<String>>>, Arc<Mutex<Option<String>>>);

/// Asks in the background until `stop`. The id it recognises goes into `session`, and `pace` raises its owner's
/// changes then.
pub(crate) fn run(
    command: OneShot,
    spec: SessionListSpec,
    worktree: PathBuf,
    known: Sessions,
    (others, session): Shared,
    stop: Arc<AtomicBool>,
    pace: &super::Pace,
) {
    let started = now_ms().saturating_sub(2_000);
    let dirs = [Some(worktree.clone()), worktree.canonicalize().ok()];
    while !stop.load(Ordering::Relaxed) {
        // With the agent's own variables: the list is of the sessions it keeps where they point.
        let mut cmd = match Prompted::new(&command, None) {
            Some(cmd) => cmd,
            None => return,
        };
        cmd.in_dir(&worktree);
        let listed = output_within(cmd, TIMEOUT).ok().filter(|(status, _)| status.success()).map(|(_, out)| out);
        let others = others.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let found = listed.as_deref().and_then(|out| pick(out, &spec, &dirs, started, known.own.as_deref(), &others));
        let wait = if found.is_some() { AFTER_FOUND } else { UNTIL_FOUND };
        if found.is_some() {
            let mut known = session.lock().unwrap_or_else(|p| p.into_inner());
            if *known != found {
                *known = found;
                // Its owner keeps the id for resuming: told now, not at its next look.
                pace.raise();
            }
        }
        // Dropping the Watch wakes this thread (`Pace::wake`), so it stops at once; a wake for no reason waits again.
        let until = std::time::Instant::now() + wait;
        while !stop.load(Ordering::Relaxed) {
            let left = until.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            thread::park_timeout(left);
        }
    }
}

pub(crate) fn list_history(
    command: &OneShot,
    spec: &SessionListSpec,
    cwd: &Path,
) -> anyhow::Result<Vec<super::HistoricalSession>> {
    let real = cwd.canonicalize().ok();
    let here =
        |dir: &Path| [Some(cwd), real.as_deref()].into_iter().flatten().any(|d| duolo_core::paths::same_folder(d, dir));
    Ok(list_history_all(command, spec, cwd)?.into_iter().filter(|(dir, _)| here(dir)).map(|(_, row)| row).collect())
}

/// What its command lists when run in `cwd`, with the folder each session works in.
pub(crate) fn list_history_all(
    command: &OneShot,
    spec: &SessionListSpec,
    cwd: &Path,
) -> anyhow::Result<Vec<(PathBuf, super::HistoricalSession)>> {
    let mut cmd = Prompted::new(command, None).ok_or(duolo_core::UserError::HistoryUnavailable)?;
    cmd.in_dir(cwd);
    let (status, output) = output_within(cmd, TIMEOUT).map_err(|_| duolo_core::UserError::HistoryUnavailable)?;
    anyhow::ensure!(status.success(), duolo_core::UserError::HistoryUnavailable);
    parse_history(&output, spec)
}

fn parse_history(output: &str, spec: &SessionListSpec) -> anyhow::Result<Vec<(PathBuf, super::HistoricalSession)>> {
    let items: Vec<Value> = serde_json::from_str(output).map_err(|_| duolo_core::UserError::HistoryUnavailable)?;
    Ok(items
        .iter()
        .filter_map(|item| {
            let dir = item[&spec.directory].as_str().filter(|d| !d.is_empty())?;
            let id = item[&spec.id].as_str()?;
            if !is_session_id(id)
                || item["parentID"].is_string()
                || item["parent_session_id"].is_string()
                || !item["archived_at"].is_null()
            {
                return None;
            }
            let title = ["title", "name", "description", "task", "summary", "prompt"]
                .iter()
                .find_map(|key| item[key].as_str().filter(|s| !s.trim().is_empty()));
            let time = ["updated", "updatedAt", "updated_at", &spec.created]
                .into_iter()
                .find_map(|key| created_ms(&item[key]))
                .unwrap_or_default();
            let mut row = super::HistoricalSession::new(id, title, time / 1000);
            if let Some(created) = created_ms(&item[&spec.created]) {
                row.created = created / 1000;
            }
            Some((PathBuf::from(dir), row))
        })
        .collect())
}

/// 在这个目录里、这次启动之后建的（或者正在恢复的那个）、不是别的 Agent 的会话里，最新的一个。
fn pick(
    listing: &str,
    spec: &SessionListSpec,
    dirs: &[Option<PathBuf>],
    since_ms: u64,
    own: Option<&str>,
    others: &[String],
) -> Option<String> {
    let items: Vec<Value> = serde_json::from_str(listing).ok()?;
    items
        .iter()
        .filter_map(|item| {
            let id = item[&spec.id].as_str()?;
            let dir = Path::new(item[&spec.directory].as_str()?);
            let created = created_ms(&item[&spec.created]).unwrap_or(0);
            let here = dirs.iter().flatten().any(|d| d == dir);
            let ours = Some(id) == own || created >= since_ms;
            (here && ours && is_session_id(id) && !others.iter().any(|o| o == id)).then(|| (created, id.to_string()))
        })
        .max_by_key(|(created, _)| *created)
        .map(|(_, id)| id)
}

/// Unix milliseconds, or an RFC 3339 time (`2026-12-06T16:34:59.126Z`, Cline).
fn created_ms(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let time = chrono::DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
        u64::try_from(time.timestamp_millis()).ok()
    })
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SessionListSpec {
        SessionListSpec {
            history_args: None,
            args: Vec::new(),
            id: "id".into(),
            directory: "directory".into(),
            created: "created".into(),
            database: None,
        }
    }

    #[test]
    fn picks_this_folders_new_session() {
        let listing = r#"[
            {"id": "ses_old", "directory": "/w/1-x", "created": 100},
            {"id": "ses_other_task", "directory": "/w/2-y", "created": 5000},
            {"id": "ses_new", "directory": "/w/1-x", "created": 3000},
            {"id": "ses_newest_but_taken", "directory": "/w/1-x", "created": 4000}
        ]"#;
        let dirs = [Some(PathBuf::from("/w/1-x")), None];
        let taken = vec!["ses_newest_but_taken".to_string()];
        assert_eq!(pick(listing, &spec(), &dirs, 1000, None, &taken).as_deref(), Some("ses_new"));
        // 恢复的那个是很早以前建的，也认。
        assert_eq!(pick(listing, &spec(), &dirs, 10_000, Some("ses_old"), &[]).as_deref(), Some("ses_old"));
        assert_eq!(pick(listing, &spec(), &dirs, 10_000, None, &[]), None, "这次启动之后还没建");
        assert_eq!(pick("not json", &spec(), &dirs, 0, None, &[]), None);
    }

    #[test]
    fn history_uses_declared_fields_and_rejects_other_folders_and_options() {
        let spec =
            SessionListSpec { id: "sessionId".into(), directory: "cwd".into(), created: "startedAt".into(), ..spec() };
        let history = r#"[
            {"sessionId":"a","cwd":"/shop","startedAt":"2026-12-06T16:34:59.126Z","title":"Billing"},
            {"sessionId":"-q","cwd":"/shop"},
            {"sessionId":"b","cwd":"/shop/other"},
            {"sessionId":"c","cwd":"/shop","parent_session_id":"a"}
        ]"#;
        let rows = parse_history(history, &spec).unwrap();
        let ids: Vec<_> = rows.iter().map(|(dir, row)| (dir.to_str().unwrap(), row.id.as_str())).collect();
        assert_eq!(ids, [("/shop", "a"), ("/shop/other", "b")]);
        assert_eq!(rows[0].1.title, "Billing");
        // Untitled is not empty: a command's listing doesn't say whether anything was said.
        assert_eq!((rows[1].1.title.as_str(), rows[1].1.empty), ("b", false));
        assert_eq!((rows[0].1.updated, rows[0].1.created), (1_796_574_899, 1_796_574_899));
        assert!(parse_history("invalid", &spec).is_err());
    }

    #[test]
    fn creation_time_can_be_rfc3339() {
        let listing = r#"[
            {"id": "1796574899125_kzg6r", "directory": "/w/1-x", "created": "2026-12-06T16:34:59.126Z"},
            {"id": "1796574823349_gba3s", "directory": "/w/1-x", "created": "2026-12-06T16:33:43.350Z"}
        ]"#;
        let dirs = [Some(PathBuf::from("/w/1-x")), None];
        assert_eq!(pick(listing, &spec(), &dirs, 1_796_574_890_000, None, &[]).as_deref(), Some("1796574899125_kzg6r"));
        assert_eq!(pick(listing, &spec(), &dirs, 1_796_574_900_000, None, &[]), None);
    }
}
