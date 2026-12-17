//! Where agents' commands are found, beyond the PATH Duolo started with (docs/design/agent-auto-setup.md).
//!
//! - macOS and Linux read the login shell (`shell_env`).
//! - Windows reads the PATH from the registry: a program installed while Duolo runs (it stays in the tray with its
//!   window closed) changes it there, and Duolo's own PATH never sees it. Also the usual install places (npm, Scoop,
//!   Volta…), as `shell_env` has its own.

/// At start, before anything looks for an agent.
pub fn start() {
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

#[cfg(windows)]
mod windows {
    use std::path::PathBuf;

    use duolo_core::win_registry::Key;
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

    /// Where npm, pnpm, Yarn, Scoop, Volta, fnm, mise, Bun, nvm-windows, winget and the agents' own installers put
    /// commands. fnm and mise are set up in the user's PowerShell profile, which Duolo doesn't run: their default
    /// Node (and what npm installed with it) is found here.
    fn install_dirs() -> Vec<PathBuf> {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = duolo_core::process::home_dir();
        let mut dirs =
            vec![home.join(".local").join("bin"), home.join("scoop").join("shims"), home.join(".bun").join("bin")];
        let fnm = var("FNM_DIR").into_iter().chain(var("APPDATA").map(|a| a.join("fnm"))).chain([home.join(".fnm")]);
        dirs.extend(fnm.map(|d| d.join("aliases").join("default")));
        if let Some(roaming) = var("APPDATA") {
            dirs.push(roaming.join("npm"));
        }
        if let Some(local) = var("LOCALAPPDATA") {
            dirs.extend([
                local.join("pnpm"),
                local.join("Yarn").join("bin"),
                local.join("Volta").join("bin"),
                local.join("mise").join("shims"),
                local.join("Microsoft").join("WinGet").join("Links"),
            ]);
        }
        dirs.extend(var("NVM_SYMLINK"));
        dirs.extend(var("ProgramFiles").map(|p| p.join("nodejs")));
        dirs.into_iter().filter(|d| d.is_dir()).collect()
    }
}
