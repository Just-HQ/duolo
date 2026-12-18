//! GitHub Copilot CLI: `<data>/session-state/<session id>/events.jsonl`. Its first event, `session.start`, names the
//! folder the session works in (`data.context.cwd`). Each line is an event with `type`, `data` and a UTC `timestamp`:
//! `user.message` (`content` is what the user typed), `assistant.message` (`content` and `toolRequests`), and
//! `tool.execution_complete`, whose telemetry carries the context size.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use duolo_core::tokens::Tokens;
use serde_json::Value;

use super::{modified, tool_target, user_text, Context, Entry, Format, Usage, UsageState};

const FILE: &str = "events.jsonl";

#[derive(Debug)]
pub(super) struct Copilot;

impl Format for Copilot {
    fn locate(&self, data: &Path, worktree: &Path, since: SystemTime) -> Vec<PathBuf> {
        let sessions = std::fs::read_dir(data.join("session-state")).into_iter().flatten().flatten();
        sessions
            .map(|e| e.path().join(FILE))
            .filter(|p| modified(p).is_some_and(|m| m >= since))
            .filter(|p| works_in(p, worktree))
            .collect()
    }

    fn history_files_all(&self, data: &Path) -> Option<Vec<(PathBuf, PathBuf)>> {
        let sessions = std::fs::read_dir(data.join("session-state")).into_iter().flatten().flatten();
        let files = sessions.map(|e| e.path().join(FILE));
        Some(
            files
                .filter_map(|path| {
                    Some((PathBuf::from(super::memo("copilot-cwd", &path, Path::new(""), || start_cwd(&path))?), path))
                })
                .collect(),
        )
    }

    /// Reads every session's first event once, whatever the number of folders.
    fn history_files_many(&self, data: &Path, folders: &[&Path]) -> Vec<(usize, PathBuf)> {
        let sessions = std::fs::read_dir(data.join("session-state")).into_iter().flatten().flatten();
        sessions
            .map(|e| e.path().join(FILE))
            .filter_map(|path| {
                let cwd = start_cwd(&path)?;
                let index = folders.iter().position(|folder| folder.to_str() == Some(cwd.as_str()))?;
                Some((index, path))
            })
            .collect()
    }

    /// The session's folder name.
    fn session_id(&self, path: &Path) -> Option<String> {
        path.parent()?.file_name().map(|n| n.to_string_lossy().into_owned())
    }

    fn find(&self, data: &Path, worktree: &Path, id: &str) -> Option<PathBuf> {
        let path = data.join("session-state").join(id).join(FILE);
        works_in(&path, worktree).then_some(path)
    }

    fn parse(&self, v: &Value) -> Vec<Entry> {
        let data = &v["data"];
        match v["type"].as_str() {
            Some("user.message") => data["content"].as_str().and_then(user_text).into_iter().collect(),
            Some("assistant.message") => {
                let said = data["content"].as_str().map(str::trim).filter(|t| !t.is_empty());
                let tools = data["toolRequests"].as_array().into_iter().flatten().map(|call| Entry::Tool {
                    tool: call["name"].as_str().unwrap_or("tool").into(),
                    target: tool_target(&call["arguments"]),
                });
                said.map(|t| Entry::Agent(t.into())).into_iter().chain(tools).collect()
            }
            _ => Vec::new(),
        }
    }

    fn context(&self, v: &Value) -> Option<Context> {
        if v["type"] != "tool.execution_complete" {
            return None;
        }
        let metrics = &v["data"]["toolTelemetry"]["metrics"];
        let tokens = metrics["context_current_tokens"].as_f64().filter(|&t| t > 0.0)? as u64;
        Some(Context { tokens, window: metrics["context_token_limit"].as_f64().map(|w| w as u64) })
    }

    fn usage_roots(&self, data: &Path) -> Vec<PathBuf> {
        vec![data.join("session-state")]
    }

    fn usage_file(&self, path: &Path) -> bool {
        path.file_name().is_some_and(|n| n == FILE)
    }

