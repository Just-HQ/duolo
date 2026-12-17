//! What one-click install checks around a plugin's install command (docs/design/agent-auto-setup.md): the Node an
//! npm package needs, why an install failed, and installing with Duolo's own Node into its own folder when the user's
//! Node can't do it. Nothing here knows any agent: it reads the plugin's `[install]` command and npm's answers.
//!
//! The network calls take a few seconds: never while holding the engine's lock.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use duolo_core::process::{self, output_within, OneShot, Prompted};
use duolo_core::text::{satisfies, version_in};

/// npm's registry, and the mirror tried when it can't be reached.
pub const NPM_REGISTRY: &str = "https://registry.npmjs.org";
pub const NPM_MIRROR: &str = "https://registry.npmmirror.com";
const TIMEOUT: Duration = Duration::from_secs(8);

/// An install command that is only `npm install -g <packages>`, which Duolo can also run with its own Node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpmInstall {
    /// As written, `@scope/name@tag` included.
    pub packages: Vec<String>,
    /// Its other options (`--allow-scripts=…`), without `-g`.
    pub options: Vec<String>,
}

/// Reads `npm install -g …` (or `npm i -g`); None for anything else, or a line that runs more than npm.
pub fn npm_install(command: &str) -> Option<NpmInstall> {
    if command.contains(['|', '&', ';', '>', '<', '`', '$']) {
        return None;
    }
    let mut words = command.split_whitespace();
    if words.next()? != "npm" || !matches!(words.next()?, "install" | "i" | "add") {
        return None;
    }
    let (mut packages, mut options, mut global) = (Vec::new(), Vec::new(), false);
    while let Some(word) = words.next() {
        match word {
            "-g" | "--global" => global = true,
            // npm's options that take the next word as their value.
            "--prefix" | "--registry" | "--tag" | "--cache" | "--userconfig" | "--allow-scripts" | "-C" => {
                options.push(format!("{word}={}", words.next()?));
            }
            _ if word.starts_with('-') => options.push(word.to_string()),
            _ => packages.push(word.to_string()),
        }
    }
    (global && !packages.is_empty()).then_some(NpmInstall { packages, options })
}

/// `@scope/name@tag` → (`@scope/name`, `tag`); the tag is `latest` when none is given.
fn name_and_tag(package: &str) -> (&str, &str) {
    let at = package.char_indices().skip(1).find(|(_, c)| *c == '@').map(|(i, _)| i);
    match at {
        Some(i) => (&package[..i], &package[i + 1..]),
        None => (package, "latest"),
    }
}

/// The Node each package asks for (`engines.node` of the version that would be installed): `(package, range)`, only
/// for those that say. Packages npm can't be asked about are left out.
pub fn node_ranges(packages: &[String]) -> Vec<(String, String)> {
    std::thread::scope(|scope| {
        let jobs: Vec<_> = packages.iter().map(|p| (p, scope.spawn(move || engines_node(p)))).collect();
        jobs.into_iter().filter_map(|(p, job)| Some((p.clone(), job.join().ok()??))).collect()
    })
}

fn engines_node(package: &str) -> Option<String> {
    let (name, tag) = name_and_tag(package);
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).user_agent("duolo").build().into();
    [NPM_REGISTRY, NPM_MIRROR].iter().find_map(|registry| {
        let mut response = agent.get(&format!("{registry}/{name}/{tag}")).call().ok()?;
        let manifest: serde_json::Value = response.body_mut().read_json().ok()?;
        Some(manifest.pointer("/engines/node").and_then(|v| v.as_str()).unwrap_or("*").trim().to_string())
    })
}

/// Whether the user's Node can install and run the packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeNeed {
    Met,
    /// No `node` (or `npm`) found.
    Missing {
        need: String,
    },
    TooOld {
        have: String,
        need: String,
    },
}

/// The ranges joined as one, to show the user (`^24.22.3 || >=26.13.1`); the strictest first.
fn joined(ranges: &[(String, String)]) -> String {
    let mut needs: Vec<&str> = ranges.iter().map(|(_, r)| r.as_str()).filter(|r| *r != "*" && !r.is_empty()).collect();
    needs.dedup();
    needs.join(", ")
}

