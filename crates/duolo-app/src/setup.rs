//! One-click install, update and sign-in of agents (see `duolo_engine::start_setup`): the screen goes to the UI, and
//! the user can type in it (paste an authorization code). One runs at a time; when it ends a `setup-exit` event says
//! which run it was (the UI only takes the one it started), and the UI checks the environment again.
//!
//! Installing goes in this order (docs/design/agent-auto-setup.md): Duolo fixes what it can itself (the Node an npm
//! package needs, with its own Node when the user's can't; a mirror when npm's registry can't be reached), then
//! another agent on this computer may install it (`fix`), and last the user can copy what happened to their own AI
//! (`setup_ai_prompt`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use duolo_core::{process, t, tf, AgentKind, UserError};
use duolo_engine::install::{self, Cause, Managed, NodeNeed, NPM_MIRROR};
use duolo_engine::{
    helpers, npm_install_of, start_fix, start_login_command, start_setup, Account, AccountSource, InstallWith,
    OutputSink, Registry, Session, SetupStep, Size,
};
use duolo_host::agent_path;
use duolo_plugin_host::node;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, OrInternal, Res};

/// The event a run ends with: `{ "run", "success", "cause"?, "retried", "detail"?, "helpers" }` (see [`Outcome`]).
const EXIT_EVENT: &str = "setup-exit";
/// The most of a run's output kept, to recognize why it failed and to tell an AI.
const KEEP_OUTPUT: usize = 64 * 1024;
/// Lines of output given to an AI.
const PROMPT_LINES: usize = 60;
/// The Node mirror tried when nodejs.org can't be reached (the archive is checked against the same SHA-256).
const NODE_MIRROR: &str = "https://npmmirror.com/mirrors/node";

/// The run going on, and its terminal once it has one (not while Node is checked or downloaded).
type Running = Arc<Mutex<Option<(u64, Option<Session>)>>>;

/// The install or sign-in running, and which run it is (a newer run takes over; the older one's thread then gives up).
#[derive(Debug, Default)]
pub struct Setup {
    running: Running,
    next: AtomicU64,
    /// What the last install printed, by agent: told to the agent or AI that fixes it when it failed, or its command
    /// still can't be found.
    failed: Arc<Mutex<Option<(String, String)>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// 开始的这一次：第几次，登录到新账号时还有新账号的文件夹（登录没成功时界面用它删掉）。
#[derive(Debug, serde::Serialize)]
pub struct SetupRun {
    run: u64,
    account: Option<String>,
}

/// How a run ended, for the UI.
#[derive(Debug, Default, Clone, serde::Serialize)]
struct Outcome {
    success: bool,
    /// Why it failed, when known: `nodeMissing`, `nodeTooOld`, `nodeUnfixable`, `nodeDownload`, `permission`,
    /// `network`.
    #[serde(skip_serializing_if = "Option::is_none")]
    cause: Option<&'static str>,
    /// Whether Duolo tried what fixes that cause (its own Node, the mirror) before giving up.
    retried: bool,
    /// What goes with the cause: the Node it needs, what went wrong downloading.
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    /// Agents on this computer that could install it instead.
    helpers: Vec<String>,
}

impl Outcome {
    fn done(success: bool) -> Self {
        Self { success, ..Self::default() }
    }

    fn failed(cause: &'static str, detail: Option<String>) -> Self {
        Self { success: false, cause: Some(cause), retried: true, detail, helpers: Vec::new() }
    }
}

/// The terminal's output: to the UI, and kept to read why it failed.
#[derive(Clone)]
struct Output {
    channel: Channel<InvokeResponseBody>,
    kept: Arc<Mutex<VecDeque<u8>>>,
    /// Anything shown yet.
    shown: Arc<AtomicBool>,
}

impl Output {
    /// Where a program started in a terminal of `size` writes. Windows' terminals (ConPTY) draw as if the screen
    /// were empty, from its top: what is shown already is scrolled up out of the way first, or the program would
    /// write over it.
    fn sink(&self, size: Size) -> OutputSink {
        if cfg!(windows) && self.shown.load(Ordering::Relaxed) {
            let clear = format!("{}\x1b[H", "\r\n".repeat(usize::from(size.rows)));
            let _ = self.channel.send(InvokeResponseBody::Raw(clear.into_bytes()));
        }
        let this = self.clone();
        Box::new(move |bytes: &[u8]| this.write(bytes))
    }

