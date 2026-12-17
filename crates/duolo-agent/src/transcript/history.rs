//! On-demand discovery in the folder the agent will resume in. Only the selected session gets a conversation
//! excerpt, so browsing a long history never loads all the transcripts or publishes them to task events.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

use duolo_core::{paths::same_folder, text::truncate_chars, UserError};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::{first_lines, is_session_id, modified, recent_sessions, short, sorted_dirs, Entry, Format, TAIL_BYTES};
use crate::manifest::HistoryFormat;

#[derive(Debug)]
pub struct HistoricalSession {
    pub id: String,
    pub title: String,
    pub updated: u64,
    pub messages: Vec<Entry>,
}

impl HistoricalSession {
    pub(super) fn new(id: &str, title: Option<&str>, updated: u64) -> Self {
        let title = title.filter(|s| !s.trim().is_empty()).map(short).unwrap_or_else(|| id.to_owned());
        Self { id: id.into(), title, updated, messages: Vec::new() }
    }
}

fn timestamp(path: &Path) -> u64 {
    modified(path).and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

fn head(path: &Path) -> impl Iterator<Item = Value> {
    first_lines(path).filter_map(|s| serde_json::from_str(&s).ok())
}

fn excerpt(path: &Path, parse: impl Fn(&Value) -> Vec<Entry>) -> Vec<Entry> {
    let Ok(mut file) = File::open(path) else { return Vec::new() };
    let mut bytes = Vec::new();
    let read = file
        .metadata()
        .and_then(|m| file.seek(SeekFrom::Start(m.len().saturating_sub(TAIL_BYTES))))
        .and_then(|_| file.take(TAIL_BYTES).read_to_end(&mut bytes));
    if read.is_err() {
        return Vec::new();
    }
    let mut entries: Vec<_> = String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .flat_map(|line| parse(&line).into_iter().rev())
        .filter_map(|entry| match entry {
            Entry::User(text) => Some(Entry::User(truncate_chars(&text, 4096))),
            Entry::Agent(text) => Some(Entry::Agent(truncate_chars(&text, 4096))),
            Entry::Tool { .. } => None,
        })
        .take(20)
        .collect();
    entries.reverse();
    entries
}

pub(crate) fn file_history(
    format: &dyn Format,
    data: &Path,
    cwd: &Path,
    wanted: Option<&str>,
) -> Vec<HistoricalSession> {
    scan_file_history(format, data, cwd, wanted, true)
}

pub(crate) fn has_file_session(format: &dyn Format, data: &Path, cwd: &Path, id: &str) -> bool {
    !scan_file_history(format, data, cwd, Some(id), false).is_empty()
}

fn scan_file_history(
    format: &dyn Format,
    data: &Path,
    cwd: &Path,
    wanted: Option<&str>,
    with_excerpt: bool,
) -> Vec<HistoricalSession> {
    let titles = if with_excerpt || wanted.is_none() { format.history_titles(data) } else { Default::default() };
    let real = cwd.canonicalize().ok().filter(|p| p != cwd);
    [Some(cwd), real.as_deref()]
        .into_iter()
        .flatten()
        .flat_map(|folder| {
            format
                .history_files(data, folder, wanted)
                .into_iter()
                .filter_map(|path| {
                    let id = format.session_id(&path)?;
                    if !is_session_id(&id) || wanted.is_some_and(|w| w != id) || !path.is_file() {
                        return None;
                    }
                    let mut title = titles.get(&id).cloned();
                    if format.has_entries() && title.is_none() {
                        let mut readable = false;
                        // Folder names with escaped punctuation can collide. Check the recorded path too when available.
                        for record in head(&path) {
                            readable = true;
                            if record["cwd"].as_str().is_some_and(|p| !same_folder(Path::new(p), folder)) {
                                return None;
                            }
                            title = format.parse(&record).into_iter().find_map(|e| match e {
                                Entry::User(text) => Some(text),
                                _ => None,
                            });
                            if title.is_some() {
                                break;
                            }
                        }
                        if !readable {
                            return None;
                        }
                    }
                    let mut row = HistoricalSession::new(&id, title.as_deref(), timestamp(&path));
                    if with_excerpt && wanted.is_some() && format.has_entries() {
                        row.messages = excerpt(&path, |line| format.parse(line));
                    }
                    Some(row)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// These formats provide an index for import but aren't used by the live terminal watcher.
pub(crate) fn indexed_history(
    format: HistoryFormat,
    data: &Path,
    cwd: &Path,
    wanted: Option<&str>,
) -> anyhow::Result<Vec<HistoricalSession>> {
    match format {
        HistoryFormat::CodeBuddy => Ok(codebuddy(data, cwd, wanted)),
        HistoryFormat::Gemini => Ok(gemini(data, cwd, wanted)),
        HistoryFormat::Hermes | HistoryFormat::Antigravity => {
            database(format, data, cwd).map_err(|_| UserError::HistoryUnavailable.into())
        }
    }
}

/// Skip replaying unusually large Gemini logs rather than risking memory spikes or corrupting a tail replay.
const MAX_GEMINI_REPLAY_BYTES: u64 = 32 * 1024 * 1024;

fn message_for_role(role: &str, content: &Value) -> Vec<Entry> {
    let text = match content.as_str() {
        Some(text) => text.to_owned(),
        None => content
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    if text.trim().is_empty() {
        return Vec::new();
    }
    match role {
        "user" => super::user_text(&text).into_iter().collect(),
        "assistant" | "gemini" => vec![Entry::Agent(text)],
        _ => Vec::new(),
    }
}

fn message(record: &Value) -> Vec<Entry> {
    let Some(role) = record["role"].as_str().or_else(|| record["type"].as_str()) else {
        return Vec::new();
    };
    message_for_role(role, &record["content"])
}

fn truncate_entry(entry: Entry) -> Option<Entry> {
    match entry {
        Entry::User(text) => Some(Entry::User(truncate_chars(&text, 4096))),
        Entry::Agent(text) => Some(Entry::Agent(truncate_chars(&text, 4096))),
        Entry::Tool { .. } => None,
    }
}

/// Replay Gemini CLI's append-only JSONL log so duplicate message id updates, `$patch` edits/removals/reorders
/// and `$rewindTo` rollbacks produce the surviving last 20 messages. Returns empty if reconstruction is unreliable.
fn gemini_excerpt(path: &Path) -> Vec<Entry> {
    let Ok(file) = File::open(path) else { return Vec::new() };
    if !file.metadata().is_ok_and(|m| m.len() <= MAX_GEMINI_REPLAY_BYTES) {
        return Vec::new();
    }
    type Slot = (Option<String>, String, Option<Entry>);
    fn apply_patch(messages: &mut [Slot], patch: &serde_json::Map<String, Value>) {
        let Some(id) = patch.get("id").and_then(Value::as_str) else { return };
        let Some(content) = patch.get("content") else { return };
        if let Some((_, role, entry)) = messages.iter_mut().find(|(mid, _, _)| mid.as_deref() == Some(id)) {
            *entry = message_for_role(role, content).into_iter().next();
        }
    }

    let mut messages: Vec<Slot> = Vec::new();
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { return Vec::new() };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(rewind_id) = record.get("$rewindTo").and_then(Value::as_str) {
            if let Some(idx) = messages.iter().position(|(id, _, _)| id.as_deref() == Some(rewind_id)) {
                messages.truncate(idx);
            } else {
                messages.clear();
            }
        } else if let Some(patch) = record.get("$patch").and_then(Value::as_object) {
            apply_patch(&mut messages, patch);
            if let Some(updates) = patch.get("updates").and_then(Value::as_array) {
                for update in updates.iter().filter_map(Value::as_object) {
                    apply_patch(&mut messages, update);
                }
            }
            if let Some(remove_ids) = patch.get("removeIds").and_then(Value::as_array) {
                let removed: std::collections::HashSet<&str> = remove_ids.iter().filter_map(Value::as_str).collect();
                messages.retain(|(id, _, _)| id.as_deref().is_none_or(|id| !removed.contains(id)));
            }
            if let Some(order_ids) = patch.get("orderIds").and_then(Value::as_array) {
                let order: Vec<&str> = order_ids.iter().filter_map(Value::as_str).collect();
                let order_set: std::collections::HashSet<&str> = order.iter().copied().collect();
                let mut moved: std::collections::HashMap<String, Slot> = std::collections::HashMap::new();
                let mut prefix = Vec::with_capacity(messages.len());
                for slot in messages.drain(..) {
                    if let Some(id) = slot.0.as_deref().filter(|id| order_set.contains(id)) {
                        moved.insert(id.to_owned(), slot);
                    } else {
                        prefix.push(slot);
                    }
                }
                messages = prefix;
                for id in order {
                    if let Some(slot) = moved.remove(id) {
                        messages.push(slot);
                    }
                }
            }
        } else if record.get("$set").is_some() {
            continue;
        } else if record.as_object().is_some_and(|obj| obj.keys().any(|k| k.starts_with('$'))) {
            // An unfamiliar control record could invalidate prior messages; omit rather than hand off stale text.
            return Vec::new();
        } else if record.get("sessionId").is_some() && record.get("type").is_none() && record.get("role").is_none() {
            continue;
        } else {
            let role = record["role"].as_str().or_else(|| record["type"].as_str()).unwrap_or_default().to_owned();
            let entry = message_for_role(&role, &record["content"]).into_iter().next();
            if let Some(id) = record.get("id").and_then(Value::as_str) {
                if let Some(existing) = messages.iter_mut().find(|(mid, _, _)| mid.as_deref() == Some(id)) {
                    existing.1 = role;
                    existing.2 = entry;
                } else {
                    messages.push((Some(id.to_owned()), role, entry));
                }
            } else if entry.is_some() {
                messages.push((None, role, entry));
            }
        }
    }
    let mut surviving: Vec<Entry> = messages.into_iter().filter_map(|(_, _, e)| e.and_then(truncate_entry)).collect();
    if surviving.len() > 20 {
        surviving.drain(..surviving.len() - 20);
    }
    surviving
}

fn indexed_file(path: &Path, cwd: Option<&Path>, wanted: Option<&str>, gemini_log: bool) -> Option<HistoricalSession> {
    let mut records = head(path);
    let first = records.next()?;
    let id = first["sessionId"].as_str()?.to_owned();
    if !is_session_id(&id) || wanted.is_some_and(|w| w != id) || first["kind"].as_str().is_some_and(|k| k != "main") {
        return None;
    }
    let mut matched = cwd.is_none();
    let mut title = None;
    for record in std::iter::once(first).chain(records) {
        if let (Some(cwd), Some(p)) = (cwd, record["cwd"].as_str()) {
            if !same_folder(Path::new(p), cwd) {
                return None;
            }
            matched = true;
        }
        if let Some(Entry::User(text)) = message(&record).into_iter().next() {
            title = Some(text);
            break;
        }
    }
    if !matched {
        return None;
    }
    let mut row = HistoricalSession::new(&id, title.as_deref(), timestamp(path));
    if wanted.is_some() {
        row.messages = if gemini_log { gemini_excerpt(path) } else { excerpt(path, message) };
    }
    Some(row)
}

fn codebuddy(data: &Path, cwd: &Path, wanted: Option<&str>) -> Vec<HistoricalSession> {
    sorted_dirs(&data.join("projects"))
        .into_iter()
        .flat_map(|dir| recent_sessions(&dir, UNIX_EPOCH))
        .filter(|p| wanted.is_none_or(|id| p.file_stem().is_some_and(|s| s == id)))
        .filter_map(|path| indexed_file(&path, Some(cwd), wanted, false))
        .collect()
}

fn gemini(data: &Path, cwd: &Path, wanted: Option<&str>) -> Vec<HistoricalSession> {
    sorted_dirs(&data.join(".gemini/tmp"))
        .into_iter()
        .filter(|dir| {
            fs::read_to_string(dir.join(".project_root")).is_ok_and(|p| same_folder(Path::new(p.trim()), cwd))
        })
        .flat_map(|dir| recent_sessions(&dir.join("chats"), UNIX_EPOCH))
        .filter_map(|path| indexed_file(&path, None, wanted, true))
        .collect()
}

fn database(format: HistoryFormat, data: &Path, cwd: &Path) -> rusqlite::Result<Vec<HistoricalSession>> {
    let hermes = matches!(format, HistoryFormat::Hermes);
    let (path, query) =
        if hermes {
            (
                data.join("state.db"),
                "SELECT id, title, CAST(COALESCE(last_activity_at, started_at) AS INTEGER), cwd
          FROM sessions WHERE source IN ('local','cli','acp') AND parent_session_id IS NULL AND cwd IS NOT NULL",
            )
        } else {
            (data.join("antigravity-cli/conversation_summaries.db"),
         "SELECT conversation_id, COALESCE(NULLIF(title,''),preview), unixepoch(last_modified_time), workspace_uris
          FROM conversation_summaries WHERE nesting_depth=0 AND workspace_uris IS NOT NULL")
        };
    if !path.exists() {
        return Ok(Vec::new());
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt = db.prepare(query)?;
    let mut rows = stmt.query([])?;
    let mut sessions = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(dir) = row.get::<_, Option<String>>(3)? else { continue };
        let here = if hermes {
            same_folder(Path::new(&dir), cwd)
        } else {
            let uris = serde_json::from_str::<Vec<String>>(&dir).unwrap_or_default();
            uris.len() == 1
                && url::Url::parse(&uris[0])
                    .ok()
                    .and_then(|url| url.to_file_path().ok())
                    .is_some_and(|path| same_folder(&path, cwd))
        };
        if here {
            let Some(id) = row.get::<_, Option<String>>(0)? else { continue };
            let title: Option<String> = row.get(1)?;
            sessions.push(HistoricalSession::new(&id, title.as_deref(), row.get::<_, u64>(2).unwrap_or_default()));
        }
    }
    Ok(sessions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Home, Registry};
    use duolo_core::AgentKind;
    use serde_json::json;

    fn write(path: &Path, text: impl AsRef<[u8]>) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn old_interactive_sessions_only_and_recent_messages_only_on_import() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("project");
        let data = dir.path().join(".codex");
        for (year, id, folder, source) in [
            (2019, "old", cwd.clone(), json!("cli")),
            (2022, "other", dir.path().join("other"), json!("cli")),
            (2023, "quick", cwd.clone(), json!("exec")),
            (2024, "child", cwd.clone(), json!({"subagent":{}})),
            (2025, "--flag", cwd.clone(), json!("cli")),
        ] {
            let meta = json!({"type":"session_meta","payload":{"id":id,"cwd":folder,"source":source}});
            let mut text = format!("{meta}\n");
            for i in 0..25 {
                let line = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":i.to_string()}]}});
                text.push_str(&format!("{line}\n"));
            }
            write(&data.join(format!("sessions/{year}/01/02/rollout-time-{id}.jsonl")), text);
        }
        write(&data.join("session_index.jsonl"), "{\"id\":\"old\",\"thread_name\":\"Billing\"}\ninvalid\n");
        let registry = Registry::builtin();
        let plugin = registry.get(&AgentKind("codex".into())).unwrap();
        let home = Home::At(dir.path().into());
        let overridden = plugin.clone().with(&duolo_core::AgentOverride {
            resume_session_args: Some(vec!["--last".into()]),
            ..Default::default()
        });
        assert!(!overridden.supports_history());
        let rows = plugin.history(&cwd, &home, vec![], None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Billing");
        assert!(rows[0].messages.is_empty());
        assert!(plugin.history(&cwd, &home, vec![], Some("other")).unwrap().is_empty());
        let selected = plugin.history(&cwd, &home, vec![], Some("old")).unwrap();
        assert_eq!(selected[0].messages.len(), 20);
        assert_eq!(selected[0].messages[0], Entry::User("5".into()));
        assert_eq!(selected[0].messages[19], Entry::User("24".into()));
    }

    #[test]
    fn file_adapters_respect_the_session_directory() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = Path::new("/work/shop");
        let home = Home::At(dir.path().into());
        let fixtures = [
            (
                "claude",
                ".claude/projects/-work-shop/s.jsonl",
                r#"{"cwd":"/work/shop","type":"user","message":{"content":"Change tax"}}"#,
            ),
            (
                "qwen",
                ".qwen/projects/-work-shop/chats/s.jsonl",
                r#"{"type":"user","message":{"parts":[{"text":"Change tax"}]}}"#,
            ),
            (
                "copilot",
                ".copilot/session-state/s/events.jsonl",
                r#"{"type":"session.start","data":{"context":{"cwd":"/work/shop"}}}"#,
            ),
            ("pi", ".pi/agent/sessions/--work-shop--/t_s.jsonl", r#"{"type":"session","cwd":"/work/shop","id":"s"}"#),
            ("dsh", ".dsh/sessions/--work-shop--/s/session.v4.jsonl.zstd", "compressed"),
            (
                "grok",
                ".grok/sessions/%2Fwork%2Fshop/s/chat_history.jsonl",
                r#"{"type":"user","content":"<user_query>Change tax</user_query>"}"#,
            ),
            (
                "codebuddy",
                ".codebuddy/projects/shop/s.jsonl",
                r#"{"sessionId":"s","cwd":"/work/shop","role":"user","content":[{"text":"Change tax"}]}"#,
            ),
            (
                "gemini",
                ".gemini/tmp/shop/chats/session-s.jsonl",
                r#"{"sessionId":"s","kind":"main"}
{"type":"user","content":[{"text":"Change tax"}]}"#,
            ),
        ];
        write(&dir.path().join(".gemini/tmp/shop/.project_root"), "/work/shop");
        write(
            &dir.path().join(".claude/projects/-work-shop/collision.jsonl"),
            r#"{"cwd":"/work-shop","type":"user","message":{"content":"Other"}}"#,
        );
        let registry = Registry::builtin();
        for (kind, file, content) in fixtures {
            write(&dir.path().join(file), content);
            let plugin = registry.get(&AgentKind(kind.into())).unwrap();
            let rows = plugin.history(cwd, &home, vec![], None).unwrap();
            assert_eq!(rows.len(), 1, "{kind}");
            assert_eq!(rows[0].id, "s");
            assert_eq!(plugin.history(cwd, &home, vec![], Some("s")).unwrap().len(), 1);
            assert!(plugin.history(Path::new("/other"), &home, vec![], None).unwrap().is_empty(), "{kind}");
        }
    }

    #[test]
    fn database_history_is_scoped_and_does_not_create_databases() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let cwd = data.join("the shop");
        assert!(database(HistoryFormat::Hermes, data, &cwd).unwrap().is_empty());
        assert!(!data.join("state.db").exists());
        let db = Connection::open(data.join("state.db")).unwrap();
        db.execute_batch("CREATE TABLE sessions(id,title,started_at,last_activity_at,cwd,source,parent_session_id);")
            .unwrap();
        db.execute(
            "INSERT INTO sessions VALUES('a','Tax',10,20,?1,'local',NULL),('b','Tool',10,20,?1,'tool',NULL)",
            [cwd.to_str()],
        )
        .unwrap();
        let rows = database(HistoryFormat::Hermes, data, &cwd).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].updated, 20);
        fs::create_dir(data.join("antigravity-cli")).unwrap();
        let db = Connection::open(data.join("antigravity-cli/conversation_summaries.db")).unwrap();
        db.execute_batch("CREATE TABLE conversation_summaries(conversation_id,title,preview,last_modified_time,workspace_uris,nesting_depth);").unwrap();
        let uris = json!([url::Url::from_file_path(&cwd).unwrap().as_str()]);
        db.execute(
            "INSERT INTO conversation_summaries VALUES('a','','Test','2025-01-01',?1,0),('b','','NullUri','2025-01-01',NULL,0)",
            [uris.to_string()],
        )
        .unwrap();
        let rows = database(HistoryFormat::Antigravity, data, &cwd).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Test");
        assert!(database(HistoryFormat::Antigravity, data, data).unwrap().is_empty());
    }

    #[test]
    fn gemini_excerpt_merges_updates_and_applies_rewind_and_patches() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("shop");
        write(&dir.path().join(".gemini/tmp/shop/.project_root"), cwd.to_string_lossy().as_ref());
        let log = [
            json!({"sessionId": "g1", "kind": "main"}),
            json!({"id": "m1", "type": "user", "content": [{"text": "Add invoice totals"}]}),
            json!({"id": "m2", "type": "gemini", "content": "Draft reply"}),
            // Same message id appended again with token metadata / final text.
            json!({"id": "m2", "type": "gemini", "content": "Final reply", "tokens": {"total": 42}}),
            json!({"id": "m3", "type": "user", "content": [{"text": "Wrong turn"}]}),
            json!({"id": "m4", "type": "gemini", "content": "Rewound answer"}),
            json!({"$rewindTo": "m3"}),
            json!({"id": "m5", "type": "user", "content": [{"text": "Add tax check"}]}),
            json!({"id": "m6", "type": "gemini", "content": "Old"}),
            json!({"$patch": {"id": "m6", "content": "Updated tax check"}}),
            json!({"$set": {"lastUpdated": "2026-12-17T00:00:00Z"}}),
        ]
        .into_iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n");
        write(&dir.path().join(".gemini/tmp/shop/chats/session-g1.jsonl"), log);
        let rows = gemini(dir.path(), &cwd, Some("g1"));
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].messages,
            vec![
                Entry::User("Add invoice totals".into()),
                Entry::Agent("Final reply".into()),
                Entry::User("Add tax check".into()),
                Entry::Agent("Updated tax check".into()),
            ]
        );

        // Unknown control ops omit the excerpt rather than emitting unreliable history.
        let unknown = [
            json!({"sessionId": "g2", "kind": "main"}),
            json!({"id": "m1", "type": "user", "content": [{"text": "Hello"}]}),
            json!({"$futureOp": true}),
        ]
        .into_iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n");
        write(&dir.path().join(".gemini/tmp/shop/chats/session-g2.jsonl"), unknown);
        let rows = gemini(dir.path(), &cwd, Some("g2"));
        assert_eq!(rows.len(), 1);
        assert!(rows[0].messages.is_empty());
    }
}
