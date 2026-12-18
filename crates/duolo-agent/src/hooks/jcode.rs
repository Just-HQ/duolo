//! jcode's hooks, installed as Orca does (`src/main/jcode/`, `src/shared/agent-hook-listener/providers/jcode/`).
//!
//! Its `config.toml` (`~/.jcode`, or `JCODE_HOME`) has a `[hooks]` table, an event to a command or to a list of
//! commands it runs in order. It splits a command into arguments itself (no shell), so Duolo's runs under
//! `sh -c`. The event comes in variables: `JCODE_HOOK_EVENT`, `JCODE_HOOK_SESSION_ID` and the whole of it as
//! JSON in `JCODE_HOOK_PAYLOAD` (`event`, `session_id`, `tool_name`, `tool_input` as a JSON string); `pre_tool`
//! also writes the tool's input to standard input and waits for it to be read, and holds the tool until the hook
//! ends. It has no matcher: `pre_tool` runs for every tool, so the command itself hands Duolo only the one that
//! asks the user (`request_permission`) and is otherwise a shell that ends at once.
//!
//! A user's command for an event is kept: a single one becomes a list with Duolo's after it. The table's other
//! lines are left as they are; a value Duolo changes is rewritten on its own line(s), its comments inside dropped.

use std::path::Path;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use super::{edit, Format, HookEvent, HookTarget, Placed, MARK};
use crate::trust::retrying;

/// Its only tool that waits on the user.
const ASKS: &str = "request_permission";

#[derive(Debug)]
pub(crate) struct Jcode;

impl Jcode {
    /// The command for `event`: the event as JSON (`{"hook_event_name", "session_id", "payload"}`) piped into
    /// Duolo's `command`.
    fn command(command: &str, event: &str) -> String {
        let send = format!(
            "{{ printf '{{\"hook_event_name\":\"%s\",\"session_id\":\"%s\",\"payload\":%s}}' \
             \"$JCODE_HOOK_EVENT\" \"$JCODE_HOOK_SESSION_ID\" \"${{JCODE_HOOK_PAYLOAD:-null}}\" | {{ {command}; }}; }}"
        );
        let script = if event == "pre_tool" {
            // Read its input first, as it waits for that; hand over only the tool that asks.
            format!(
                "cat >/dev/null; case \"$JCODE_HOOK_PAYLOAD\" in *'\"tool_name\":\"{ASKS}\"'*) {send};; esac; exit 0"
            )
        } else {
            format!("{send}; exit 0")
        };
        edit::sh_c(&script)
    }
}

impl Format for Jcode {
    fn hooks(&self, command: &str, events: &[HookTarget]) -> serde_json::Map<String, Value> {
        events.iter().map(|(event, _)| (event.to_string(), json!(Self::command(command, event)))).collect()
    }

    fn parse(&self, event: &Value) -> Option<HookEvent> {
        let payload = &event["payload"];
        let name = payload["event"].as_str().or(event["hook_event_name"].as_str())?;
        let session = payload["session_id"].as_str().or(event["session_id"].as_str()).filter(|s| !s.is_empty());
        match name {
            "session_start" => session.map(|id| HookEvent::Session(id.to_string())),
            "pre_tool" if payload["tool_name"].as_str() == Some(ASKS) => {
                // Its input is the tool's arguments as a JSON string.
                let input = payload["tool_input"].as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
                let target = input
                    .as_ref()
                    .and_then(|i| ["intent", "reason", "action", "command"].iter().find_map(|k| i[*k].as_str()))
                    .map(|s| s.lines().next().unwrap_or_default().chars().take(160).collect())
                    .unwrap_or_default();
                Some(HookEvent::Approval { tool: ASKS.into(), target })
            }
            _ => None,
        }
    }

    fn install(&self, file: &Path, command: &str, events: &[HookTarget]) -> Result<Vec<Placed>> {
        if cfg!(windows) {
            // Its commands run without a shell, and Duolo's is a POSIX shell script.
            return Ok(Vec::new());
        }
        let hooks = self.hooks(command, events);
        retrying(|| {
            let before = edit::read(file)?;
            let text = merge(file, &before, &hooks)?;
            edit::write(file, &before, &text)
        })?;
        Ok(hooks
            .iter()
            .map(|(event, entry)| Placed { event: event.clone(), group: 0, handler: 0, entry: entry.clone() })
            .collect())
    }
}