    fn write(&self, bytes: &[u8]) {
        self.shown.store(true, Ordering::Relaxed);
        let _ = self.channel.send(InvokeResponseBody::Raw(bytes.to_vec()));
        let mut kept = lock(&self.kept);
        kept.extend(bytes);
        let over = kept.len().saturating_sub(KEEP_OUTPUT);
        kept.drain(..over);
    }

    /// A line from Duolo itself, set apart from the command's own output.
    fn say(&self, text: &str) {
        self.write(format!("\r\n\x1b[36m==> {}\x1b[0m\r\n", text.replace('\n', "\r\n")).as_bytes());
    }

    fn text(&self) -> String {
        install::plain_text(lock(&self.kept).make_contiguous())
    }

    fn clear(&self) {
        lock(&self.kept).clear();
    }
}

/// Starts installing (`step` is `install`), updating (`update`) or signing in (`login`) `agent`, signing in the
/// way task `task`'s chat-mode writer offered (`chatLogin`, its method `method`), or having agent `helper` install it
/// (`fix`). One still running is ended first. Signing in, `account` is the account (see `Account::id`), `new` a new
/// one; none: the default account.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn setup_start(
    app: AppHandle,
    state: State<'_, AppState>,
    agent: String,
    step: String,
    account: Option<String>,
    task: Option<u64>,
    method: Option<String>,
    helper: Option<String>,
    rows: u16,
    cols: u16,
    on_data: Channel<InvokeResponseBody>,
) -> Res<SetupRun> {
    let step = match step.as_str() {
        "install" => SetupStep::Install,
        "update" => SetupStep::Update,
        "chatLogin" => SetupStep::ChatLogin,
        "fix" => SetupStep::Fix,
        _ => SetupStep::Login,
    };
    let size = Size::new(rows.max(4), cols.max(20));
    let kind = AgentKind(agent);
    let (account, added) = {
        let engine = state.engine();
        engine.available_agent(&kind)?;
        match account.as_deref() {
            None | Some("") => (None, None),
            Some("new") => {
                let dir = engine.new_account_dir(&kind)?;
                let added = dir.display().to_string();
                (Some(Account { dir: Some(dir), source: AccountSource::Duolo }), Some(added))
            }
            Some(id) => {
                let found = engine.accounts_of(&kind)?.into_iter().find(|a| a.id() == id);
                (Some(found.ok_or(UserError::AccountNotFound)?), None)
            }
        }
    };
    let chat_login = match (step, task, method) {
        (SetupStep::ChatLogin, Some(task), Some(method)) => {
            Some(state.engine().chat_login_command(duolo_core::TaskId(task), &method)?)
        }
        (SetupStep::ChatLogin, ..) => return Err(UserError::CommandNotFound { program: kind.0.clone() }.into()),
        _ => None,
    };
    let helper = match (step, helper) {
        (SetupStep::Fix, Some(helper)) => Some(AgentKind(helper)),
        (SetupStep::Fix, None) => return Err(UserError::CommandNotFound { program: kind.0.clone() }.into()),
        _ => None,
    };
    let setup = &state.setup;
    let id = setup.next.fetch_add(1, Ordering::Relaxed);
    if let Some((_, Some(mut old))) = lock(&setup.running).replace((id, None)) {
        old.stop();
    }
    let output = Output { channel: on_data, kept: Arc::default(), shown: Arc::default() };
    let run = Run { app: app.clone(), id, running: Arc::clone(&setup.running), output, size };
    let failed = Arc::clone(&setup.failed);
    std::thread::spawn(move || {
        let outcome = match (step, chat_login, helper) {
            (SetupStep::ChatLogin, Some(command), _) => {
                let agents = run.agents();
                start_login_command(&agents, command, run.size, run.output.sink(run.size))
                    .map_err(|e| e.to_string())
                    .and_then(|session| run.wait(session).ok_or_default())
            }
            (SetupStep::Fix, _, Some(helper)) => run.fix(&kind, &helper, &failed),
            (SetupStep::Install | SetupStep::Update, ..) => run.install(&kind, step, account.as_ref(), &failed),
            _ => {
                let agents = run.agents();
                start_setup(
                    &agents,
                    &kind,
                    step,
                    account.as_ref(),
                    run.size,
                    run.output.sink(run.size),
                    &InstallWith::default(),
                )
                .map_err(|e| e.to_string())
                .and_then(|session| run.wait(session).ok_or_default())
            }
        };
        let mut outcome = match outcome {
            Ok(outcome) => outcome,
            // Stopped, or a newer run took over: nobody waits for this one.
            Err(cancelled) if cancelled.is_empty() => return,
            Err(err) => {
                run.output.say(&err);
                Outcome::done(false)
            }
        };
        if !run.current() {
            return;
        }
        // Who else could install it, should it still be missing (the UI checks); only agents the user hasn't turned
        // off.
        if matches!(step, SetupStep::Install | SetupStep::Update | SetupStep::Fix) {
            let engine = run.app.state::<AppState>();
            let (agents, writer) = {
                let engine = engine.engine();
                (engine.available_agents(), engine.config().writer.clone())
            };
            outcome.helpers = helpers(&agents, &writer, &kind).into_iter().map(|k| k.0).collect();
        }
        // A newer run may have started meanwhile: its slot (and terminal) stays.
        {
            let mut running = lock(&run.running);
            if running.as_ref().is_none_or(|(id, _)| *id != run.id) {
                return;
            }
            running.take();
        }
        let mut event = serde_json::to_value(&outcome).unwrap_or_default();
        event["run"] = id.into();
        let _ = app.emit(EXIT_EVENT, event);
    });
    Ok(SetupRun { run: id, account: added })
}

