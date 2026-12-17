//! Background reviews by agents that declare no read-only review command (`[review]`), so that any agent can review.
//!
//! - One with an ACP chat mode reviews over that: nobody has to answer it, it may read, and what it asks to change is
//!   refused ([`duolo_chat::Spec::read_only`]).
//! - Any other runs in a terminal nobody sees, with the permission it has for writing, and leaves its conclusion in a
//!   file: what is on the screen is not read (docs/agent-compat.md).
//!
//! Either way it works in the review's throwaway copy. What it changes there is thrown away with the copy, but unlike
//! `[review]` its tools are its own: see the section on reviews in docs/agents.md.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use duolo_agent::{ChatLaunch, Home, Plugin, Start};
use duolo_chat::{Chat, Entry, Protocol, Spec, Update};
use duolo_core::{t, AgentRole, Permission, Review};
use duolo_pty::{AgentState, Rules, Session, SessionSpec, Size};

/// The file a reviewer in a terminal writes its conclusion to, in the copy.
pub(crate) const CONCLUSION_FILE: &str = "DUOLO_CONCLUSION.md";
/// The last line of that file: without it the reviewer is still writing.
const END: &str = "[END OF REVIEW]";

/// Added to the prompt of a reviewer in a terminal.
const CONCLUSION_IN_FILE: &str = "Nobody reads your replies here, so write the complete review, in the format above, \
to the file `DUOLO_CONCLUSION.md` in the current folder. It is the only file you may create there. Write it once, when \
you are done, and make `[END OF REVIEW]` its last line. Don't ask questions: nobody can answer.";

/// Waiting this long for an answer, the reviewer gets none: nobody sees its terminal.
const ASKING: Duration = Duration::from_secs(20);
/// Between pasting the prompt and Enter, for agents that would take an Enter right after it as part of the paste.
const ENTER_DELAY: Duration = Duration::from_millis(500);

/// How the agent is run.
#[derive(Debug, Clone)]
pub(crate) enum How {
    Chat(ChatLaunch),
    Terminal { permission: Permission, args: Vec<String> },
}

/// An agent that reviews without a `[review]` command.
#[derive(Debug, Clone)]
pub(crate) struct Interactive {
    pub(crate) plugin: Plugin,
    pub(crate) how: How,
    /// The user's variables for this kind of agent and the account's.
    pub(crate) env: Vec<(String, String)>,
    pub(crate) env_remove: Vec<String>,
    /// Where it keeps its data, to note that the copy is trusted.
    pub(crate) home: Home,
    /// The task's repository.
    pub(crate) repo: PathBuf,
}

/// One that is running.
pub(crate) enum Live {
    Chat {
        chat: Chat,
        sent: bool,
        answer: Option<String>,
    },
    Terminal {
        session: Session,
        paste: Option<String>,
        pasted: Option<Instant>,
        asking: Option<Instant>,
        file: PathBuf,
    },
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Chat { .. } => "Live::Chat",
            Self::Terminal { .. } => "Live::Terminal",
        })
    }
}

/// What a look at it found.
#[derive(Debug)]
pub(crate) enum Step {
    Working,
    Done(String),
    /// Why it stopped, as it said it, and the error it reported.
    Failed {
        said: String,
        error: Option<String>,
    },
}

impl Interactive {
    pub(crate) fn program(&self) -> &str {
        match &self.how {
            How::Chat(launch) => &launch.program,
            How::Terminal { .. } => self.plugin.command(),
        }
    }

    pub(crate) fn start(&self, copy: &Path, prompt: &str) -> anyhow::Result<Live> {
        // Not noted, it may ask, and the review says that it did.
        let _ = self.plugin.trust(&self.home, copy, &self.repo);
        match &self.how {
            How::Chat(launch) => {
                // Asked about everything, so that what isn't reading can be refused: some never ask by default.
                let asks = self.plugin.permission_env(Permission::Ask).clone();
                let chat = Chat::spawn(Spec {
                    protocol: Protocol::Acp,
                    program: launch.program.clone(),
                    args: launch.args.clone(),
                    env: launch.env.iter().cloned().chain(self.env.iter().cloned()).chain(asks).collect(),
                    env_remove: self.env_remove.clone(),
                    cwd: copy.to_path_buf(),
                    prompt: Some(prompt.to_string()),
                    permission: Permission::Own,
                    read_only: true,
                    ..Spec::default()
                })?;
                Ok(Live::Chat { chat, sent: false, answer: None })
            }
            How::Terminal { permission, args } => {
                let prompt = format!("{prompt}\n\n{CONCLUSION_IN_FILE}");
                // As a writer: read-only, it couldn't write its conclusion.
                let launch = self.plugin.launch(Start {
                    role: AgentRole::Writer,
                    resume: false,
                    session: None,
                    hooks: None,
                    prompt: Some(&prompt),
                    instructions: None,
                    permission: *permission,
                    args,
                });
                let screen = self.plugin.screen();
                let session = Session::spawn(SessionSpec {
                    program: launch.program,
                    args: launch.args,
                    cwd: copy.to_path_buf(),
                    env: launch.env.into_iter().chain(self.env.iter().cloned()).collect(),
                    env_remove: self.env_remove.clone(),
                    size: Size::new(40, 120),
                    rules: Rules { approval: screen.approval.clone(), busy: screen.busy.clone() },
                    on_output: None,
                })?;
                let file = copy.join(CONCLUSION_FILE);
                Ok(Live::Terminal { session, paste: launch.paste, pasted: None, asking: None, file })
            }
        }
    }

