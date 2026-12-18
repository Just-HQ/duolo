//! Gemini CLI's hooks: Claude Code's layout in its `settings.json`, with its own event names, timeouts in
//! milliseconds, and approvals reported as a notification.

use serde_json::{json, Value};

use super::{Format, HookEvent, HookTarget, HOOK_TIMEOUT};
use crate::transcript::tool_target;

/// Gemini CLI: `{"hooks": {"<event>": [{"matcher": …, "hooks": [{"type": "command", "command": …}]}]}}` in its
/// settings file; each event on standard input with `hook_event_name` and `session_id`. It has no permission
/// event: it asks for approval in a `Notification` whose `notification_type` is `ToolPermission`, with the
/// confirmation's `details` (`type` exec, edit, mcp or info, and what it is for).
#[derive(Debug)]
pub(crate) struct Gemini;

impl Format for Gemini {
    fn hooks(&self, command: &str, events: &[HookTarget]) -> serde_json::Map<String, Value> {
        events
            .iter()
            .map(|(event, matcher)| {
                // A name, for its hook list and status line not to show the whole command.
                let hook =
                    json!({ "type": "command", "name": "duolo", "command": command, "timeout": HOOK_TIMEOUT * 1000 });
                let mut group = json!({ "hooks": [hook] });
                if let Some(matcher) = matcher {
                    group["matcher"] = json!(matcher);
                }
                (event.to_string(), json!([group]))
            })
            .collect()
    }

    fn parse(&self, event: &Value) -> Option<HookEvent> {
        match event["hook_event_name"].as_str()? {
            "SessionStart" => event["session_id"].as_str().map(|id| HookEvent::Session(id.to_string())),
            "Notification" if event["notification_type"] == "ToolPermission" => {
                let details = &event["details"];
                let tool = match details["type"].as_str() {
                    Some("exec") => "Shell",
                    Some("edit") => "Edit",
                    Some("info") => "WebFetch",
                    _ => details["toolName"].as_str().or(details["title"].as_str()).unwrap_or("tool"),
                };
                let input = json!({
                    "file_path": details["filePath"],
                    "command": details["command"],
                    "url": details["urls"][0],
                    "query": details["toolName"].as_str().and(details["serverName"].as_str()),
                });
                Some(HookEvent::Approval { tool: tool.to_string(), target: tool_target(&input) })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_settings_and_events() {
        let settings: Value =
            serde_json::from_str(&Gemini.settings("d", &[("SessionStart", None), ("Notification", None)])).unwrap();
        let hook = &settings["hooks"]["SessionStart"][0]["hooks"][0];
        assert_eq!((hook["command"].as_str(), hook["timeout"].as_u64()), (Some("d"), Some(10_000)), "milliseconds");
        assert!(settings["hooks"]["Notification"][0].get("matcher").is_none());

        // Payloads as Gemini CLI 0.74.1 wrote them.
        let start = json!({"session_id": "6f1c", "transcript_path": "", "cwd": "/w", "hook_event_name": "SessionStart", "timestamp": "2026-12-18T00:00:00.000Z", "source": "startup"});
        assert_eq!(Gemini.parse(&start), Some(HookEvent::Session("6f1c".into())));
        let exec = json!({"session_id": "6f1c", "hook_event_name": "Notification", "notification_type": "ToolPermission", "message": "Tool Confirm Shell Command requires execution", "details": {"type": "exec", "title": "Confirm Shell Command", "command": "touch a.txt\nmore", "rootCommand": "touch"}});
        assert_eq!(
            Gemini.parse(&exec),
            Some(HookEvent::Approval { tool: "Shell".into(), target: "touch a.txt".into() })
        );
        let edit = json!({"hook_event_name": "Notification", "notification_type": "ToolPermission", "details": {"type": "edit", "title": "Confirm Write: a.txt", "fileName": "a.txt", "filePath": "/w/a.txt"}});
        assert_eq!(Gemini.parse(&edit), Some(HookEvent::Approval { tool: "Edit".into(), target: "/w/a.txt".into() }));
        let mcp = json!({"hook_event_name": "Notification", "notification_type": "ToolPermission", "details": {"type": "mcp", "title": "Confirm MCP Tool", "serverName": "db", "toolName": "query", "toolDisplayName": "Query"}});
        assert_eq!(Gemini.parse(&mcp), Some(HookEvent::Approval { tool: "query".into(), target: "db".into() }));
        assert_eq!(Gemini.parse(&json!({"hook_event_name": "Notification", "notification_type": "Other"})), None);
        assert_eq!(Gemini.parse(&json!({"hook_event_name": "AfterAgent"})), None);
    }
}
