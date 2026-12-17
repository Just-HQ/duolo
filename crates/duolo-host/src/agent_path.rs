//! Where agents' commands are found, beyond the PATH Duolo started with (docs/design/agent-auto-setup.md).
//!
//! - macOS and Linux read the login shell (`shell_env`).
//! - Windows reads the PATH from the registry: a program installed while Duolo runs (it stays in the tray with its
//!   window closed) changes it there, and Duolo's own PATH never sees it. Also the usual install places (npm, Scoop,
//!   Volta…), as `shell_env` has its own.
//! - The commands of agents Duolo installed with its own Node (`duolo_engine::install::Managed`) are looked for
//!   everywhere, and their folder is put on the user's PATH, so they work in the user's own terminal too.

use std::io;
use std::path::{Path, PathBuf};

use duolo_core::paths::Paths;
use duolo_engine::install::Managed;

/// Where Duolo installs agents with its own Node, which is `node` (it may not be downloaded yet).
pub fn managed(paths: &Paths, node: PathBuf) -> Managed {
    Managed::in_runtime(&paths.runtime(), node)
}

/// The folder of the commands Duolo installed.
pub fn managed_bin(paths: &Paths) -> PathBuf {
    managed(paths, PathBuf::new()).bin
}

/// At start, before anything looks for an agent. What Duolo installed comes first, as on the user's PATH.
pub fn start(paths: &Paths) {
    duolo_core::process::add_first_search_dirs([managed_bin(paths)]);
    #[cfg(windows)]
    windows::refresh();
}

/// Looks for what was installed since: the login shell again on macOS and Linux (a few seconds), the registry on
/// Windows. Whether it was read. Never while holding the engine's lock.
pub fn refresh_path() -> bool {
    #[cfg(unix)]
    return crate::shell_env::refresh_path();
    #[cfg(windows)]
    {
        windows::refresh();
        true
    }
}

/// Only what is quick (the registry on Windows): before every environment check.
pub fn refresh_quick() {
    #[cfg(windows)]
    windows::refresh();
}

/// Puts `dir` on the PATH of the user's own terminals: their shell's profile on macOS and Linux, the user's `Path`
/// on Windows. Whether it was added (false when it is already there).
pub fn add_to_user_path(dir: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    return unix::add(&duolo_core::process::home_dir(), &std::env::var("SHELL").unwrap_or_default(), dir);
    #[cfg(windows)]
    return windows::add(dir);
}

#[cfg(unix)]
mod unix {
    use super::*;

    /// The profiles the user's shell reads when a terminal opens, and the line that adds `dir` in each.
    pub(super) fn profiles(home: &Path, shell: &str, dir: &Path) -> Vec<(PathBuf, String)> {
        let name = Path::new(shell).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // Inside double quotes, `"`, `$`, `` ` `` and `\` are written with a backslash.
        let quoted: String = dir
            .display()
            .to_string()
            .chars()
            .flat_map(|c| if matches!(c, '"' | '$' | '`' | '\\') { vec!['\\', c] } else { vec![c] })
            .collect();
        let export = format!("export PATH=\"{quoted}:$PATH\"");
        let existing = |name: &str| Some(home.join(name)).filter(|p| p.exists());
        match name.as_str() {
            "zsh" => {
                let dot = std::env::var_os("ZDOTDIR").map(PathBuf::from).unwrap_or_else(|| home.to_path_buf());
                vec![(dot.join(".zshrc"), export)]
            }
            "bash" => {
                // Terminals on macOS start login shells, which read the first of `.bash_profile`, `.bash_login` and
                // `.profile`; on Linux interactive ones.
                let login =
                    existing(".bash_profile").or_else(|| existing(".bash_login")).or_else(|| existing(".profile"));
                let login = login
                    .unwrap_or_else(|| home.join(if cfg!(target_os = "macos") { ".bash_profile" } else { ".profile" }));
                vec![(home.join(".bashrc"), export.clone()), (login, export)]
            }
            "fish" => vec![(home.join(".config/fish/conf.d/duolo.fish"), format!("set -gx PATH \"{quoted}\" $PATH"))],
            _ => vec![(home.join(".profile"), export)],
        }
    }