    /// Once the copy is gone.
    pub(crate) fn finished(&self, copy: &Path) {
        let _ = self.plugin.forget_trust(&self.home, copy);
    }
}

impl Live {
    /// Looks at how far it is; `heard` gets what it said and did since the last look.
    pub(crate) fn step(&mut self, heard: &mut dyn FnMut(Entry)) -> Step {
        match self {
            Self::Chat { chat, sent, answer } => {
                // Before the updates: what it said last is there by the time it is idle.
                let status = chat.status();
                let mut error = None;
                for update in chat.take_updates() {
                    match update {
                        Update::Sent { .. } => *sent = true,
                        Update::Failed(kind) => error = Some(kind),
                        Update::Entry(entry) => {
                            if let Entry::Agent(text) = &entry {
                                keep_conclusion(answer, text);
                            }
                            heard(entry);
                        }
                        Update::Session(_) | Update::History(_) => {}
                    }
                }
                let over = match status {
                    duolo_chat::Status::Exited { .. } => true,
                    duolo_chat::Status::Idle => *sent || !chat.logins().is_empty(),
                    _ => false,
                };
                if let Some(said) = chat.error().filter(|_| over || error.is_some()) {
                    return Step::Failed { said, error };
                }
                match answer.take_if(|_| over) {
                    Some(answer) => Step::Done(answer),
                    None if over || error.is_some() => Step::Failed { said: String::new(), error },
                    None => Step::Working,
                }
            }
            Self::Terminal { session, paste, pasted, asking, file } => {
                let written = std::fs::read_to_string(&*file).unwrap_or_default();
                if let Some(conclusion) = written.trim_end().strip_suffix(END) {
                    return Step::Done(conclusion.trim().to_string());
                }
                let state = session.state();
                if let AgentState::Exited(_) = state {
                    // Done without the last line; or it never got to the conclusion, and its screen may say why.
                    if !written.trim().is_empty() {
                        return Step::Done(written.trim().to_string());
                    }
                    return Step::Failed { said: last_lines(&session.tail(40)), error: None };
                }
                if state == AgentState::NeedsInput || session.shows_dialog() {
                    if asking.get_or_insert_with(Instant::now).elapsed() >= ASKING {
                        return Step::Failed { said: t("review.askedNobody"), error: None };
                    }
                    return Step::Working;
                }
                *asking = None;
                if paste.is_some() && session.is_ready_for_input() {
                    let text = paste.take().unwrap_or_default();
                    if session.paste(&text).is_ok() {
                        *pasted = Some(Instant::now());
                    }
                } else if pasted.take_if(|at| at.elapsed() >= ENTER_DELAY).is_some() {
                    let _ = session.write(b"\r");
                }
                Step::Working
            }
        }
    }

    pub(crate) fn stop(&mut self) {
        match self {
            Self::Chat { chat, .. } => chat.stop(),
            Self::Terminal { session, .. } => session.stop(),
        }
    }
}

/// Its last message is its conclusion, unless an earlier one has the verdict and this one doesn't ("Let me know…").
fn keep_conclusion(answer: &mut Option<String>, text: &str) {
    let concludes = |text: &str| Review::new(0, true, text.to_string()).verdict() != duolo_core::Verdict::Unknown;
    let text = text.trim();
    if !text.is_empty() && (concludes(text) || !answer.as_deref().is_some_and(concludes)) {
        *answer = Some(text.to_string());
    }
}

fn last_lines(screen: &str) -> String {
    let lines: Vec<&str> = screen.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(4)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_verdict_is_the_conclusion_not_the_small_talk_around_it() {
        let mut answer = None;
        for text in ["Let me look.", "[ISSUES 1] 1 P0\n1. [P0] a.rs:1 — Breaks", "Let me know if you want more."] {
            keep_conclusion(&mut answer, text);
        }
        assert!(answer.unwrap().starts_with("[ISSUES 1]"));
        let mut answer = None;
        keep_conclusion(&mut answer, "Looks fine.");
        keep_conclusion(&mut answer, "Ready.");
        assert_eq!(answer.unwrap(), "Ready.", "a custom prompt may ask for no verdict");
    }
}
