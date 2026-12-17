//! Resume an existing conversation in its own folder. No checkout, setup shell or new-task prompt hooks.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{ensure, Result};
use duolo_agent::{Entry, HistoricalSession};
use duolo_core::{
    paths::same_folder, AgentKind, EventKind, ProjectId, Settings, Speaker, State, Surface, Task, TaskId, UserError,
};

use super::{lock, Engine, TaskOptions};

pub fn history_agents(engine: &Mutex<Engine>) -> Vec<(String, String)> {
    let agents = lock(engine).available_agents();
    let candidates: Vec<_> = agents.iter().filter(|p| p.supports_history() && p.is_installed()).collect();
    std::thread::scope(|scope| {
        let checks: Vec<_> = candidates
            .into_iter()
            .map(|plugin| {
                scope
                    .spawn(move || crate::env::agent_usable(plugin).then(|| (plugin.id().into(), plugin.name().into())))
            })
            .collect();
        checks.into_iter().filter_map(|handle| handle.join().ok().flatten()).collect()
    })
}

fn read(
    engine: &Mutex<Engine>,
    project: &ProjectId,
    repo: Option<PathBuf>,
    kind: &AgentKind,
    wanted: Option<&str>,
) -> Result<(PathBuf, Vec<HistoricalSession>)> {
    let (root, plugin, home, remove) = {
        let engine = lock(engine);
        let root = engine.state().project(project).ok_or(UserError::ProjectNotFound)?.root.clone();
        let plugin = engine.available_agent(kind)?.clone();
        let settings = Settings::load(&engine.paths().settings_file()).unwrap_or_default();
        let home = engine.live.home.with_vars(plugin.start_env().into_iter().chain(settings.env_for(&kind.0)));
        let home = plugin.home_for(&home, &engine.chosen_account(kind));
        (root, plugin, home, engine.agents().env_remove())
    };
    let folder = match repo {
        Some(path) => {
            crate::engine::check_repo_in(&root, &path)?;
            path
        }
        None => root.clone(),
    };
    ensure!(folder.is_dir() && crate::env::agent_usable(&plugin), UserError::SessionUnavailable);
    let rows = plugin.history(&folder, &home, remove, wanted)?;
    let engine = lock(engine);
    ensure!(engine.state().project(project).is_some_and(|p| p.root == root), UserError::ProjectNotFound);
    Ok((folder, rows))
}

fn folder_tasks<'a>(state: &'a State, folder: &'a Path) -> impl Iterator<Item = &'a Task> {
    state.tasks.iter().filter(move |t| same_folder(&t.worktree, folder))
}

fn owner(state: &State, folder: &Path, kind: &AgentKind, id: &str) -> Option<TaskId> {
    folder_tasks(state, folder)
        .find(|t| t.agents.iter().chain(&t.retired).any(|a| &a.kind == kind && a.session.as_deref() == Some(id)))
        .map(|t| t.id)
}

pub fn session_history(
    engine: &Mutex<Engine>,
    project: &ProjectId,
    repo: Option<PathBuf>,
    kind: &AgentKind,
) -> Result<Vec<HistoricalSession>> {
    let (folder, mut rows) = read(engine, project, repo, kind, None)?;
    let engine = lock(engine);
    let taken: std::collections::HashSet<_> = folder_tasks(engine.state(), &folder)
        .flat_map(|t| t.agents.iter().chain(&t.retired))
        .filter(|a| &a.kind == kind)
        .filter_map(|a| a.session.as_deref())
        .collect();
    rows.retain(|row| !taken.contains(row.id.as_str()));
    Ok(rows)
}