fn is_ours(command: &str) -> bool {
    command.contains(MARK)
}

/// `text` (a `config.toml`) with Duolo's command for each event of `hooks` in its `[hooks]` table.
fn merge(file: &Path, text: &str, hooks: &serde_json::Map<String, Value>) -> Result<String> {
    let table: toml::Table = text.parse().with_context(|| format!("{} is not TOML", file.display()))?;
    let current = match table.get("hooks") {
        None => None,
        Some(toml::Value::Table(hooks)) => Some(hooks),
        Some(_) => bail!("hooks in {} is not a table", file.display()),
    };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    if lines.last().is_some_and(|l| !l.ends_with('\n')) {
        let last = lines.len() - 1;
        lines[last].push('\n');
    }
    let header = lines.iter().position(|l| l.trim() == "[hooks]");
    if current.is_some() && header.is_none() {
        // Written another way (`hooks.x = …`, an inline table): left as it is.
        bail!("the hooks table in {} is not a [hooks] section", file.display());
    }
    let header = match header {
        Some(at) => at,
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push("\n".into());
            }
            lines.push("[hooks]\n".into());
            lines.len() - 1
        }
    };
    for (event, mine) in hooks {
        let mine = mine.as_str().unwrap_or_default();
        let value = match current.and_then(|h| h.get(event)) {
            None => toml::Value::String(mine.into()),
            Some(toml::Value::String(theirs)) if is_ours(theirs) => toml::Value::String(mine.into()),
            Some(toml::Value::String(theirs)) => toml::Value::Array(vec![theirs.clone().into(), mine.into()]),
            Some(toml::Value::Array(list)) => {
                let mut list = list.clone();
                match list.iter().position(|c| c.as_str().is_some_and(is_ours)) {
                    Some(at) => list[at] = mine.into(),
                    None => list.push(mine.into()),
                }
                toml::Value::Array(list)
            }
            Some(_) => bail!("hooks.{event} in {} is not a command", file.display()),
        };
        // Its event names are bare keys.
        let line = format!("{event} = {value}\n");
        let end = lines[header + 1..]
            .iter()
            .position(|l| l.trim_start().starts_with('['))
            .map_or(lines.len(), |i| header + 1 + i);
        match assignment(&lines, header + 1, end, event) {
            Some((from, to)) => {
                if current.and_then(|h| h.get(event)) != Some(&value) {
                    lines.splice(from..to, [line]);
                }
            }
            None => lines.insert(header + 1, line),
        }
    }
    let out = lines.concat();
    // What it wrote must read back as the same file with Duolo's commands.
    let check: toml::Table = out.parse().context("merged hooks are not TOML")?;
    let mut expected = table.clone();
    expected.remove("hooks");
    let mut got = check.clone();
    got.remove("hooks");
    anyhow::ensure!(got == expected, "merging the hooks changed another part of {}", file.display());
    Ok(out)
}