    fn usage_markers(&self) -> &'static [&'static str] {
        &["\"session.start\"", "\"session.model_change\"", "\"session.shutdown\""]
    }

    /// `session.shutdown` reports per-model `modelMetrics`. Newer CLIs include `accountingSnapshot`
    /// (cumulative across resumes), so we subtract the previous cumulative snapshot per model;
    /// older CLIs reset metrics each run and add directly.
    fn usage_many(&self, v: &Value, file: &mut UsageState) -> Vec<Usage> {
        let data = &v["data"];
        if v.get("agentId").is_some() || data.get("parentToolCallId").is_some() {
            return Vec::new();
        }
        match v["type"].as_str() {
            Some("session.start") => {
                if let Some(id) = data["sessionId"].as_str().filter(|s| !s.is_empty()) {
                    file.session = Some(id.to_string());
                }
                Vec::new()
            }
            Some("session.model_change") => {
                if let Some(m) = data["newModel"].as_str().filter(|s| !s.is_empty()) {
                    file.model = Some(m.to_string());
                }
                Vec::new()
            }
            Some("session.shutdown") => {
                if let Some(m) = data["currentModel"].as_str().filter(|s| !s.is_empty()) {
                    file.model = Some(m.to_string());
                }
                let cumulative = data["accountingSnapshot"].is_object();
                let mut current: std::collections::BTreeMap<String, Tokens> = std::collections::BTreeMap::new();
                if let Some(metrics) = data["modelMetrics"].as_object() {
                    for (model, entry) in metrics {
                        let tokens = parse_model_metric(entry);
                        if !tokens.is_empty() {
                            current.insert(model.clone(), tokens);
                        }
                    }
                } else if let Some(snap_details) = data.pointer("/accountingSnapshot/tokenDetails") {
                    let tokens = parse_token_details(snap_details);
                    if !tokens.is_empty() {
                        current.insert(file.model.clone().unwrap_or_default(), tokens);
                    }
                }
                if current.is_empty() {
                    return Vec::new();
                }

                let stamp = v["id"].as_str().or_else(|| v["timestamp"].as_str()).unwrap_or_default();
                let mut out = Vec::new();
                for (model_key, total_tokens) in &current {
                    let mut delta = *total_tokens;
                    if cumulative {
                        if let Some(prev) = file.prev_models.get(model_key) {
                            delta.sub(prev);
                        }
                    }
                    if !delta.is_empty() {
                        let model = (!model_key.is_empty()).then(|| model_key.clone()).or_else(|| file.model.clone());
                        let key = (!stamp.is_empty())
                            .then(|| format!("{}:{stamp}:{model_key}", file.session.as_deref().unwrap_or_default()));
                        out.push(Usage { tokens: delta, model, key });
                    }
                }
                if cumulative {
                    file.prev_models = current;
                } else {
                    file.prev_models.clear();
                }
                out
            }
            _ => Vec::new(),
        }
    }
}

fn parse_model_metric(entry: &Value) -> Tokens {
    if entry["tokenDetails"].is_object() {
        let t = parse_token_details(&entry["tokenDetails"]);
        if !t.is_empty() {
            return t;
        }
    }
    let u = &entry["usage"];
    let n = |key: &str| u[key].as_u64().unwrap_or(0);
    let raw_input = n("inputTokens");
    let cache_read = n("cacheReadTokens");
    let cache_write = n("cacheWriteTokens");
    // In Copilot CLI, `usage.inputTokens` includes cacheReadTokens and cacheWriteTokens.
    let input = raw_input.saturating_sub(cache_read.saturating_add(cache_write));
    Tokens { input, cache_read, cache_write, output: n("outputTokens") }
}

fn parse_token_details(details: &Value) -> Tokens {
    let n = |key: &str| details[key]["tokenCount"].as_u64().unwrap_or(0);
    Tokens { input: n("input"), cache_read: n("cache_read"), cache_write: n("cache_write"), output: n("output") }
}

/// The session's first event (`session.start`) names `worktree` as its folder. Only that line is read.
fn works_in(events: &Path, worktree: &Path) -> bool {
    start_cwd(events).is_some_and(|cwd| Some(cwd.as_str()) == worktree.to_str())
}

