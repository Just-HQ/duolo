//! Amp's hooks: a plugin, as Orca installs it (`src/main/amp/`). Amp loads each TypeScript file in its plugins
//! folder (`~/.config/amp/plugins`, or under `XDG_CONFIG_HOME`) and calls it with its plugin API; `amp.on(<event>)`
//! runs a handler in Amp's own process. Duolo's plugin is a file of its own there, written whole; one of that name
//! that isn't Duolo's is left as it is. Its handlers run Duolo's hook command only when Duolo started that Amp
//! (its variable is set), handing it `{"hook_event_name": <event>, "threadId": …}`.

use std::path::Path;

use anyhow::{bail, Result};
use serde_json::{json, Value};

use super::{edit, Format, HookEvent, HookTarget, Placed};
use crate::trust::retrying;

/// The first line of Duolo's plugin: which file is Duolo's.
const HEADER: &str = "// Duolo's hooks for Amp, written by Duolo: changes to this file are lost.";

#[derive(Debug)]
pub(crate) struct Amp;

impl Amp {
    fn plugin(command: &str, events: &[HookTarget]) -> String {
        let on: String = events
            .iter()
            .map(|(event, _)| {
                let event = json!(event);
                format!("  amp.on({event}, (event: any) => send({event}, {{ threadId: event?.thread?.id }}))\n")
            })
            .collect();
        format!(
            "{HEADER}\n\
             import {{ spawn }} from 'node:child_process'\n\
             import type {{ PluginAPI }} from '@ampcode/plugin'\n\
             \n\
             const COMMAND = {command}\n\
             \n\
             function send(event: string, fields: Record<string, unknown>): void {{\n\
             \x20 if (!process.env.{dir}) return\n\
             \x20 try {{\n\
             \x20   const child = spawn(COMMAND, {{ shell: true, stdio: ['pipe', 'ignore', 'ignore'] }})\n\
             \x20   child.on('error', () => {{}})\n\
             \x20   child.stdin?.on('error', () => {{}})\n\
             \x20   child.stdin?.end(JSON.stringify({{ hook_event_name: event, ...fields }}))\n\
             \x20 }} catch {{\n\
             \x20   // Reporting to Duolo must never affect the Amp run.\n\
             \x20 }}\n\
             }}\n\
             \n\
             export default function (amp: PluginAPI) {{\n\
             {on}\
             }}\n",
            command = json!(command),
            dir = duolo_core::hook::HOOK_DIR_ENV,
        )
    }
}

impl Format for Amp {
    fn hooks(&self, command: &str, events: &[HookTarget]) -> serde_json::Map<String, Value> {
        events.iter().map(|(event, _)| (event.to_string(), json!(command))).collect()
    }

    fn parse(&self, event: &Value) -> Option<HookEvent> {
        match event["hook_event_name"].as_str()? {
            "session.start" => event["threadId"].as_str().map(|id| HookEvent::Session(id.to_string())),
            _ => None,
        }
    }

    fn install(&self, file: &Path, command: &str, events: &[HookTarget]) -> Result<Vec<Placed>> {
        let text = Self::plugin(command, events);
        retrying(|| {
            let before = edit::read(file)?;
            if !before.is_empty() && !before.starts_with(HEADER) {
                bail!("{} is not Duolo's", file.display());
            }
            edit::write_own(file, &before, &text)
        })?;
        Ok(events
            .iter()
            .map(|(event, _)| Placed { event: event.to_string(), group: 0, handler: 0, entry: json!(command) })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amp_gets_duolos_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plugins").join("duolo-hooks.ts");
        Amp.install(&file, "'/a b/duolo' __hook", &[("session.start", None)]).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with(HEADER));
        assert!(text.contains(r#"const COMMAND = "'/a b/duolo' __hook""#));
        assert!(text.contains(
            r#"amp.on("session.start", (event: any) => send("session.start", { threadId: event?.thread?.id }))"#
        ));
        assert!(text.contains("if (!process.env.DUOLO_HOOK_DIR) return"));
        Amp.install(&file, "new", &[("session.start", None)]).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains(r#"const COMMAND = "new""#), "written over");

        std::fs::write(&file, "// the user's plugin\n").unwrap();
        assert!(Amp.install(&file, "new", &[("session.start", None)]).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "// the user's plugin\n");
    }

    #[test]
    fn amp_events() {
        let start = json!({"hook_event_name": "session.start", "threadId": "T-019a2b3c"});
        assert_eq!(Amp.parse(&start), Some(HookEvent::Session("T-019a2b3c".into())));
        assert_eq!(Amp.parse(&json!({"hook_event_name": "agent.end", "threadId": "T-1"})), None);
    }
}
