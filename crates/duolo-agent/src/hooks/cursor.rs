//! Cursor CLI's hooks (`cursor-agent`).

use std::path::Path;

use anyhow::Result;
use serde_json::{json, Value};

use super::{flat, Format, HookEvent, HookTarget, Placed, HOOK_TIMEOUT};

/// Cursor: only its own `~/.cursor/hooks.json` (no option or variable hands it another; its desktop app reads the
/// same file), `{"version": 1, "hooks": {"<event>": [{"command": …, "timeout": …, "matcher": …}]}}` with camelCase
/// events. Each event on standard input with `hook_event_name` and `conversation_id` (the chat `--resume` takes).
/// A file with an event it doesn't know is refused whole, the user's hooks included: hence the version gates.
#[derive(Debug)]
pub(crate) struct Cursor;

impl Format for Cursor {
    fn settings(&self, command: &str, events: &[HookTarget]) -> String {
        flat::settings(self.hooks(command, events))
    }

    fn hooks(&self, command: &str, events: &[HookTarget]) -> serde_json::Map<String, Value> {
        events
            .iter()
            .map(|(event, matcher)| {
                let mut entry = json!({ "command": command, "timeout": HOOK_TIMEOUT });
                if let Some(matcher) = matcher {
                    entry["matcher"] = json!(matcher);
                }
                (event.to_string(), json!([entry]))
            })
            .collect()
    }

    fn parse(&self, event: &Value) -> Option<HookEvent> {
        match event["hook_event_name"].as_str()? {
            // Only for a new chat (a resumed one has none); `session_id` is the same id.
            "sessionStart" => event["conversation_id"]
                .as_str()
                .or_else(|| event["session_id"].as_str())
                .filter(|id| !id.is_empty())
                .map(|id| HookEvent::Session(id.to_string())),
            _ => None,
        }
    }

    fn install(&self, file: &Path, command: &str, events: &[HookTarget]) -> Result<Vec<Placed>> {
        flat::install(file, &self.hooks(command, events), &["command"])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_hooks_and_events() {
        let hooks = Cursor.hooks("d", &[("sessionStart", None), ("preToolUse", Some("^AskQuestion$"))]);
        assert_eq!(hooks["sessionStart"], json!([{"command": "d", "timeout": HOOK_TIMEOUT}]));
        assert_eq!(hooks["preToolUse"][0]["matcher"], "^AskQuestion$");
        let settings: Value = serde_json::from_str(&Cursor.settings("d", &[("sessionStart", None)])).unwrap();
        assert_eq!(settings["version"], 1);

        // As cursor-agent 2026.12.04 builds it for a new chat (its bundle), with the fields every event has.
        let start = json!({
            "conversation_id": "5b0c7f4e-2a51-4c1e-9d43-0f3c1a2b9e77", "generation_id": "5b0c7f4e-2a51-4c1e-9d43-0f3c1a2b9e77",
            "model": "auto", "is_background_agent": false, "composer_mode": "agent",
            "session_id": "5b0c7f4e-2a51-4c1e-9d43-0f3c1a2b9e77", "hook_event_name": "sessionStart",
            "cursor_version": "2026.12.04-3564be9", "workspace_roots": ["/w"], "user_email": null,
        });
        assert_eq!(Cursor.parse(&start), Some(HookEvent::Session("5b0c7f4e-2a51-4c1e-9d43-0f3c1a2b9e77".into())));
        assert_eq!(Cursor.parse(&json!({"hook_event_name": "stop", "status": "error"})), None);
        assert_eq!(Cursor.parse(&json!({"hook_event_name": "sessionStart", "conversation_id": ""})), None);
    }

    #[test]
    fn cursor_hooks_go_into_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".cursor/hooks.json");
        let user = json!({"hooks": {"stop": [{"command": "notify.sh", "timeout": 5}]}, "version": 1});
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, user.to_string()).unwrap();
        let command = format!("{} x", super::super::MARK);
        let placed = Cursor.install(&file, &command, &[("sessionStart", None)]).unwrap();
        assert_eq!((placed[0].event.as_str(), placed[0].group), ("sessionStart", 0));
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(config["hooks"]["stop"], user["hooks"]["stop"]);
        assert_eq!(config["hooks"]["sessionStart"][0]["command"], command);
    }
}
