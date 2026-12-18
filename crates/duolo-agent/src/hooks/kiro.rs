//! Kiro CLI's hooks (its V3 hook files, kiro-cli 2.27 and later): a file of its own in `$KIRO_HOME/hooks/`,
//! `{"version": "v1", "hooks": [{"name", "trigger", "matcher", "action": {"type": "command", "command"}, "timeout"}]}`,
//! each event on standard input with Claude Code's fields (`hook_event_name`, `session_id`, `tool_name`,
//! `tool_input`). As Orca does (1.4.301); not yet run here (no signed-in account to start a session with).
//!
//! Its hook's output goes into the model's context: Duolo's command prints nothing.

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::text::rewrite;
use super::{is_ours, Format, HookEvent, HookTarget, Placed, HOOK_TIMEOUT};

#[derive(Debug)]
pub(crate) struct Kiro;

impl Format for Kiro {
    /// By event, its one entry of the `hooks` list.
    fn hooks(&self, command: &str, events: &[HookTarget]) -> serde_json::Map<String, Value> {
        events
            .iter()
            .map(|(event, matcher)| {
                let mut entry = json!({
                    "name": format!("duolo-{event}"),
                    "trigger": event,
                    "action": { "type": "command", "command": command },
                    "timeout": HOOK_TIMEOUT,
                });
                if let Some(matcher) = matcher {
                    entry["matcher"] = json!(matcher);
                }
                (event.to_string(), entry)
            })
            .collect()
    }

    fn settings(&self, command: &str, events: &[HookTarget]) -> String {
        json!({ "version": "v1", "hooks": self.hooks(command, events).into_values().collect::<Vec<_>>() }).to_string()
    }

    fn parse(&self, event: &Value) -> Option<HookEvent> {
        match event["hook_event_name"].as_str()? {
            "SessionStart" => event["session_id"].as_str().map(|id| HookEvent::Session(id.to_string())),
            _ => None,
        }
    }

    /// Duolo's entries replace its earlier ones where they are and the rest go last; other entries stay as they
    /// are. A file that can't be read as such a list is left alone.
    fn install(&self, file: &Path, command: &str, events: &[HookTarget]) -> Result<Vec<Placed>> {
        let mine = self.hooks(command, events);
        rewrite(file, |before| {
            let mut config: Value =
                if before.trim().is_empty() { json!({}) } else { serde_json::from_str(before).context("not JSON")? };
            let root = config.as_object_mut().context("hooks file is not an object")?;
            root.entry("version").or_insert_with(|| json!("v1"));
            let list = root.entry("hooks").or_insert_with(|| json!([]));
            let list = list.as_array_mut().context("hooks is not a list")?;
            for (event, entry) in &mine {
                match list.iter().position(|h| h["trigger"] == *event && ours(h)) {
                    Some(at) => list[at] = entry.clone(),
                    None => list.push(entry.clone()),
                }
            }
            let text = serde_json::to_string_pretty(&config)? + "\n";
            // Unchanged content written otherwise (spacing) stays as it was.
            Ok(if serde_json::from_str::<Value>(before).ok() == Some(config) { before.to_string() } else { text })
        })?;
        let config: Value = serde_json::from_str(&std::fs::read_to_string(file)?)?;
        let list = config["hooks"].as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(list
            .iter()
            .enumerate()
            .filter(|(_, h)| ours(h))
            .map(|(group, h)| Placed {
                event: h["trigger"].as_str().unwrap_or_default().to_string(),
                group,
                handler: 0,
                entry: h.clone(),
            })
            .collect())
    }
}

fn ours(entry: &Value) -> bool {
    entry["action"]["command"].as_str().is_some_and(is_ours)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::MARK;

    /// As in Orca's fixtures (kiro-cli 3's events carry `session_id`, `hook_event_name` and `cwd`).
    #[test]
    fn its_session_start_names_the_session() {
        let start = json!({"hook_event_name": "SessionStart", "session_id": "s1", "cwd": "/repo"});
        assert_eq!(Kiro.parse(&start), Some(HookEvent::Session("s1".into())));
        assert_eq!(Kiro.parse(&json!({"hook_event_name": "Stop", "session_id": "s1"})), None);
    }

    #[test]
    fn entries_go_into_its_hooks_file_keeping_others() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hooks/duolo.json");
        Kiro.install(&file, &format!("{MARK} old"), &[("SessionStart", None)]).unwrap();
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(config["version"], "v1");
        assert_eq!(config["hooks"][0]["trigger"], "SessionStart");
        assert_eq!(config["hooks"][0]["action"]["command"], format!("{MARK} old"));

        let mut config = config;
        config["hooks"].as_array_mut().unwrap().insert(
            0,
            json!({"name": "mine", "trigger": "Stop", "action": {"type": "command", "command": "notify.sh"}}),
        );
        std::fs::write(&file, config.to_string()).unwrap();
        let placed = Kiro.install(&file, &format!("{MARK} new"), &[("SessionStart", None)]).unwrap();
        assert_eq!((placed.len(), placed[0].group), (1, 1), "written over in place");
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(config["hooks"][0]["action"]["command"], "notify.sh");
        assert_eq!(config["hooks"][1]["action"]["command"], format!("{MARK} new"));

        std::fs::write(&file, "{ not json").unwrap();
        assert!(Kiro.install(&file, &format!("{MARK} new"), &[("SessionStart", None)]).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
    }
}