/// The folder named by the first event, `session.start`.
fn start_cwd(events: &Path) -> Option<String> {
    use std::io::BufRead;
    let file = std::fs::File::open(events).ok()?;
    let mut first = String::new();
    std::io::BufReader::new(file).read_line(&mut first).ok()?;
    let start: Value = serde_json::from_str(&first).ok()?;
    (start["type"] == "session.start").then(|| start["data"]["context"]["cwd"].as_str().map(str::to_owned)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_messages_tools_and_context() {
        let user = json!({"type": "user.message", "data": {"content": "Create hello.txt",
            "transformedContent": "<current_datetime>…</current_datetime>\n\nCreate hello.txt"}});
        assert_eq!(Copilot.parse(&user), [Entry::User("Create hello.txt".into())]);
        let call = json!({"type": "assistant.message", "data": {"content": "", "toolRequests": [
            {"name": "bash", "arguments": {"command": "printf 'hi' > hello.txt && ls", "description": "Create it"}}
        ]}});
        assert_eq!(
            Copilot.parse(&call),
            [Entry::Tool { tool: "bash".into(), target: "printf 'hi' > hello.txt && ls".into() }]
        );
        let reply = json!({"type": "assistant.message", "data": {"content": "Done.", "toolRequests": []}});
        assert_eq!(Copilot.parse(&reply), [Entry::Agent("Done.".into())]);
        let done = json!({"type": "tool.execution_complete", "data": {"toolTelemetry": {"metrics":
            {"context_token_limit": 922000.0, "context_current_tokens": 21321.0}}}});
        assert_eq!(Copilot.context(&done), Some(Context { tokens: 21321, window: Some(922000) }));
    }

    #[test]
    fn finds_only_sessions_of_the_worktree() {
        let data = tempfile::tempdir().unwrap();
        let session = data.path().join("session-state/1623604c-ec93-4eec-8b66-f0e10633bc08");
        std::fs::create_dir_all(&session).unwrap();
        // A folder name YAML would quote; the event has it as plain JSON.
        let start = r#"{"type":"session.start","data":{"context":{"cwd":"/work/demo: #1 'x'"}},"timestamp":"t"}"#;
        std::fs::write(session.join(FILE), format!("{start}\n")).unwrap();
        let id = "1623604c-ec93-4eec-8b66-f0e10633bc08";
        let worktree = Path::new("/work/demo: #1 'x'");
        let found = Copilot.find(data.path(), worktree, id).unwrap();
        assert_eq!(Copilot.session_id(&found).as_deref(), Some(id));
        assert!(Copilot.find(data.path(), Path::new("/work/demo"), id).is_none());
        assert_eq!(Copilot.locate(data.path(), worktree, SystemTime::UNIX_EPOCH), [found]);
        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        assert!(Copilot.locate(data.path(), worktree, later).is_empty(), "old sessions are not opened");
    }

    #[test]
    fn computes_cumulative_deltas_across_shutdown_snapshots() {
        let mut state = UsageState::default();
        assert!(Copilot
            .usage_many(&json!({"type": "session.start", "data": {"sessionId": "s1"}}), &mut state)
            .is_empty());
        let first = json!({
            "id": "e1",
            "type": "session.shutdown",
            "data": {
                "accountingSnapshot": {},
                "modelMetrics": {
                    "mai-code-2-flash": {
                        "usage": {"inputTokens": 4037, "outputTokens": 36, "cacheReadTokens": 2560, "cacheWriteTokens": 0},
                        "tokenDetails": {"input": {"tokenCount": 1477}, "cache_read": {"tokenCount": 2560}, "cache_write": {"tokenCount": 0}, "output": {"tokenCount": 36}}
                    }
                }
            }
        });
        let u1 = Copilot.usage_many(&first, &mut state);
        assert_eq!(u1.len(), 1);
        assert_eq!(u1[0].tokens, Tokens { input: 1477, cache_read: 2560, cache_write: 0, output: 36 });

        let resumed = json!({
            "id": "e2",
            "type": "session.shutdown",
            "data": {
                "accountingSnapshot": {},
                "modelMetrics": {
                    "mai-code-2-flash": {
                        "tokenDetails": {"input": {"tokenCount": 2477}, "cache_read": {"tokenCount": 3560}, "cache_write": {"tokenCount": 0}, "output": {"tokenCount": 136}}
                    }
                }
            }
        });
        let u2 = Copilot.usage_many(&resumed, &mut state);
        assert_eq!(u2.len(), 1);
        assert_eq!(u2[0].tokens, Tokens { input: 1000, cache_read: 1000, cache_write: 0, output: 100 });
    }
}