/// Turns "stopped" (None) into an empty error, which ends the run without telling the UI.
trait OrDefault {
    fn ok_or_default(self) -> Result<Outcome, String>;
}

impl OrDefault for Option<Outcome> {
    fn ok_or_default(self) -> Result<Outcome, String> {
        self.ok_or_else(String::new)
    }
}

/// One run of the setup window.
struct Run {
    app: AppHandle,
    id: u64,
    running: Running,
    output: Output,
    size: Size,
}

impl Run {
    fn agents(&self) -> Registry {
        self.app.state::<AppState>().engine().agents().clone()
    }

    fn current(&self) -> bool {
        lock(&self.running).as_ref().is_some_and(|(id, _)| *id == self.id)
    }

    /// Runs `session` until it exits: its outcome; None when it was stopped or replaced.
    fn wait(&self, session: Session) -> Option<Outcome> {
        {
            let mut running = lock(&self.running);
            match running.as_mut() {
                Some((id, slot)) if *id == self.id => *slot = Some(session),
                _ => {
                    let mut session = session;
                    session.stop();
                    return None;
                }
            }
        }
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let mut running = lock(&self.running);
            let Some((current, Some(session))) = running.as_mut() else { return None };
            if *current != self.id {
                return None;
            }
            if let Some(exit) = session.poll_exit() {
                *running = Some((self.id, None));
                return Some(Outcome::done(exit.success));
            }
        }
    }

    /// Installs or updates, fixing what Duolo can on the way (see the module's comment).
    fn install(
        &self,
        kind: &AgentKind,
        step: SetupStep,
        account: Option<&Account>,
        failed: &Mutex<Option<(String, String)>>,
    ) -> Result<Outcome, String> {
        let agents = self.agents();
        let paths = self.app.state::<AppState>().engine().paths().clone();
        let plugin = agents.get(kind).map_err(|e| e.to_string())?;
        let npm = npm_install_of(&agents, kind);
        let mut with = InstallWith::default();
        if let Some(npm) = &npm {
            // Installed by Duolo before: updated the same way, never by the user's npm.
            let ours = process::find(plugin.command()).is_some_and(|p| p.starts_with(agent_path::managed_bin(&paths)));
            if ours {
                with.managed = Some(match self.managed(&paths) {
                    Ok(managed) => managed,
                    Err(err) => return Ok(self.download_failed(&err)),
                });
            } else if step == SetupStep::Install {
                self.output.say(&t("setup.checkingNode"));
                let ranges = install::node_ranges(&npm.packages);
                match install::node_need(install::user_node().as_deref(), &ranges) {
                    NodeNeed::Met => {}
                    need if install::meets(node::AGENTS_VERSION, &ranges) => {
                        self.output.say(&match need {
                            NodeNeed::TooOld { have, need } => {
                                tf("setup.nodeTooOldUsingOwn", &[("have", &have), ("need", &need)])
                            }
                            _ => t("setup.nodeMissingUsingOwn"),
                        });
                        with.managed = Some(match self.managed(&paths) {
                            Ok(managed) => managed,
                            Err(err) => return Ok(self.download_failed(&err)),
                        });
                    }
                    NodeNeed::TooOld { need, .. } | NodeNeed::Missing { need } => {
                        *lock(failed) = Some((kind.0.clone(), self.output.text()));
                        return Ok(Outcome::failed("nodeUnfixable", Some(need)));
                    }
                }
            }
        }
        let (mut tried_own, mut tried_mirror) = (with.managed.is_some(), false);
        loop {
            if !self.current() {
                return Err(String::new());
            }
            self.output.clear();
            let session = start_setup(&agents, kind, step, account, self.size, self.output.sink(self.size), &with)
                .map_err(|e| e.to_string())?;
            let outcome = self.wait(session).ok_or_default()?;
            let printed = self.output.text();
            // Kept when it succeeds too: the command may still not be found, and what it printed says where it went.
            *lock(failed) = Some((kind.0.clone(), install::last_lines(&printed, PROMPT_LINES)));
            if outcome.success {
                self.installed(&with);
                return Ok(outcome);
            }
            let cause = install::diagnose(&printed);
            // Only npm run by Duolo takes the mirror: an update runs the agent's own command otherwise.
            let mirror_applies = step == SetupStep::Install || with.managed.is_some();
            match (cause, &npm) {
                (Some(Cause::NodeMissing | Cause::NodeTooOld | Cause::Permission), Some(_)) if !tried_own => {
                    self.output.say(&t(match cause {
                        Some(Cause::Permission) => "setup.permissionUsingOwn",
                        _ => "setup.nodeMissingUsingOwn",
                    }));
                    with.managed = Some(match self.managed(&paths) {
                        Ok(managed) => managed,
                        Err(err) => return Ok(self.download_failed(&err)),
                    });
                    tried_own = true;
                }
                (Some(Cause::Network), Some(_)) if !tried_mirror && mirror_applies => {
                    self.output.say(&tf("setup.tryingMirror", &[("mirror", &NPM_MIRROR)]));
                    with.registry = Some(NPM_MIRROR.into());
                    tried_mirror = true;
                }
                (Some(cause), _) => {
                    let name = match cause {
                        Cause::NodeMissing => "nodeMissing",
                        Cause::NodeTooOld => "nodeTooOld",
                        Cause::Permission => "permission",
                        Cause::Network => "network",
                    };
                    // Said as it is when nothing could be tried (not npm, or no mirror for this command).
                    let retried = if cause == Cause::Network { tried_mirror } else { tried_own };
                    return Ok(Outcome { retried, ..Outcome::failed(name, None) });
                }
                (None, _) => return Ok(outcome),
            }
        }
    }

    fn download_failed(&self, err: &str) -> Outcome {
        self.output.say(err);
        Outcome::failed("nodeDownload", None)
    }

    /// Duolo's own Node for agents, downloaded the first time; where it installs with it.
    fn managed(&self, paths: &duolo_core::paths::Paths) -> Result<Managed, String> {
        let runtime = paths.runtime();
        if let Some(found) = node::installed_version(&runtime, node::AGENTS_VERSION) {
            return Ok(agent_path::managed(paths, found));
        }
        let dist = node::Dist::for_agents().ok_or_else(|| node::InstallError::Unsupported.message())?;
        let mb = |bytes: u64| format!("{:.1}", bytes as f64 / 1e6);
        self.output.say(&tf("setup.downloadingNode", &[("version", &node::AGENTS_VERSION), ("size", &mb(dist.size))]));
        let mut shown = 0u64;
        let mut progress = |done: u64, total: u64| {
            if done >= shown + 2_000_000 || done == total {
                shown = done;
                self.output.write(format!("\r    {} / {} MB", mb(done), mb(total)).as_bytes());
            }
        };
        let fetch = node::HttpFetch;
        let found = match node::install(&runtime, &dist, &dist.url(), &fetch, &mut progress) {
            Err(node::InstallError::Download(_)) => {
                self.output.say(&tf("setup.tryingMirror", &[("mirror", &NODE_MIRROR)]));
                node::install(&runtime, &dist, &dist.url_from(Some(NODE_MIRROR)), &fetch, &mut progress)
            }
            other => other,
        };
        self.output.write(b"\r\n");
        match found {
            Ok(path) => Ok(agent_path::managed(paths, path)),
            Err(err) => Err(tf("setup.nodeDownloadFailed", &[("detail", &err.message())])),
        }
    }

    /// After an install that worked: the commands Duolo installed go where the user's terminal finds them, and what
    /// the install script changed is read again.
    fn installed(&self, with: &InstallWith) {
        if let Some(managed) = &with.managed {
            match managed.write_commands() {
                Ok(_) => match agent_path::add_to_user_path(&managed.bin) {
                    Ok(true) => {
                        self.output.say(&tf("setup.addedToPath", &[("dir", &managed.bin.display().to_string())]))
                    }
                    Ok(false) => {}
                    Err(err) => self.output.say(&tf(
                        "setup.addToPathFailed",
                        &[("dir", &managed.bin.display().to_string()), ("detail", &err.to_string())],
                    )),
                },
                Err(err) => self.output.say(&err.to_string()),
            }
        }
        agent_path::refresh_path();
    }

    /// `helper` installs `kind`, told what failed; then what it installed is looked for.
    fn fix(
        &self,
        kind: &AgentKind,
        helper: &AgentKind,
        failed: &Mutex<Option<(String, String)>>,
    ) -> Result<Outcome, String> {
        let agents = self.agents();
        let prompt = fix_prompt(&agents, kind, failed);
        let dir = self.app.state::<AppState>().engine().paths().root().join("setup-help");
        let session = start_fix(&agents, helper, &prompt, &dir, self.size, self.output.sink(self.size))
            .map_err(|e| e.to_string())?;
        let outcome = self.wait(session).ok_or_default()?;
        agent_path::refresh_path();
        Ok(outcome)
    }
}