pub fn import_session(
    engine: &Mutex<Engine>,
    project: &ProjectId,
    repo: Option<PathBuf>,
    kind: &AgentKind,
    id: &str,
) -> Result<TaskId> {
    let chosen_repo = repo.is_some();
    let (folder, mut rows) = read(engine, project, repo, kind, Some(id))?;
    let row = rows.pop().ok_or(UserError::SessionUnavailable)?;
    let mut engine = lock(engine);
    let project = engine.state().project(project).ok_or(UserError::ProjectNotFound)?.clone();
    ensure!(engine.available_agent(kind)?.supports_history(), UserError::SessionUnavailable);
    if let Some(task) = owner(engine.state(), &folder, kind, id) {
        return Ok(task);
    }
    let opts = TaskOptions { title: Some(duolo_core::text::derive_title(&row.title)), ..Default::default() };
    let mut task = engine.prepare_in_place(folder.clone(), &project, "", kind.clone(), None, &opts)?.task;
    if chosen_repo {
        task.repo = Some(folder.clone());
    }
    let writer = &mut task.agents[0];
    writer.launched = true;
    writer.imported = true;
    writer.session = Some(row.id);
    writer.surface = Surface::Terminal;
    let task_id = task.id;
    let added = engine.update(|state| {
        ensure!(state.project(&project.id).is_some_and(|p| p.root == project.root), UserError::ProjectNotFound);
        if let Some(existing) = owner(state, &folder, kind, id) {
            return Ok(existing);
        }
        state.tasks.push(task);
        Ok(task_id)
    })?;
    if added == task_id {
        engine.share_sessions(task_id);
        engine.record_renamed(task_id, true);
        for entry in row.messages {
            let (speaker, text) = match entry {
                Entry::User(text) => (Speaker::User, text),
                Entry::Agent(text) => (Speaker::Agent, text),
                Entry::Tool { .. } => continue,
            };
            engine.record(task_id, EventKind::Message { agent: 0, speaker, text, transform: None, images: Vec::new() });
        }
    }
    Ok(added)
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::{
        fs,
        time::{Duration, Instant},
    };

    use super::*;
    use crate::engine::tests::engine_with_repo;

    #[test]
    fn import_resumes_exactly_once_in_place_and_keeps_the_original_files() {
        let (dir, engine, project) = engine_with_repo();
        let root = engine.state().project(&project).unwrap().root.clone();
        let paths = engine.paths().clone();
        drop(engine);
        fs::write(
            dir.path().join("home/config.toml"),
            r#"
[agents.codex]
command = "sh"
args = ["-c", "echo \"$@\" >> started; exit 2", "agent"]
"#,
        )
        .unwrap();
        let mut engine = Engine::open(paths).unwrap();
        engine.set_project_setup(&project, Some("echo unwanted")).unwrap();
        engine.set_agent_home(dir.path().to_owned());
        let day = dir.path().join(".codex/sessions/2020/01/01");
        fs::create_dir_all(&day).unwrap();
        let file = day.join("rollout-2020-original.jsonl");
        let meta = serde_json::json!({"type":"session_meta","payload":{"id":"original","cwd":root,"source":"cli"}});
        let log = format!("{meta}\n")
            + r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"Fix invoices"}]}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"Added tests"}]}}