    pub(super) fn add(home: &Path, shell: &str, dir: &Path) -> io::Result<bool> {
        let mut added = false;
        for (file, line) in profiles(home, shell, dir) {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            if text.contains(&dir.display().to_string()) {
                continue;
            }
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let gap = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
            let block = format!("{gap}\n# Added by Duolo: agents it installed with its own Node.js.\n{line}\n");
            std::fs::OpenOptions::new().create(true).append(true).open(&file).and_then(|mut f| {
                use std::io::Write;
                f.write_all(block.as_bytes())
            })?;
            added = true;
        }
        Ok(added)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::win_registry::Key;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    const MACHINE: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    const USER: &str = "Environment";

    /// The machine's and the user's `Path` as programs started now get it, and the usual install places.
    pub(super) fn refresh() {
        let read = |root, path| Key::open(root, path).and_then(|k| k.string("Path")).unwrap_or_default();
        let listed = format!("{};{}", read(HKEY_LOCAL_MACHINE, MACHINE), read(HKEY_CURRENT_USER, USER));
        let dirs = listed.split(';').map(str::trim).filter(|d| !d.is_empty()).map(PathBuf::from);
        duolo_core::process::add_search_dirs(dirs.chain(install_dirs()));
    }

    /// Where npm, pnpm, Scoop, Volta, Bun, nvm-windows, winget and the agents' own installers put commands.
    fn install_dirs() -> Vec<PathBuf> {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let home = duolo_core::process::home_dir();
        let mut dirs =
            vec![home.join(".local").join("bin"), home.join("scoop").join("shims"), home.join(".bun").join("bin")];
        if let Some(roaming) = var("APPDATA") {
            dirs.push(roaming.join("npm"));
        }
        if let Some(local) = var("LOCALAPPDATA") {
            dirs.extend([
                local.join("pnpm"),
                local.join("Volta").join("bin"),
                local.join("Microsoft").join("WinGet").join("Links"),
            ]);
        }
        dirs.extend(var("NVM_SYMLINK"));
        dirs.extend(var("ProgramFiles").map(|p| p.join("nodejs")));
        dirs.into_iter().filter(|d| d.is_dir()).collect()
    }

    pub(super) fn add(dir: &Path) -> io::Result<bool> {
        // Windows says no more than that: what the user reads is Duolo's own sentence.
        let refused = || io::Error::other(duolo_core::t("setup.registryRefused"));
        let key = Key::open_writable(HKEY_CURRENT_USER, USER).ok_or_else(refused)?;
        let current = key.string_raw("Path").unwrap_or_default();
        let text = dir.display().to_string();
        if current.split(';').any(|d| d.trim().trim_end_matches('\\').eq_ignore_ascii_case(text.trim_end_matches('\\')))
        {
            return Ok(false);
        }
        // First: an older copy the user installed elsewhere doesn't hide the one Duolo just installed.
        let current = current.trim_start_matches(';');
        let path = if current.is_empty() { text } else { format!("{text};{current}") };
        if !key.set_expandable("Path", &path) {
            return Err(refused());
        }
        announce();
        Ok(true)
    }

    #[test]
    #[ignore = "changes the user's Path in the registry, and puts it back"]
    fn the_users_path_is_read_again_and_added_to() {
        /// Puts the user's Path back as it was, even when an assertion fails.
        struct Restore(Option<String>);
        impl Drop for Restore {
            fn drop(&mut self) {
                let key = Key::open_writable(HKEY_CURRENT_USER, USER).unwrap();
                match &self.0 {
                    Some(path) => assert!(key.set_expandable("Path", path)),
                    None => {
                        let _ = key.set_expandable("Path", "");
                    }
                }
                announce();
            }
        }
        let before = Key::open(HKEY_CURRENT_USER, USER).and_then(|k| k.string_raw("Path"));
        let _restore = Restore(before.clone());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("duolo-probe-336.cmd"), "@echo probe\r\n").unwrap();
        assert!(duolo_core::process::find("duolo-probe-336").is_none());
        assert!(add(dir.path()).unwrap());
        assert!(!add(dir.path()).unwrap(), "already there");
        let raw = Key::open(HKEY_CURRENT_USER, USER).and_then(|k| k.string_raw("Path")).unwrap();
        assert!(raw.starts_with(&format!("{};", dir.path().display())), "first: {raw}");
        // What was there stays as it was written, `%VARIABLES%` and all.
        if let Some(before) = before.filter(|b| !b.is_empty()) {
            assert!(raw.ends_with(before.trim_start_matches(';')), "{raw}");
        }
        // A program installed while Duolo runs: found once the registry is read again.
        refresh();
        assert!(duolo_core::process::find("duolo-probe-336").is_some());
    }