/// What to tell an agent or AI so it can install `kind`: the command, what it printed when it failed, this computer.
fn fix_prompt(agents: &Registry, kind: &AgentKind, failed: &Mutex<Option<(String, String)>>) -> String {
    let plugin = agents.get(kind).ok();
    let name = plugin.as_ref().map_or_else(|| kind.0.clone(), |p| p.name().to_string());
    let command = plugin.as_ref().map_or_else(|| kind.0.clone(), |p| p.command().to_string());
    let install =
        plugin.as_ref().map(|p| p.install().to_string()).filter(|c| !c.is_empty()).unwrap_or_else(|| "-".into());
    let output = lock(failed).as_ref().filter(|(agent, _)| *agent == kind.0).map(|(_, o)| o.clone());
    let system = format!("{} {} ({})", platform_name(), std::env::consts::ARCH, std::env::consts::OS);
    let node = install::user_node().unwrap_or_else(|| "-".into());
    // Windows has no sudo or shell profile: what to ask before is its own there.
    tf(
        if cfg!(windows) { "setup.fixPromptWindows" } else { "setup.fixPrompt" },
        &[
            ("agent", &name),
            ("install", &install),
            ("command", &command),
            ("system", &system),
            ("node", &node),
            ("output", &output.unwrap_or_else(|| "-".into())),
        ],
    )
}

fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

/// What to paste into the user's own AI to install `agent` (the same as an agent on this computer is told).
#[tauri::command]
pub async fn setup_ai_prompt(state: State<'_, AppState>, agent: String) -> Res<String> {
    let agents = state.engine().agents().clone();
    let failed = Arc::clone(&state.setup.failed);
    tauri::async_runtime::spawn_blocking(move || fix_prompt(&agents, &AgentKind(agent), &failed)).await.or_internal()
}

/// 现在登录了没有（登录过程中界面隔一会儿问一次）：`account` 是登录的账号，没有时是默认账号。不知道时为 null。
#[tauri::command]
pub async fn setup_signed_in(state: State<'_, AppState>, agent: String, account: Option<String>) -> Res<Option<bool>> {
    let agents = state.engine().agents().clone();
    let kind = AgentKind(agent);
    tauri::async_runtime::spawn_blocking(move || match account.filter(|a| !a.is_empty()) {
        None => duolo_engine::signed_in(&agents, &kind),
        Some(dir) => {
            let account = Account { dir: Some(dir.into()), source: AccountSource::Duolo };
            duolo_engine::account_status(&agents, &kind, &account).signed_in
        }
    })
    .await
    .or_internal()
}

/// 用户在终端里输入的（粘贴授权码、按回车）。
#[tauri::command]
pub fn setup_write(state: State<'_, AppState>, data: String) -> Res<()> {
    if let Some((_, Some(session))) = lock(&state.setup.running).as_mut() {
        session.write(data.as_bytes())?;
    }
    Ok(())
}

#[tauri::command]
pub fn setup_resize(state: State<'_, AppState>, rows: u16, cols: u16) -> Res<()> {
    if let Some((_, Some(session))) = lock(&state.setup.running).as_mut() {
        session.resize(Size::new(rows.max(4), cols.max(20)))?;
    }
    Ok(())
}

/// Cancels: ends the whole process tree. While Node is checked or downloaded, the run stops once that is done (a
/// finished download is kept for next time).
#[tauri::command]
pub fn setup_stop(state: State<'_, AppState>) {
    if let Some((_, Some(mut session))) = lock(&state.setup.running).take() {
        session.stop();
    }
}