"#;
        fs::write(&file, &log).unwrap();
        let kind = AgentKind("codex".into());
        let engine = Mutex::new(engine);
        let import = |id| import_session(&engine, &project, None, &kind, id);
        assert!(import("--last").is_err());
        assert!(import("not-found").is_err());
        assert!(session_history(&engine, &project, Some(dir.path().to_owned()), &kind).is_err());
        assert_eq!(session_history(&engine, &project, None, &kind).unwrap().len(), 1);
        let id = import("original").unwrap();
        assert_eq!(import("original").unwrap(), id);
        assert!(session_history(&engine, &project, None, &kind).unwrap().is_empty());
        let mut engine = lock(&engine);
        let t = engine.state().task(id).unwrap();
        assert!(t.in_place && t.branch.is_empty() && t.prompt.is_empty());
        assert_eq!(t.worktree, root);
        assert_eq!(t.title, "Fix invoices");
        assert_eq!(t.agents.len(), 1);
        assert!(engine.handoff_text(t, "Transfer").unwrap().contains("Added tests"));
        let key = engine.writer_key(id).unwrap();
        engine.start_agent(key).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while engine.session_mut(key).unwrap().poll_exit().is_none() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(engine.retry_failed_resumes().is_empty());
        let args = fs::read_to_string(root.join("started")).unwrap();
        assert!(args.contains("resume original") && !args.contains("Fix invoices"), "{args}");
        assert_eq!(engine.state().task(id).unwrap().agents[0].session.as_deref(), Some("original"));
        engine.close_task(id).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), log);
        assert!(root.join("started").exists());
    }

    #[test]
    fn imported_task_queues_first_message_after_cli_handoff() {
        let (dir, engine, project) = engine_with_repo();
        let root = engine.state().project(&project).unwrap().root.clone();
        let paths = engine.paths().clone();
        drop(engine);
        fs::write(
            dir.path().join("home/config.toml"),
            r#"
[agents.codex]
command = "sh"
args = ["-c", "cat", "agent"]

[agents.claude]
command = "sh"
args = ["-c", "printf '\\033[?2004h> \\033]7501;state=idle\\033\\\\'; while IFS= read -r line; do printf '%s\\n' \"$line\" >> received; done", "agent"]
session_id_args = []
"#,
        )
        .unwrap();
        let mut engine = Engine::open(paths).unwrap();
        engine.set_agent_home(dir.path().to_owned());
        let day = dir.path().join(".codex/sessions/2020/01/01");
        fs::create_dir_all(&day).unwrap();
        let meta = serde_json::json!({"type":"session_meta","payload":{"id":"imp1","cwd":root,"source":"cli"}});
        let log = format!(
            "{meta}\n{{\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":[{{\"text\":\"Fix tax\"}}]}}}}\n"
        );
        fs::write(day.join("rollout-2020-imp1.jsonl"), log).unwrap();

        let engine = Mutex::new(engine);
        let id = import_session(&engine, &project, None, &AgentKind("codex".into()), "imp1").unwrap();
        let mut engine = lock(&engine);
        // Switching while the imported agent is not running leaves the new writer unlaunched (CLI handoff).
        let next = engine.switch_writer(id, AgentKind("claude".into())).unwrap();
        assert!(!engine.state().task(id).unwrap().agent(next.agent).unwrap().launched);
        engine.send_message(id, "Check edge case").unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            engine.poll_events();
            if fs::read_to_string(root.join("received")).is_ok_and(|s| s.contains("Check edge case")) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let received = fs::read_to_string(root.join("received")).unwrap_or_default();
        assert!(received.contains("Check edge case"), "queued message was lost: {received:?}");
        assert!(engine.state().task(id).unwrap().prompt.is_empty());
        engine.close_task(id).unwrap();
    }

    #[test]
    fn pinned_watcher_rebinds_after_session_start_clear_hook() {
        let (dir, engine, project) = engine_with_repo();
        let root = engine.state().project(&project).unwrap().root.clone();
        let paths = engine.paths().clone();
        drop(engine);

        let hook = dir.path().join("hook.sh");
        fs::write(&hook, "f=\"$DUOLO_HOOK_DIR/$(date +%s)$$-$1.json\"; cat > \"$f.tmp\" && mv \"$f.tmp\" \"$f\"\n")
            .unwrap();
        let script = format!(
            "printf '%s' '{{\"hook_event_name\":\"SessionStart\",\"session_id\":\"new-2\",\"source\":\"clear\"}}' | sh {} 1; cat",
            hook.display()
        );
        fs::write(
            dir.path().join("home/config.toml"),
            format!(
                "[agents.claude]\ncommand = \"sh\"\nargs = [\"-c\", {script:?}, \"agent\"]\nsession_id_args = []\n"
            ),
        )
        .unwrap();
        duolo_core::process::remember("sh", &["--version".to_string()], "2.1.300 (Claude Code)");

        let mut engine = Engine::open(paths).unwrap();
        engine.set_agent_home(dir.path().to_owned());
        engine.set_hook_program(hook);

        let folder_name = root.display().to_string().replace(['/', '\\', '_', '.'], "-");
        let sessions_dir = dir.path().join(".claude/projects").join(&folder_name);
        fs::create_dir_all(&sessions_dir).unwrap();
        let old_file = sessions_dir.join("old-1.jsonl");
        let old_line = serde_json::json!({"cwd": root, "type": "user", "message": {"content": "Old task"}});
        fs::write(&old_file, format!("{old_line}\n")).unwrap();

        let engine = Mutex::new(engine);
        let id = import_session(&engine, &project, None, &AgentKind("claude".into()), "old-1").unwrap();
        let mut engine = lock(&engine);
        let key = engine.writer_key(id).unwrap();
        engine.start_agent(key).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            engine.poll_events();
            if engine.state().task(id).unwrap().agents[0].session.as_deref() == Some("new-2") {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(engine.state().task(id).unwrap().agents[0].session.as_deref(), Some("new-2"));

        // Polling again must not write the old pinned id back over the cleared session id.
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(30));
            engine.poll_events();
            assert_eq!(engine.state().task(id).unwrap().agents[0].session.as_deref(), Some("new-2"));
        }

        // Writing a new entry to the cleared session file must be picked up by the rebound watcher.
        let new_line = serde_json::json!({
            "cwd": root,
            "timestamp": "2099-01-01T00:00:00Z",
            "type": "assistant",
            "message": {"content": [{"type": "text", "text": "Fresh after clear"}]}
        });
        fs::write(sessions_dir.join("new-2.jsonl"), format!("{new_line}\n")).unwrap();

        let mut saw_fresh = false;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if engine.poll_events().iter().any(|e| {
                matches!(&e.kind, EventKind::Message { speaker: Speaker::Agent, text, .. } if text == "Fresh after clear")
            }) {
                saw_fresh = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(saw_fresh, "rebound watcher should read messages from the cleared session");
        assert_eq!(engine.state().task(id).unwrap().agents[0].session.as_deref(), Some("new-2"));
        engine.close_task(id).unwrap();
    }

    #[test]
    fn import_in_sub_repo_keeps_repo_and_trusts_that_folder() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("shop");
        let api = workspace.join("api");
        let web = workspace.join("web");
        for repo in [&api, &web] {
            fs::create_dir_all(repo).unwrap();
            let status = std::process::Command::new("git").args(["init", "-q"]).current_dir(repo).status().unwrap();
            assert!(status.success());
        }
        fs::create_dir_all(dir.path().join("home")).unwrap();
        fs::write(
            dir.path().join("home/config.toml"),
            "[agents.codex]\ncommand = \"sh\"\nargs = [\"-c\", \"cat\", \"agent\"]\n",
        )
        .unwrap();
        let mut engine = Engine::open(duolo_core::Paths::at(dir.path().join("home"))).unwrap();
        engine.set_agent_home(dir.path().to_owned());
        let project = engine.add_project(&workspace).unwrap();

        let day = dir.path().join(".codex/sessions/2021/02/03");
        fs::create_dir_all(&day).unwrap();
        let meta = serde_json::json!({"type":"session_meta","payload":{"id":"sub-1","cwd":api,"source":"cli"}});
        let log = format!(
            "{meta}\n{{\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":[{{\"text\":\"Fix api\"}}]}}}}\n"
        );
        fs::write(day.join("rollout-2021-sub-1.jsonl"), log).unwrap();

        let engine = Mutex::new(engine);
        let id = import_session(&engine, &project, Some(api.clone()), &AgentKind("codex".into()), "sub-1").unwrap();
        let mut engine = lock(&engine);
        let task = engine.state().task(id).unwrap().clone();
        assert!(task.in_place);
        assert_eq!(task.worktree, api);
        assert_eq!(task.repo.as_deref(), Some(api.as_path()));

        let key = engine.writer_key(id).unwrap();
        engine.start_agent(key).unwrap();
        let trust_cfg = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        assert!(trust_cfg.contains(&api.display().to_string()), "should trust sub-repo: {trust_cfg}");
        assert!(
            !trust_cfg.contains(&format!("[projects.{:?}]", workspace.display().to_string())),
            "should not trust parent root instead of sub-repo: {trust_cfg}"
        );
        fs::write(api.join("keep.txt"), "keep").unwrap();
        engine.close_task(id).unwrap();
        assert!(api.join("keep.txt").exists());
    }

    #[test]
    fn same_session_id_in_different_folders_imports_independently_and_missing_pi_record_refuses_start() {
        let dir = tempfile::tempdir().unwrap();
        let shop_a = dir.path().join("shop-a");
        let shop_b = dir.path().join("shop-b");
        fs::create_dir_all(&shop_a).unwrap();
        fs::create_dir_all(&shop_b).unwrap();
        fs::create_dir_all(dir.path().join("home")).unwrap();
        fs::write(
            dir.path().join("home/config.toml"),
            "[agents.pi]\ncommand = \"sh\"\nargs = [\"-c\", \"echo spawned >> spawned; cat\", \"agent\"]\n",
        )
        .unwrap();
        let mut engine = Engine::open(duolo_core::Paths::at(dir.path().join("home"))).unwrap();
        engine.set_agent_home(dir.path().to_owned());
        let proj_a = engine.add_project(&shop_a).unwrap();
        let proj_b = engine.add_project(&shop_b).unwrap();

        let write_pi = |folder: &Path, title: &str| -> PathBuf {
            let trimmed = folder.display().to_string();
            let dir_name = format!("--{}--", trimmed.trim_start_matches(['/', '\\']).replace(['/', '\\', ':'], "-"));
            let file = dir.path().join(".pi/agent/sessions").join(dir_name).join("1700_billing.jsonl");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            let head = serde_json::json!({"type":"session","id":"billing","cwd":folder});
            let msg = serde_json::json!({"type":"message","message":{"role":"user","content":title}});
            fs::write(&file, format!("{head}\n{msg}\n")).unwrap();
            file
        };
        let file_a = write_pi(&shop_a, "Billing A");
        let _file_b = write_pi(&shop_b, "Billing B");

        let pi = AgentKind("pi".into());
        let engine = Mutex::new(engine);
        let task_a = import_session(&engine, &proj_a, None, &pi, "billing").unwrap();
        // Same session id in another folder must still be listed and import into its own task.
        let rows_b = session_history(&engine, &proj_b, None, &pi).unwrap();
        assert_eq!(rows_b.len(), 1);
        assert_eq!(rows_b[0].id, "billing");
        let task_b = import_session(&engine, &proj_b, None, &pi, "billing").unwrap();
        assert_ne!(task_a, task_b);

        // Removing Pi's record must refuse starting instead of silently creating a fresh session via `--session-id`.
        fs::remove_file(&file_a).unwrap();
        let mut engine = lock(&engine);
        let key_a = engine.writer_key(task_a).unwrap();
        let err = engine.start_agent(key_a).unwrap_err();
        assert_eq!(err.downcast_ref::<UserError>(), Some(&UserError::SessionUnavailable));
        assert!(!shop_a.join("spawned").exists());
    }

    #[test]
    fn history_agents_and_import_enforce_minimum_version() {
        use std::os::unix::fs::PermissionsExt;

        let (dir, engine, project) = engine_with_repo();
        let root = engine.state().project(&project).unwrap().root.clone();
        let paths = engine.paths().clone();
        drop(engine);

        let old_cli = dir.path().join("old-codex");
        fs::write(&old_cli, "#!/bin/sh\necho 'codex-cli 0.10.0'\n").unwrap();
        let mut perms = fs::metadata(&old_cli).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&old_cli, perms).unwrap();

        fs::write(
            dir.path().join("home/config.toml"),
            format!("[agents.codex]\ncommand = {:?}\n", old_cli.display().to_string()),
        )
        .unwrap();
        let mut engine = Engine::open(paths).unwrap();
        engine.set_agent_home(dir.path().to_owned());

        let day = dir.path().join(".codex/sessions/2020/01/01");
        fs::create_dir_all(&day).unwrap();
        let meta = serde_json::json!({"type":"session_meta","payload":{"id":"v1","cwd":root,"source":"cli"}});
        fs::write(day.join("rollout-2020-v1.jsonl"), format!("{meta}\n")).unwrap();

        let checks = crate::check_environment(engine.config(), engine.agents());
        assert!(!checks.iter().find(|c| c.agent == "codex").unwrap().ok);

        let engine = Mutex::new(engine);
        assert!(!history_agents(&engine).iter().any(|(id, _)| id == "codex"));
        let err = session_history(&engine, &project, None, &AgentKind("codex".into())).unwrap_err();
        assert_eq!(err.downcast_ref::<UserError>(), Some(&UserError::SessionUnavailable));
    }
}
