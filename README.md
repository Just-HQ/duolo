<p align="center"><img src="crates/duolo-app/icons/128x128@2x.png" width="96" height="96" alt=""></p>

<h1 align="center">Duolo</h1>

<p align="center"><b>Every coding agent on your computer, run from one place.</b><br>Claude Code, Codex, Gemini CLI, GitHub Copilot and 12 more, side by side, with the subscriptions you already pay for.<br>One writes, another reviews, and Duolo Bot keeps every task moving.<br>Native Rust, not Electron: a 12–33 MB download that stays out of your agents' way.</p>

<p align="center">
  <a href="https://github.com/OtterMind/duolo/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/OtterMind/duolo"></a>
  <a href="https://github.com/OtterMind/duolo/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/OtterMind/duolo/actions/workflows/ci.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue.svg"></a>
</p>

<p align="center"><a href="https://duolo.ottermind.cn">Website</a> · <a href="#install">Install</a> · <a href="#why-duolo">Why Duolo</a> · <a href="#coming-from-orca-or-t3-code">Coming from Orca or T3 Code?</a> · <a href="docs/guide.md">Guide</a> · <a href="README.zh-CN.md">简体中文</a></p>

<p align="center"><img src="docs/images/duolo.png" width="900" alt="Duolo: tasks with their state in the sidebar, Claude Code in the main pane and a Codex review of its changes"></p>

Duolo is a desktop app for running coding agents in parallel. Every task gets its own git branch and worktree with the agent's real CLI inside. A second model reviews the work, and one bot can run all of it for you. Everything runs on your computer with your own accounts. macOS, Windows and Linux, plus apps for [iPhone](https://apps.apple.com/us/app/duolo/id6839929556) and [Android](https://play.google.com/store/apps/details?id=io.duolo.app).

## Why Duolo

### All your agents, in one place

- **Any agent, the real one.** 16 are built in: Claude Code, Codex, Gemini CLI, GitHub Copilot, OpenCode, Grok, Qwen Code, Kimi Code, goose, Cline and more. Add any other with [one file](docs/agents.md). Each runs as itself, in its own terminal or in a chat view of the same session.
- **Every task side by side.** Each task has its own branch and worktree, so agents never step on each other or on your checkout. Watch up to six at once.
- **One row tells you who needs you.** Agents report their own state, so Duolo doesn't have to guess from the screen. Each task's row says running, waiting for you, done or failed, and `⌥↓` jumps to the next one that needs you. Agents start without stopping at trust or update prompts.
- **Mix agents in one task.** Claude writes, Codex reviews, and Gemini takes over halfway. You can also fork a task so two agents try it in parallel. Switch back and each agent picks up its own conversation.
- **Drive it from anywhere.** From your desk, your phone, by voice, from the `duolo` command line, or from a terminal UI over SSH. They all work with the same tasks.

### One writes, another reviews

You don't have to read every diff yourself. Any agent can review another's work, read-only, in a throwaway copy that includes uncommitted changes. Findings come numbered, P0 (breaks once merged) to P2, and go back to the writer in one click. The writer answers each one: fixed, or not changing and why. You decide the ones it declined. The next round checks the fixes and what changed since, without reopening what was settled. When you're happy, merge or open a pull request from the same window.

### One bot for all your tasks

Pinned at the top of the sidebar, Duolo Bot is where you start. Tell it what you want, across all your projects. It splits the work into tasks, keeping dependent steps in one task, picks the agents and starts them, and tells you in one line who got what. Then it follows up: it sets itself wake-ups, checks on tasks when they stop, and comes back to you only when something needs a decision. Big plans wait for your approval. Merging, pushing, pull requests and installing plugins always do, and that rule is enforced in code, not left to the bot. It remembers how you like to work in a `memory.md` you can edit, and on your phone it's the first screen you see.

### Light enough to leave running

Duolo is a Rust core in a Tauri shell. It uses the system's own WebView instead of shipping a copy of Chromium. The download is 12 MB on Windows and 33 MB on a Mac (one build for Apple silicon and Intel). With ten Claude Code tasks open it uses about 170–270 MB of memory, a third of what Orca uses for the same tasks. The phone apps are native too: 10.5 MB on iPhone and 4.5 MB on Android. When the window is hidden, its animations, timers and screen updates stop, so the CPU and GPU go to your agents. Background checks, such as finding task folders whose build output takes disk space, are plain code and cost no tokens.

### And more

- **Voice that knows your code.** Press `⌥Space` and talk. Recognition knows the task's file names and code names, and joins names said in pieces ("use state" → `useState`). Works on your phone too.
- **Doesn't stop at a usage limit.** Sign in to several Claude or ChatGPT accounts. When one runs out, the task moves to the next and continues the same conversation.
- **Nothing gets lost.** Closing a task commits its uncommitted changes to its branch first. Merging never touches your own checkout if that could lose anything.
- **Your phone, end to end encrypted.** Check on tasks, answer agents, start new ones and open your dev server's page. The Duolo server only relays messages it can't read.
- **Automations.** Run things on a schedule. You can also just tell an agent "every weekday at 9, …".
- **14 languages** in the app, the command line, the terminal UI and the phone apps.

Every feature, shortcut and setting is in the [Guide](docs/guide.md).

## Coming from Orca or T3 Code?