/// The lines `from..to` of the assignment to `key` in `lines[start..end]`: from its line to where its value ends
/// (a list may go on over more lines).
fn assignment(lines: &[String], start: usize, end: usize, key: &str) -> Option<(usize, usize)> {
    let from = (start..end).find(|&i| {
        let line = lines[i].trim_start();
        let rest = line
            .strip_prefix(key)
            .or_else(|| line.strip_prefix(&format!("\"{key}\"")))
            .or_else(|| line.strip_prefix(&format!("'{key}'")));
        rest.is_some_and(|r| r.trim_start().starts_with('='))
    })?;
    (from..end).find_map(|to| {
        let fragment = lines[from..=to].concat();
        fragment.parse::<toml::Table>().ok().filter(|t| t.contains_key(key)).map(|_| (from, to + 1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_leaves_the_configuration_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let events = [("session_start", None), ("pre_tool", None)];
        assert!(Jcode.install(&file, MARK, &events).unwrap().is_empty());
        assert!(!file.exists());
        let user = "[hooks]\nsession_start = \"notify.exe\"\n";
        std::fs::write(&file, user).unwrap();
        assert!(Jcode.install(&file, MARK, &events).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), user);
    }

    #[cfg(not(windows))]
    fn hooks_of(text: &str) -> toml::Table {
        text.parse::<toml::Table>().unwrap()["hooks"].as_table().unwrap().clone()
    }

    #[cfg(not(windows))]
    #[test]
    fn duolos_commands_join_the_users() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let user = "model = \"m\"\n\n[hooks]\n# mine\nsession_start = \"notify.sh\"\npre_tool = [\n  \"gate.sh\", # a gate\n]\npre_tool_timeout_ms = 500\n\n[ui]\ntheme = \"dark\"\n";
        std::fs::write(&file, user).unwrap();
        let command = format!("{MARK} old");
        let events = [("session_start", None), ("pre_tool", None)];
        Jcode.install(&file, &command, &events).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let hooks = hooks_of(&text);
        let start = hooks["session_start"].as_array().unwrap();
        assert_eq!(start[0].as_str(), Some("notify.sh"));
        assert!(start[1].as_str().unwrap().contains(MARK));
        let pre = hooks["pre_tool"].as_array().unwrap();
        assert_eq!((pre.len(), pre[0].as_str()), (2, Some("gate.sh")));
        assert_eq!(hooks["pre_tool_timeout_ms"].as_integer(), Some(500));
        assert!(text.contains("# mine\n") && text.contains("[ui]\ntheme = \"dark\"\n"));
        assert!(dir.path().join("config.toml.duolo-backup").exists());

        // Newer: written over in place, nothing added.
        Jcode.install(&file, &format!("{MARK} new"), &events).unwrap();
        let hooks = hooks_of(&std::fs::read_to_string(&file).unwrap());
        let pre = hooks["pre_tool"].as_array().unwrap();
        assert_eq!(pre.len(), 2);
        assert!(pre[1].as_str().unwrap().contains(&format!("{MARK} new")));
        let once = std::fs::read_to_string(&file).unwrap();
        Jcode.install(&file, &format!("{MARK} new"), &events).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), once, "unchanged");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_new_hooks_table_and_files_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        Jcode.install(&file, MARK, &[("session_start", None)]).unwrap();
        assert!(hooks_of(&std::fs::read_to_string(&file).unwrap())["session_start"].as_str().unwrap().contains(MARK));

        std::fs::write(&file, "hooks.session_start = \"x\"\n").unwrap();
        assert!(Jcode.install(&file, MARK, &[("session_start", None)]).is_err());
        std::fs::write(&file, "not toml [").unwrap();
        assert!(Jcode.install(&file, MARK, &[("session_start", None)]).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not toml [");
    }

    /// Runs the command as jcode would (its variables set) with a stand-in for Duolo's program.
    #[cfg(unix)]
    #[test]
    fn the_command_hands_over_only_what_duolo_uses() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let run = |event: &str, payload: &str| {
            let _ = std::fs::remove_file(&out);
            let command = Jcode::command(&format!("cat > '{}'", out.display()), event);
            let script = command.strip_prefix("sh -c ").unwrap();
            let status = duolo_core::process::command("sh")
                .args(["-c", &format!("eval {script}")])
                .env("JCODE_HOOK_EVENT", event)
                .env("JCODE_HOOK_SESSION_ID", "s1")
                .env("JCODE_HOOK_PAYLOAD", payload)
                .stdin(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success());
            std::fs::read_to_string(&out).ok().map(|t| serde_json::from_str::<Value>(&t).unwrap())
        };
        let start = run("session_start", r#"{"event":"session_start","session_id":"s1"}"#).unwrap();
        assert_eq!(Jcode.parse(&start), Some(HookEvent::Session("s1".into())));
        let ask = r#"{"event":"pre_tool","session_id":"s1","tool_name":"request_permission","tool_input":"{\"intent\":\"Push to main\"}"}"#;
        let asked = run("pre_tool", ask).unwrap();
        assert_eq!(Jcode.parse(&asked), Some(HookEvent::Approval { tool: ASKS.into(), target: "Push to main".into() }));
        assert_eq!(run("pre_tool", r#"{"event":"pre_tool","tool_name":"bash","tool_input":"{}"}"#), None);
    }

    /// Orca's fixtures (`jcode-events.test.ts`).
    #[test]
    fn jcode_events() {
        let end = json!({"hook_event_name": "turn_end", "session_id": "session_jc_1",
            "payload": {"event": "turn_end", "session_id": "session_jc_1", "status": "error", "error": "provider returned 529 overloaded"}});
        assert_eq!(Jcode.parse(&end), None);
        let start = json!({"hook_event_name": "session_start", "session_id": "session_jc_1", "payload": null});
        assert_eq!(Jcode.parse(&start), Some(HookEvent::Session("session_jc_1".into())));
    }
}