/// Compares the user's Node (`have`, None when there is none) with what the packages ask for.
pub fn node_need(have: Option<&str>, ranges: &[(String, String)]) -> NodeNeed {
    let need = joined(ranges);
    match have {
        None => NodeNeed::Missing { need },
        Some(have) if ranges.iter().any(|(_, range)| !satisfies(have, range)) => {
            NodeNeed::TooOld { have: have.to_string(), need }
        }
        Some(_) => NodeNeed::Met,
    }
}

/// Whether `version` of Node meets every range.
pub fn meets(version: &str, ranges: &[(String, String)]) -> bool {
    ranges.iter().all(|(_, range)| satisfies(version, range))
}

/// The user's Node version, asked now (not from the cache: they may just have upgraded); None without node and npm.
pub fn user_node() -> Option<String> {
    process::find("npm")?;
    let node = process::find("node")?;
    let prompted = Prompted::new(&OneShot::from(vec![node.display().to_string(), "--version".into()]), None)?;
    let (status, out) = output_within(prompted, TIMEOUT).ok()?;
    status.success().then(|| version_in(&out)).flatten()
}

/// Why an install failed, read from what it printed. Each cause has something Duolo can do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// No `npm` or `node`: Duolo installs with its own Node.
    NodeMissing,
    /// npm found no version for this Node (`ETARGET`, `EBADENGINE`), or the package refused it: its own Node too.
    NodeTooOld,
    /// The global folder needs an administrator (`EACCES`): Duolo installs into its own folder.
    Permission,
    /// npm's registry or the download couldn't be reached: npm tries a mirror.
    Network,
}

/// Recognizes the failures of common tools (npm, node, curl, PowerShell), never of a particular agent.
pub fn diagnose(output: &str) -> Option<Cause> {
    let text = output.to_ascii_lowercase();
    let any = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
    if any(&[
        "npm: command not found",
        "command not found: npm",
        "npm: not found",
        "'npm' is not recognized",
        "term 'npm' is not recognized",
        "node: command not found",
        "command not found: node",
        "env: node: no such file",
        "env: 'node': no such file",
        "'node' is not recognized",
    ]) {
        return Some(Cause::NodeMissing);
    }
    if any(&["code etarget", "code ebadengine", "unsupported engine", "notsup unsupported engine"]) {
        return Some(Cause::NodeTooOld);
    }
    if any(&["code eacces", "eacces: permission denied", "error: eacces"]) {
        return Some(Cause::Permission);
    }
    if any(&[
        "code etimedout",
        "code econnreset",
        "code enotfound",
        "code econnrefused",
        "code eai_again",
        "network request failed",
        "socket hang up",
        "could not resolve host",
        "curl: (6)",
        "curl: (7)",
        "curl: (28)",
        "curl: (35)",
        "unable to connect to the remote server",
        "the remote name could not be resolved",
        "the operation has timed out",
    ]) {
        return Some(Cause::Network);
    }
    None
}