    /// Tells running programs (Explorer, which starts the user's new terminals) that the environment changed.
    #[allow(unsafe_code)]
    fn announce() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
        };
        let name = crate::win_registry::wide("Environment");
        let mut result = 0usize;
        // SAFETY: `name` is NUL-terminated and outlives the call, which waits at most 5 seconds.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                name.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                5000,
                &mut result,
            );
        }
    }
}

/// The whole way, over the network: Duolo's Node for agents, npm installing a package with it into Duolo's folder,
/// and the command Duolo writes running it, as Duolo runs it and in a terminal of the user's with no node at all.
#[cfg(test)]
#[test]
#[ignore = "downloads Node.js and an npm package"]
fn installs_an_npm_package_with_its_own_node() {
    use duolo_plugin_host::node;
    let runtime = tempfile::tempdir().unwrap();
    let dist = node::Dist::for_agents().unwrap();
    let found = node::install(runtime.path(), &dist, &dist.url(), &node::HttpFetch, &mut |_, _| {}).unwrap();
    let managed = Managed::in_runtime(runtime.path(), found);
    let install = duolo_engine::install::npm_install("npm install -g cowsay@1.6.0").unwrap();
    let (program, args, env) = managed.npm_command(&install, None);
    let status = std::process::Command::new(program).args(args).envs(env).status().unwrap();
    assert!(status.success());
    assert!(managed.write_commands().unwrap().contains(&"cowsay".to_string()));
    // No node on the PATH: only the system's own folders.
    let bare = if cfg!(windows) { r"C:\Windows\system32;C:\Windows" } else { "/usr/bin:/bin" };
    let (name, shell) = if cfg!(windows) { ("cowsay.cmd", ["cmd", "/c"]) } else { ("cowsay", ["sh", "-c"]) };
    let command = managed.bin.join(name);
    let out = duolo_core::process::command(&command).arg("moo").env("PATH", bare).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("moo"), "as Duolo runs it: {out:?}");
    let line = format!("\"{}\" moo", command.display());
    let mut terminal = std::process::Command::new(shell[0]);
    terminal.arg(shell[1]).env("PATH", bare);
    // cmd reads its line as typed: escaping its quotes the way other programs want them (`\"`) breaks it.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut terminal, line);
    #[cfg(not(windows))]
    terminal.arg(line);
    let out = terminal.output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("moo"), "in the user's terminal: {out:?}");
}

#[cfg(all(test, unix))]
mod tests {
    use super::unix::{add, profiles};
    use super::*;

    #[test]
    fn adds_the_folder_to_the_users_shell_once() {
        let home = tempfile::tempdir().unwrap();
        let dir = Path::new("/Users/me/.duolo/runtime/bin");
        std::fs::write(home.path().join(".zshrc"), "alias ll='ls -l'").unwrap();
        assert!(add(home.path(), "/bin/zsh", dir).unwrap());
        assert!(!add(home.path(), "/bin/zsh", dir).unwrap(), "already there");
        let zshrc = std::fs::read_to_string(home.path().join(".zshrc")).unwrap();
        assert!(zshrc.starts_with("alias ll='ls -l'\n\n# Added by Duolo"), "{zshrc}");
        assert_eq!(zshrc.matches("export PATH=\"/Users/me/.duolo/runtime/bin:$PATH\"").count(), 1);
        let fish = profiles(home.path(), "/opt/homebrew/bin/fish", dir);
        assert_eq!(fish[0].1, "set -gx PATH \"/Users/me/.duolo/runtime/bin\" $PATH");
        let odd = profiles(home.path(), "/bin/sh", Path::new("/a \"$b`"));
        assert_eq!(odd[0].1, "export PATH=\"/a \\\"\\$b\\`:$PATH\"");
        let bash = profiles(home.path(), "/bin/bash", dir);
        assert_eq!(bash[0].0, home.path().join(".bashrc"));
        // The login profile bash reads: a `.bash_login` of the user's isn't hidden behind a new `.bash_profile`.
        std::fs::write(home.path().join(".bash_login"), "").unwrap();
        std::fs::write(home.path().join(".profile"), "").unwrap();
        assert_eq!(profiles(home.path(), "/bin/bash", dir)[1].0, home.path().join(".bash_login"));
    }
}
