//! Agents the user adds in Settings → Agents: any command-line agent Duolo has no adapter for. Written as an
//! ordinary user plugin (`~/.duolo/agents/<id>/agent.toml`, docs/agents.md), so it works like one: a basic adapter
//! that starts the command, hands it the first message and, when given, the arguments that stop it asking.

use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use serde::Deserialize;

use crate::manifest::{Manifest, PromptVia};

/// The first line of a manifest written here: only those are offered for removal in Settings.
const MARK: &str = "# Added in Duolo's Settings → Agents.";

/// Where removed agents are kept (a folder without `agent.toml`, so it is not read as a plugin).
const REMOVED: &str = ".removed";

/// What the user fills in.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAgent {
    pub name: String,
    /// The command line that starts it, e.g. `acli rovodev run`: the program, then arguments (quotes group words).
    pub command: String,
    pub prompt: PromptVia,
    /// For [`PromptVia::Flag`]: the option joined to the first message, e.g. `--prompt=`.
    #[serde(default)]
    pub prompt_flag: String,
    /// The arguments that make it ask for nothing (`--yolo`); empty when it has none.
    #[serde(default)]
    pub full_access: String,
}

/// Writes the agent into `dir` (`~/.duolo/agents`) under an id made from its name that `taken` says is free,
/// and returns that id.
pub fn add(dir: &Path, agent: &CustomAgent, taken: impl Fn(&str) -> bool) -> Result<String> {
    let words = split(&agent.command);
    ensure!(!agent.name.trim().is_empty() && !words.is_empty(), "a name and a command are needed");
    let base = slug(&agent.name);
    let id = (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .find(|id| !taken(id) && !dir.join(id).exists())
        .expect("some id is free");
    let mut table = toml::Table::new();
    table.insert("schema".into(), crate::manifest::SCHEMA.into());
    table.insert("id".into(), id.clone().into());
    table.insert("name".into(), agent.name.trim().into());
    table.insert("command".into(), words[0].clone().into());
    let mut start = toml::Table::new();
    if words.len() > 1 {
        start.insert("args".into(), words[1..].to_vec().into());
    }
    let prompt = match agent.prompt {
        PromptVia::Argument => "argument",
        PromptVia::Flag => "flag",
        PromptVia::Paste => "paste",
    };
    start.insert("prompt".into(), prompt.into());
    if agent.prompt == PromptVia::Flag {
        start.insert("prompt_flag".into(), agent.prompt_flag.trim().into());
    }
    table.insert("start".into(), start.into());
    let full = split(&agent.full_access);
    if !full.is_empty() {
        let mut permissions = toml::Table::new();
        permissions.insert("full".into(), full.into());
        table.insert("permissions".into(), permissions.into());
    }
    let text = format!("{MARK}\n{}", toml::to_string(&table)?);
    // What is written must read back as a plugin, or it would only show up as a mistake at the next start.
    Manifest::parse(&text)?;
    let folder = dir.join(&id);
    std::fs::create_dir_all(&folder).with_context(|| format!("cannot create {}", folder.display()))?;
    let temp = folder.join("agent.toml.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, folder.join("agent.toml"))?;
    Ok(id)
}

/// Whether the agent with this id was added in Settings (and so may be removed there).
pub fn is_custom(dir: &Path, id: &str) -> bool {
    std::fs::read_to_string(dir.join(id).join("agent.toml")).is_ok_and(|text| text.starts_with(MARK))
}

/// Removes an agent added in Settings: its folder moves to `dir/.removed/`, not deleted, so nothing the user
/// wrote into it is lost. Tasks that used it keep their record and show its id.
pub fn remove(dir: &Path, id: &str) -> Result<PathBuf> {
    ensure!(is_custom(dir, id), "{id} was not added in Settings");
    let kept = dir.join(REMOVED);
    std::fs::create_dir_all(&kept)?;
    let to = (1..).map(|n| kept.join(format!("{id}-{n}"))).find(|p| !p.exists()).expect("some name is free");
    std::fs::rename(dir.join(id), &to)?;
    Ok(to)
}

/// An id from a name: lowercase letters, digits and dashes (`Rovo Dev` → `rovo-dev`).
fn slug(name: &str) -> String {
    let mut id = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    let id = id.trim_matches('-');
    if id.is_empty() {
        "agent".into()
    } else {
        id.into()
    }
}

/// Words of a command line; double or single quotes keep spaces in one word.
fn split(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.get_or_insert_with(String::new).push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_with(String::new);
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (None, c) => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(name: &str, command: &str, prompt: PromptVia) -> CustomAgent {
        CustomAgent {
            name: name.into(),
            command: command.into(),
            prompt,
            prompt_flag: String::new(),
            full_access: String::new(),
        }
    }

    #[test]
    fn written_as_a_plugin_the_registry_reads() {
        let dir = tempfile::tempdir().unwrap();
        let mut rovo = agent("Rovo Dev", "acli rovodev run", PromptVia::Paste);
        rovo.full_access = "--yolo".into();
        let id = add(dir.path(), &rovo, |_| false).unwrap();
        assert_eq!(id, "rovo-dev");
        let (registry, problems) = crate::Registry::load(&duolo_core::Config::default(), dir.path());
        assert!(problems.is_empty(), "{problems:?}");
        let plugin = registry.get(&duolo_core::AgentKind(id.clone())).unwrap();
        assert_eq!((plugin.name(), plugin.command()), ("Rovo Dev", "acli"));
        let launch = plugin.launch(crate::Start {
            role: duolo_core::AgentRole::Writer,
            resume: false,
            session: None,
            hooks: None,
            prompt: Some("fix it"),
            instructions: None,
            permission: duolo_core::Permission::Full,
            args: &[],
        });
        assert_eq!(launch.args, ["rovodev", "run", "--yolo"]);
        assert_eq!(launch.paste.as_deref(), Some("fix it"));
        assert!(is_custom(dir.path(), &id));
    }

    #[test]
    fn ids_do_not_replace_another_agent() {
        let dir = tempfile::tempdir().unwrap();
        let taken = |id: &str| id == "claude";
        assert_eq!(add(dir.path(), &agent("Claude", "my-claude", PromptVia::Argument), taken).unwrap(), "claude-2");
        assert_eq!(add(dir.path(), &agent("Claude", "my-claude", PromptVia::Argument), taken).unwrap(), "claude-3");
        assert_eq!(add(dir.path(), &agent("我的 Agent", "x", PromptVia::Argument), taken).unwrap(), "agent");
        assert!(add(dir.path(), &agent(" ", "x", PromptVia::Argument), taken).is_err());
        assert!(add(dir.path(), &agent("X", "  ", PromptVia::Argument), taken).is_err());
    }

    #[test]
    fn a_prompt_flag_and_quoted_words() {
        let dir = tempfile::tempdir().unwrap();
        let mut mine = agent("Mine", "\"/Apps/My Agent/bin/agent\" --tui", PromptVia::Flag);
        mine.prompt_flag = "--prompt=".into();
        mine.full_access = "--allow '*'".into();
        let id = add(dir.path(), &mine, |_| false).unwrap();
        let (registry, _) = crate::Registry::load(&duolo_core::Config::default(), dir.path());
        let plugin = registry.get(&duolo_core::AgentKind(id)).unwrap();
        assert_eq!(plugin.command(), "/Apps/My Agent/bin/agent");
        assert_eq!(plugin.permission_args(duolo_core::Permission::Full), ["--allow", "*"]);
    }

    #[test]
    fn removing_keeps_the_folder_aside() {
        let dir = tempfile::tempdir().unwrap();
        let id = add(dir.path(), &agent("Mine", "mine", PromptVia::Paste), |_| false).unwrap();
        let kept = remove(dir.path(), &id).unwrap();
        assert!(kept.join("agent.toml").is_file() && !dir.path().join(&id).exists());
        let (registry, problems) = crate::Registry::load(&duolo_core::Config::default(), dir.path());
        assert!(problems.is_empty() && registry.get(&duolo_core::AgentKind(id.clone())).is_err());
        // Only what was added in Settings goes: a plugin the user wrote stays.
        std::fs::create_dir(dir.path().join("own")).unwrap();
        std::fs::write(
            dir.path().join("own/agent.toml"),
            "schema = 1\nid = \"own\"\nname = \"Own\"\ncommand = \"own\"\n",
        )
        .unwrap();
        assert!(remove(dir.path(), "own").is_err());
    }
}