/// What a terminal printed, as text: escape sequences (colors, cursor moves, titles) taken out, `\r\n` as `\n`.
pub fn plain_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: parameters, then one final character from @ to ~.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC: up to BEL or ESC \.
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' if chars.peek() == Some(&'\n') => {}
            '\r' => out.push('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// The last `lines` lines of `text`.
pub fn last_lines(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// Where Duolo installs npm packages with its own Node: `prefix` is npm's `--prefix`, `bin` holds the commands that
/// run them with that Node (the folder put on the user's PATH).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Managed {
    pub node: PathBuf,
    pub prefix: PathBuf,
    pub bin: PathBuf,
}

impl Managed {
    /// The folders under Duolo's `runtime` folder.
    pub fn in_runtime(runtime: &Path, node: PathBuf) -> Self {
        Self { node, prefix: runtime.join("npm"), bin: runtime.join("bin") }
    }

    /// The folder npm puts the packages' commands in.
    pub fn npm_bin(&self) -> PathBuf {
        if cfg!(windows) {
            self.prefix.clone()
        } else {
            self.prefix.join("bin")
        }
    }

    /// npm's own script inside the downloaded Node.
    fn npm_cli(&self) -> Option<PathBuf> {
        let dir = self.node.parent()?;
        let root = if cfg!(windows) { dir.to_path_buf() } else { dir.parent()?.join("lib") };
        Some(root.join("node_modules").join("npm").join("bin").join("npm-cli.js"))
    }

    /// The program, arguments and environment that install `install` with this Node into [`Managed::prefix`],
    /// from `registry` when given. Its Node comes first on the PATH, so the packages' install scripts use it too.
    /// The plugin's own folder and registry options are left out: npm takes the last one given, and they would
    /// install somewhere else or skip the mirror.
    pub fn npm_command(
        &self,
        install: &NpmInstall,
        registry: Option<&str>,
    ) -> (String, Vec<String>, Vec<(String, String)>) {
        let mut args = vec![self.npm_cli().unwrap_or_default().display().to_string(), "install".into(), "-g".into()];
        args.extend(["--prefix".into(), self.prefix.display().to_string()]);
        let ours = |o: &&String| {
            let name = o.split('=').next().unwrap_or_default();
            name == "--prefix" || name == "-C" || (registry.is_some() && name == "--registry")
        };
        args.extend(install.options.iter().filter(|o| !ours(o)).cloned());
        if let Some(registry) = registry {
            args.push(format!("--registry={registry}"));
        }
        args.extend(install.packages.iter().cloned());
        (self.node.display().to_string(), args, vec![("PATH".into(), self.path())])
    }

    /// The PATH with this Node's folder first.
    fn path(&self) -> String {
        let dir = self.node.parent().map(Path::to_path_buf).unwrap_or_default();
        let current = process::var_os("PATH").unwrap_or_default();
        let dirs = std::iter::once(dir).chain(std::env::split_paths(&current));
        std::env::join_paths(dirs).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Writes into [`Managed::bin`] a command for each one npm installed, which runs it with this Node; the names.
    /// Commands whose program is gone are removed.
    pub fn write_commands(&self) -> io::Result<Vec<String>> {
        std::fs::create_dir_all(&self.bin)?;
        let mut names = Vec::new();
        for entry in std::fs::read_dir(self.npm_bin()).into_iter().flatten().flatten() {
            let path = entry.path();
            if let Some((name, script)) = self.target(&path) {
                write_command(&self.bin, &name, &self.node, &script)?;
                names.push(name);
            }
        }
        names.sort();
        names.dedup();
        self.remove_stale()?;
        Ok(names)
    }

    /// What one of npm's commands runs: its name and the script (or program) itself.
    fn target(&self, path: &Path) -> Option<(String, PathBuf)> {
        if cfg!(windows) {
            // npm writes `name`, `name.cmd` and `name.ps1`; the `.cmd` names the script.
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
                return None;
            }
            // Only the script: this Node runs it, and the user may have none to find.
            let script = process::npm_shim_script(path)?;
            return Some((path.file_stem()?.to_string_lossy().into_owned(), script));
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        Some((name, std::fs::canonicalize(path).ok()?))
    }

    fn remove_stale(&self) -> io::Result<()> {
        for entry in std::fs::read_dir(&self.bin)?.flatten() {
            let path = entry.path();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let mark =
                |l: &str| l.strip_prefix(TARGET_MARK).or_else(|| l.strip_prefix(TARGET_MARK_CMD)).map(str::to_string);
            let Some(target) = text.lines().find_map(mark) else { continue };
            if !Path::new(target.trim()).exists() {
                std::fs::remove_file(&path)?;
            }
        }
        Ok(())
    }
}

/// The line in a command Duolo wrote that names what it runs (to remove it once that is gone).
const TARGET_MARK: &str = "# duolo-target: ";
const TARGET_MARK_CMD: &str = "@rem duolo-target: ";

/// Writes `name` (and on Windows `name.cmd`) running `script` with `node`; a program that isn't JavaScript runs as it
/// is. The `.cmd` is read back as an npm shim ([`process::npm_shim`]), so Duolo starts node itself. `node`'s folder
/// comes first on the PATH, so what the agent starts with `node` (`#!/usr/bin/env node`) gets this one too.
fn write_command(bin: &Path, name: &str, node: &Path, script: &Path) -> io::Result<()> {
    let javascript = is_javascript(script);
    let quote = |p: &Path| {
        let text = if cfg!(windows) { p.display().to_string().replace('\\', "/") } else { p.display().to_string() };
        format!("'{}'", text.replace('\'', "'\\''"))
    };
    let node_dir = node.parent().unwrap_or(Path::new(""));
    // Git Bash lists `C:\x` as `/c/x` on its PATH, whose `:` separates folders.
    let sh_dir = match node_dir.to_str().map(|d| d.replace('\\', "/")) {
        Some(d) if cfg!(windows) && d.as_bytes().get(1) == Some(&b':') => {
            format!("'/{}{}'", d[..1].to_ascii_lowercase(), d[2..].replace('\'', "'\\''"))
        }
        _ => quote(node_dir),
    };
    let (run, path) = if javascript {
        (format!("{} {}", quote(node), quote(script)), format!("PATH={sh_dir}:\"$PATH\"; export PATH\n"))
    } else {
        (quote(script), String::new())
    };
    let sh = format!(
        "#!/bin/sh\n# Written by Duolo: runs {name} with the Node.js it installed it with.\n{TARGET_MARK}{}\n{path}exec {run} \"$@\"\n",
        script.display()
    );
    let file = bin.join(name);
    std::fs::write(&file, sh)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    }
    if cfg!(windows) {
        let line = if javascript {
            format!(
                "@set \"PATH={};%PATH%\"\r\n@\"{}\" \"{}\" %*",
                node_dir.display(),
                node.display(),
                script.display()
            )
        } else {
            format!("@\"{}\" %*", script.display())
        };
        let cmd = format!("{TARGET_MARK_CMD}{}\r\n{line}\r\n@exit /b %ERRORLEVEL%\r\n", script.display());
        std::fs::write(bin.join(format!("{name}.cmd")), cmd)?;
    }
    Ok(())
}

fn is_javascript(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_ascii_lowercase());
    if ext.as_ref().is_some_and(|e| e == "js" || e == "cjs" || e == "mjs") {
        return true;
    }
    let mut head = [0u8; 128];
    let read = std::fs::File::open(path).and_then(|mut f| io::Read::read(&mut f, &mut head)).unwrap_or(0);
    let first = String::from_utf8_lossy(&head[..read]);
    first.lines().next().is_some_and(|l| l.starts_with("#!") && l.contains("node"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_npm_install_commands_only() {
        let dsh = npm_install(
            "npm install -g --allow-scripts=@deepseek-ai/dsh-subprocess-local,koffi @deepseek-ai/dsh @deepseek-harness-tui/dsh-tui",
        )
        .unwrap();
        assert_eq!(dsh.packages, ["@deepseek-ai/dsh", "@deepseek-harness-tui/dsh-tui"]);
        assert_eq!(dsh.options, ["--allow-scripts=@deepseek-ai/dsh-subprocess-local,koffi"]);
        assert_eq!(npm_install("npm i -g openclaw@latest").unwrap().packages, ["openclaw@latest"]);
        let spaced = npm_install("npm install -g --registry https://r.test x").unwrap();
        assert_eq!(
            (spaced.packages, spaced.options),
            (vec!["x".to_string()], vec!["--registry=https://r.test".to_string()])
        );
        assert_eq!(npm_install("npm install cline"), None, "not global");
        assert_eq!(npm_install("curl -fsSL https://x.dev/install.sh | bash"), None);
        assert_eq!(npm_install("npm install -g a && rm -rf b"), None);
        assert_eq!(name_and_tag("@scope/name@next"), ("@scope/name", "next"));
        assert_eq!(name_and_tag("@scope/name"), ("@scope/name", "latest"));
        assert_eq!(name_and_tag("openclaw@2.1.0"), ("openclaw", "2.1.0"));
    }

    #[test]
    fn terminal_output_as_text() {
        let raw = b"\x1b]0;title\x07\x1b[31mnpm error\x1b[0m code ETARGET\r\n\x1b[2Knext\rover\r\n";
        assert_eq!(plain_text(raw), "npm error code ETARGET\nnext\nover\n");
        assert_eq!(last_lines("a\n\nb\nc\n", 2), "b\nc");
    }

    #[test]
    #[ignore = "asks npm's registry"]
    fn asks_npm_which_node_packages_need() {
        let dsh = npm_install("npm install -g @deepseek-ai/dsh @deepseek-harness-tui/dsh-tui").unwrap();
        let ranges = node_ranges(&dsh.packages);
        assert_eq!(ranges.len(), 2, "{ranges:?}");
        assert!(matches!(node_need(Some("22.12.0"), &ranges), NodeNeed::TooOld { .. }));
        assert!(meets("24.24.0", &ranges), "{ranges:?}");
    }

    #[test]
    fn compares_the_users_node_with_what_packages_need() {
        let ranges = vec![
            ("@deepseek-ai/dsh".to_string(), "^24.22.3 || >=26.13.1".to_string()),
            ("@deepseek-harness-tui/dsh-tui".to_string(), "^22.19 || >=24".to_string()),
        ];
        let need = "^24.22.3 || >=26.13.1, ^22.19 || >=24".to_string();
        assert_eq!(
            node_need(Some("22.12.0"), &ranges),
            NodeNeed::TooOld { have: "22.12.0".into(), need: need.clone() }
        );
        assert_eq!(node_need(None, &ranges), NodeNeed::Missing { need });
        assert_eq!(node_need(Some("24.24.0"), &ranges), NodeNeed::Met);
        assert_eq!(node_need(Some("1.0.0"), &[]), NodeNeed::Met, "no package says");
        assert!(meets("24.24.0", &ranges) && !meets("24.9.0", &ranges));
    }

    #[test]
    fn recognizes_common_failures() {
        let etarget = "npm error code ETARGET\nnpm error notarget No matching version found for @deepseek-ai/dsh@*.";
        assert_eq!(diagnose(etarget), Some(Cause::NodeTooOld));
        assert_eq!(diagnose("zsh:1: command not found: npm"), Some(Cause::NodeMissing));
        assert_eq!(
            diagnose("npm : The term 'npm' is not recognized as the name of a cmdlet, function, script file"),
            Some(Cause::NodeMissing)
        );
        assert_eq!(diagnose("env: node: No such file or directory"), Some(Cause::NodeMissing));
        assert_eq!(
            diagnose("npm error code EACCES\nnpm error syscall mkdir\nnpm error path /usr/local/lib/node_modules"),
            Some(Cause::Permission)
        );
        assert_eq!(diagnose("npm error code ECONNRESET\nnpm error network aborted"), Some(Cause::Network));
        assert_eq!(diagnose("curl: (28) Failed to connect to claude.ai port 443"), Some(Cause::Network));
        assert_eq!(diagnose("Error: something else broke"), None);
    }

    #[test]
    fn installs_with_its_own_node_into_its_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let node_dir = dir.path().join("node-24.24.0");
        let node = if cfg!(windows) { node_dir.join("node.exe") } else { node_dir.join("bin").join("node") };
        let managed = Managed::in_runtime(dir.path(), node.clone());
        let install = npm_install("npm install -g --allow-scripts=koffi @deepseek-ai/dsh").unwrap();
        let (program, args, env) = managed.npm_command(&install, Some(NPM_MIRROR));
        assert_eq!(program, node.display().to_string());
        assert!(args[0].ends_with("npm-cli.js"), "{args:?}");
        let prefix = managed.prefix.display().to_string();
        assert_eq!(
            args[1..],
            [
                "install",
                "-g",
                "--prefix",
                &prefix,
                "--allow-scripts=koffi",
                &format!("--registry={NPM_MIRROR}"),
                "@deepseek-ai/dsh"
            ]
        );
        // The plugin's own folder and registry don't override Duolo's (npm takes the last one given).
        let theirs = npm_install("npm install -g --prefix /tools --registry https://r.test x").unwrap();
        let (_, args, _) = managed.npm_command(&theirs, Some(NPM_MIRROR));
        assert!(!args.iter().any(|a| a.contains("/tools") || a.contains("r.test")), "{args:?}");
        let (_, args, _) = managed.npm_command(&theirs, None);
        assert!(args.contains(&"--registry=https://r.test".to_string()), "theirs without a mirror: {args:?}");
        let path = &env.iter().find(|(k, _)| k == "PATH").unwrap().1;
        assert!(std::env::split_paths(path).next() == node.parent().map(Path::to_path_buf), "its Node first");
    }

    #[cfg(windows)]
    #[test]
    fn commands_run_with_its_own_node() {
        let dir = tempfile::tempdir().unwrap();
        let node_dir = dir.path().join("node");
        std::fs::create_dir_all(&node_dir).unwrap();
        std::fs::write(node_dir.join("node.exe"), "").unwrap();
        let managed = Managed::in_runtime(dir.path(), node_dir.join("node.exe"));
        let package = managed.prefix.join("node_modules").join("tool");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("cli.js"), "#!/usr/bin/env node\n").unwrap();
        // As npm's cmd-shim writes it.
        let shim = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\n\
                    CALL :find_dp0\r\n\"%_prog%\"  \"%dp0%\\node_modules\\tool\\cli.js\" %*\r\n";
        std::fs::write(managed.npm_bin().join("tool.cmd"), shim.replace("_prog", "node")).unwrap();
        assert_eq!(managed.write_commands().unwrap(), ["tool"]);
        let ours = managed.bin.join("tool.cmd");
        let (node, script) = process::npm_shim(&ours).expect("Duolo starts node itself");
        assert_eq!(node, managed.node);
        assert_eq!(std::fs::canonicalize(script).unwrap(), std::fs::canonicalize(package.join("cli.js")).unwrap());
        assert!(managed.bin.join("tool").is_file(), "and the sh script for Git Bash");
        let cmd = std::fs::read_to_string(&ours).unwrap();
        assert!(cmd.contains(&format!("@set \"PATH={};%PATH%\"", node_dir.display())), "its Node first: {cmd}");
        let sh = std::fs::read_to_string(managed.bin.join("tool")).unwrap();
        assert!(sh.contains("PATH='/") && !sh.contains("PATH='C:") && !sh.contains("PATH='c:"), "{sh}");
    }

    #[cfg(unix)]
    #[test]
    fn commands_run_with_its_own_node() {
        let dir = tempfile::tempdir().unwrap();
        let managed = Managed::in_runtime(dir.path(), dir.path().join("node/bin/node"));
        let package = managed.prefix.join("lib/node_modules/tool");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("cli.js"), "#!/usr/bin/env node\n").unwrap();
        std::fs::write(package.join("native"), "\x7fELF").unwrap();
        std::fs::create_dir_all(managed.npm_bin()).unwrap();
        std::os::unix::fs::symlink(package.join("cli.js"), managed.npm_bin().join("tool")).unwrap();
        std::os::unix::fs::symlink(package.join("native"), managed.npm_bin().join("tool-native")).unwrap();
        assert_eq!(managed.write_commands().unwrap(), ["tool", "tool-native"]);
        let tool = std::fs::read_to_string(managed.bin.join("tool")).unwrap();
        let script = std::fs::canonicalize(package.join("cli.js")).unwrap();
        assert!(tool.contains(&format!("exec '{}' '{}' \"$@\"", managed.node.display(), script.display())), "{tool}");
        let node_dir = managed.node.parent().unwrap().display().to_string();
        assert!(tool.contains(&format!("PATH='{node_dir}':\"$PATH\"; export PATH\n")), "its Node first: {tool}");
        let native = std::fs::read_to_string(managed.bin.join("tool-native")).unwrap();
        assert!(native.contains("exec '") && !native.contains("node/bin"), "{native}");
        // Uninstalled: its command goes too.
        std::fs::remove_dir_all(&package).unwrap();
        std::fs::remove_file(managed.npm_bin().join("tool")).unwrap();
        std::fs::remove_file(managed.npm_bin().join("tool-native")).unwrap();
        assert!(managed.write_commands().unwrap().is_empty());
        assert!(!managed.bin.join("tool").exists());
    }
}