[Orca](https://github.com/stablyai/orca) and [T3 Code](https://github.com/pingdotgg/t3code) are good open-source tools, and switching is cheap. All three run the agents' real CLIs with your own subscriptions, in git worktrees, with a phone app. Duolo can use the accounts you're already signed in to in Orca, and you can keep both installed while you try it.

| | Duolo | Orca | T3 Code |
|---|---|---|---|
| Download (macOS / Windows) | 33 MB / 12 MB | 262 MB / 208 MB | 249 MB / 415 MB |
| Built on | Rust and the system WebView | Electron | Electron |
| Memory with 10 Claude Code tasks | 170–270 MB | 770–810 MB | Not measured |
| Phone app (iPhone / Android) | 10.5 MB / 4.5 MB, native | 37.6 MB / 127 MB, React Native | 126.7 MB / 148 MB, React Native |
| A second model reviews the change, findings go back in one click | ✓ in rounds, until settled | You review the diff and comment on lines | You review the diff |
| One bot that runs tasks across all your projects | ✓ follows up, asks before anything leaves your computer | An orchestrator agent splits a job among workers | – |
| Voice input that knows the task's code names | ✓ automatic | Dictation with a vocabulary you maintain | – |
| Next account at a usage limit, same conversation | ✓ | Usage tracking and account switching | – |
| Terminal and chat views of the same session | ✓ | ✓ | – |
| Scheduled automations | ✓ | ✓ | – |
| Terminal UI and command line | ✓ | Command line | – |
| Agents on remote machines | – | SSH hosts, remote server, cloud VMs | Local network, Tailscale, T3 Connect |
| Bots in Slack, GitHub and Linear | – | ✓ | – |
| Web client | – | – | ✓ |

Download sizes are for Duolo 0.2.30 (universal Mac build), Orca 1.4.309 and T3 Code 0.1.16 (Apple silicon Mac build). Memory was measured on an Apple silicon Mac with [scripts/measure-resources.py](scripts/measure-resources.py): Duolo 0.2.32 and Orca 1.4.301, each started fresh with an empty data folder, ten tasks each running Claude Code that had answered one message, with the window in front, covered or hidden. Phone sizes are the App Store size and the universal APK on GitHub (Google Play downloads only the part for your phone, which is smaller for the React Native apps). Features are taken from each project's README and website in December 2026; "–" means we couldn't find it there. They move fast, so check their sites for the latest.

## Install

**macOS and Linux**, in a terminal:

```sh
curl -fsSL https://duolo.ottermind.cn/install.sh | sh
```

**Homebrew** (macOS):

```sh
brew install --cask ottermind/duolo/duolo
```

**Windows**, in PowerShell:

```powershell
irm https://duolo.ottermind.cn/install.ps1 | iex
```

The script picks the build for your system, checks it, installs the app and puts the `duolo` command on your PATH. You can also download a package (`.dmg`, `.exe`, `.msi`, `.AppImage`, `.deb`, `.rpm`) from the [latest release](https://github.com/OtterMind/duolo/releases/latest). Duolo updates itself.

**Phone:** get Duolo from the [App Store](https://apps.apple.com/us/app/duolo/id6839929556) or [Google Play](https://play.google.com/store/apps/details?id=io.duolo.app) (or the `.apk` in the latest release), then scan the QR code in Settings → Phone on your computer.

You also need git and at least one agent CLI. Duolo can install Claude Code and Codex for you and sign you in with your Claude or ChatGPT account. Install options, every package, a command-line-only install for servers, and building from source are in the [Guide](docs/guide.md#install).

## Quick start

1. **Add a project** (`⌘O`): open a folder, clone from GitHub, or pick a repository Duolo found on your computer.
2. **Describe the task** (`⌘N`): type or say what you want and press Enter. Duolo creates a branch and a worktree and starts the agent. Or tell Duolo Bot, and it starts the tasks for you.
3. **Review** (`⌘⇧R`): a second agent reviews the change and you send its findings back. Then open Changes to merge the branch or create a pull request.

From the command line:

```sh
cd ~/code/shop
duolo                                              # open Duolo with this repository
duolo new "Export orders as CSV, filter by date"   # create a task without opening the app
duolo new --issue 123                              # create a task from GitHub issue #123
duolo review 3 -r codex                            # have Codex review task 3
duolo handoff 3 --to gemini --fork                 # Gemini tries it in a new task; task 3 keeps going
duolo pr 3                                         # push task 3's branch and open a pull request
duolo tui                                          # terminal UI, handy over SSH
```

## Limitations

- Duolo is early. macOS gets the most use; Windows and Linux are compiled and tested in CI but haven't been used end to end on real machines.
- There is no separate daemon: quitting stops all agents (or keep Duolo running in the background), and their sessions resume when you reopen a task.
- OpenCode doesn't report its state yet, so its state is read from the screen and can lag.
- No agents on remote machines yet; use `duolo tui` over SSH on the machine itself.
- While agents run, Duolo recounts every task's changes with git every few seconds, which uses CPU even when nothing changed. A fix is under way.

## Contributing

Issues and pull requests are welcome. How the code is organized is in [docs/architecture.md](docs/architecture.md) (in Chinese). Before submitting, run:

```sh
(cd app && pnpm build)          # type check and language files
(cd app && pnpm test)           # layout tests run in WebKit: pnpm exec playwright install webkit, once
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
(cd server && pnpm check && pnpm test)   # if you changed the server; run docker compose up -d first
```

Conventions are in [AGENTS.md](AGENTS.md): all user-facing text must exist in all 14 languages, and the desktop app must work on all three systems.

## License

[MIT](LICENSE). Claude and Claude Code are trademarks of Anthropic, and Codex is a trademark of OpenAI. Duolo is an independent project and is not affiliated with either company, or with Orca or T3 Code.
