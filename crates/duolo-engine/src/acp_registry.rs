//! The ACP Registry (agentclientprotocol.com/get-started/registry): agents that speak the Agent Client Protocol,
//! offered in Settings → Agents to add with one click. One is added as an agent of the user's own that runs only
//! in chat mode (`duolo_agent::custom`): its own build downloaded for this system into `~/.duolo/acp/<id>/<version>/`
//! (checked against the registry's SHA-256 when it gives one), or else run through `npx` / `uvx`.
//!
//! Network and disk work, seconds long: call these without holding the engine's lock.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use duolo_agent::custom::NewAgent;
use duolo_core::UserError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The registry's list of agents.
pub const URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// Icons are taken only from the registry's own host.
const ICON_HOST: &str = "https://cdn.agentclientprotocol.com/";
/// A build larger than this is refused before it fills the disk.
const MAX_BUILD: u64 = 2 * 1024 * 1024 * 1024;
/// What a build may take up once unpacked.
const MAX_UNPACKED: u64 = 4 * 1024 * 1024 * 1024;
const MAX_LIST: u64 = 8 * 1024 * 1024;
const MAX_ICON: u64 = 64 * 1024;

#[derive(Debug, Clone, Deserialize)]
struct List {
    agents: Vec<Entry>,
}

/// One agent in the registry.
#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    distribution: Distribution,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Distribution {
    #[serde(default)]
    binary: BTreeMap<String, Build>,
    #[serde(default)]
    npx: Option<Package>,
    #[serde(default)]
    uvx: Option<Package>,
}

/// A build for one system: an archive (or the program itself) and the program in it.
#[derive(Debug, Clone, Deserialize)]
struct Build {
    archive: String,
    cmd: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    sha256: Option<String>,
}

/// A package run by `npx` or `uvx`.
#[derive(Debug, Clone, Deserialize)]
struct Package {
    package: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

/// What Settings lists for one agent.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub website: Option<String>,
    pub license: Option<String>,
    pub icon: Option<String>,
    /// How it would run here: `binary`, `npx` or `uvx`; None when it has nothing for this system.
    pub via: Option<&'static str>,
    /// The agent here that stands for it (built in, or added before).
    pub added: Option<duolo_core::AgentKind>,
}

/// How an agent runs on this system.
enum Way<'a> {
    Binary(&'a Build),
    Npx(&'a Package),
    Uvx(&'a Package),
}

impl Entry {
    /// Its own build when there is one for this system in a form Duolo unpacks, else `npx`, else `uvx`.
    fn way(&self) -> Option<Way<'_>> {
        let dist = &self.distribution;
        let build = platforms().iter().find_map(|p| dist.binary.get(*p)).filter(|b| archive_kind(&b.archive).is_some());
        build.map(Way::Binary).or(dist.npx.as_ref().map(Way::Npx)).or(dist.uvx.as_ref().map(Way::Uvx))
    }

    pub fn listing(&self) -> Listing {
        let via = self.way().map(|way| match way {
            Way::Binary(_) => "binary",
            Way::Npx(_) => "npx",
            Way::Uvx(_) => "uvx",
        });
        Listing {
            id: self.id.clone(),
            name: self.name.clone(),
            version: self.version.clone(),
            description: self.description.clone(),
            website: self.website.clone().or(self.repository.clone()),
            license: self.license.clone(),
            icon: self.icon.clone().filter(|url| url.starts_with(ICON_HOST)),
            via,
            added: None,
        }
    }
}

/// This system's names in the registry, best first (a glibc build before a musl one on Linux).
fn platforms() -> &'static [&'static str] {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => &["darwin-aarch64"],
        ("macos", "x86_64") => &["darwin-x86_64"],
        ("linux", "aarch64") => &["linux-aarch64", "linux-aarch64-musl"],
        ("linux", "x86_64") => &["linux-x86_64", "linux-x86_64-musl"],
        ("windows", "aarch64") => &["windows-aarch64", "windows-x86_64"],
        ("windows", "x86_64") => &["windows-x86_64"],
        _ => &[],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Archive {
    TarGz,
    Zip,
    /// The program itself.
    Plain,
}

/// What the download is, by its name; None for a kind Duolo can't unpack (`.tar.bz2`, `.tar.xz`).
fn archive_kind(url: &str) -> Option<Archive> {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Some(Archive::TarGz)
    } else if name.ends_with(".zip") {
        Some(Archive::Zip)
    } else if name.contains(".tar") || name.ends_with(".bz2") || name.ends_with(".xz") || name.ends_with(".7z") {
        None
    } else {
        Some(Archive::Plain)
    }
}

fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        // On the whole body: generous enough for a large build at about 1 MB/s.
        .timeout_recv_body(Some(Duration::from_secs(60 * 60)))
        .user_agent("duolo")
        .build()
        .into()
}

/// Copies at most `limit` bytes of `url` into `out`; more is an error.
fn download(url: &str, out: &mut dyn Write, limit: u64) -> Result<(), UserError> {
    let failed = |detail: String| UserError::DownloadFailed { url: url.into(), detail };
    let mut response = http().get(url).call().map_err(|e| failed(e.to_string()))?;
    let mut body = response.body_mut().as_reader().take(limit + 1);
    let copied = io::copy(&mut body, out).map_err(|e| failed(e.to_string()))?;
    if copied > limit {
        return Err(failed("larger than expected".into()));
    }
    Ok(())
}

/// The agents in the registry, in its order.
pub fn fetch() -> Result<Vec<Entry>, UserError> {
    let mut text = Vec::new();
    download(URL, &mut text, MAX_LIST)?;
    let list: List = serde_json::from_slice(&text)
        .map_err(|e| UserError::DownloadFailed { url: URL.into(), detail: e.to_string() })?;
    Ok(list.agents)
}

/// Gets the agent ready to run here and says how: its build downloaded and unpacked into `root/<id>/<version>`
/// (`root` is `~/.duolo/acp`), or the `npx` / `uvx` line, which needs that program.
pub fn prepare(root: &Path, entry: &Entry) -> Result<NewAgent> {
    let (acp, env) = match entry.way() {
        None => return Err(UserError::AcpNoBuild { agent: entry.name.clone() }.into()),
        Some(Way::Binary(build)) => {
            let program = unpack(root, entry, build).map_err(|err| match err.downcast::<UserError>() {
                Ok(user) => user.into(),
                Err(err) => anyhow::Error::from(UserError::AcpBadBuild {
                    agent: entry.name.clone(),
                    detail: format!("{err:#}"),
                }),
            })?;
            let words = [program.display().to_string()].into_iter().chain(build.args.iter().cloned()).collect();
            (words, build.env.clone())
        }
        Some(Way::Npx(package)) => (runner("npx", &["-y", &package.package], &package.args)?, package.env.clone()),
        Some(Way::Uvx(package)) => (runner("uvx", &[&package.package], &package.args)?, package.env.clone()),
    };
    Ok(NewAgent {
        name: entry.name.clone(),
        acp: Some(acp),
        acp_env: env,
        registry: Some(entry.id.clone()),
        icon: entry.listing().icon.and_then(|url| icon(&url)),
        ..NewAgent::default()
    })
}

/// `npx -y <package> …` / `uvx <package> …`, when that program is found.
fn runner(program: &str, first: &[&str], args: &[String]) -> Result<Vec<String>> {
    if duolo_core::process::find(program).is_none() {
        return Err(UserError::CommandNotFound { program: program.into() }.into());
    }
    Ok([program].iter().chain(first).map(|s| s.to_string()).chain(args.iter().cloned()).collect())
}

/// Downloads and unpacks the build; returns its program. Kept per version: an update is a new folder, the one a
/// running agent uses stays.
fn unpack(root: &Path, entry: &Entry, build: &Build) -> Result<PathBuf> {
    let kind = archive_kind(&build.archive).context("unsupported archive")?;
    let safe =
        |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) && !s.starts_with('.');
    anyhow::ensure!(safe(&entry.id) && (entry.version.is_empty() || safe(&entry.version)), "unexpected id or version");
    let version = if entry.version.is_empty() { "latest" } else { &entry.version };
    let target = root.join(&entry.id).join(version);
    let program = |dir: &Path| program_in(dir, &build.cmd);
    if let Ok(found) = program(&target) {
        return Ok(found);
    }
    std::fs::create_dir_all(root.join(&entry.id))?;
    let stage = root.join(&entry.id).join(format!(".{version}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    let result = (|| -> Result<PathBuf> {
        let part = stage.join(".download");
        let mut file = File::create(&part)?;
        let mut hashing = Hashing { inner: &mut file, hash: Sha256::new() };
        download(&build.archive, &mut hashing, MAX_BUILD)?;
        let digest = hashing.hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        if build.sha256.as_deref().is_some_and(|sum| !sum.eq_ignore_ascii_case(&digest)) {
            return Err(UserError::ChecksumMismatch { file: build.archive.clone() }.into());
        }
        drop(file);
        let unpacked = stage.join("build");
        std::fs::create_dir_all(&unpacked)?;
        match kind {
            Archive::TarGz => unpack_tar_gz(File::open(&part)?, &unpacked, MAX_UNPACKED)?,
            Archive::Zip => unpack_zip(File::open(&part)?, &unpacked, MAX_UNPACKED)?,
            Archive::Plain => {
                let name = Path::new(&build.cmd).file_name().context("no program name")?;
                std::fs::rename(&part, unpacked.join(name))?;
            }
        }
        let found = program(&unpacked)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&found)?.permissions().mode();
            std::fs::set_permissions(&found, std::fs::Permissions::from_mode(mode | 0o755))?;
        }
        Ok(found)
    })();
    let result = result.and_then(|_| {
        // Another Duolo may have put the same version in place meanwhile: then that one is used.
        if std::fs::rename(stage.join("build"), &target).is_err() && !target.is_dir() {
            anyhow::bail!("cannot move the build into {}", target.display());
        }
        program(&target)
    });
    let _ = std::fs::remove_dir_all(&stage);
    result
}

/// The program `cmd` (`./bin/agent`) names inside `dir`, which it may not leave, by its name or by a link.
fn program_in(dir: &Path, cmd: &str) -> Result<PathBuf> {
    let relative = Path::new(cmd.trim_start_matches("./"));
    anyhow::ensure!(
        relative.components().all(|c| matches!(c, std::path::Component::Normal(_))),
        "the program {cmd} is outside its folder"
    );
    let path = dir.join(relative);
    anyhow::ensure!(path.is_file(), "the build has no {cmd}");
    anyhow::ensure!(
        path.canonicalize()?.starts_with(dir.canonicalize()?),
        "the program {cmd} links outside its folder"
    );
    Ok(path)
}

struct Hashing<'a> {
    inner: &'a mut File,
    hash: Sha256,
}

impl Write for Hashing<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// More unpacked than a build may take up: the archive is refused (and what was unpacked goes with its stage).
fn too_large() -> io::Error {
    io::Error::other("the build unpacks to more than its size allows")
}

/// Unpacks a `.tar.gz`, up to `limit` bytes. Entries that would land outside `dir` are refused by `tar`; file modes
/// are kept.
fn unpack_tar_gz(file: impl Read, dir: &Path, limit: u64) -> io::Result<()> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(file)));
    archive.set_overwrite(true);
    let mut total = 0u64;
    let mut folders = Vec::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        // As long as the data read for it, which a PAX header may set apart from the plain one.
        total = total.saturating_add(entry.size());
        if total > limit {
            return Err(too_large());
        }
        // Folders last, deepest first, as `tar::Archive::unpack` does: one made read-only would refuse what goes in it.
        if entry.header().entry_type().is_dir() {
            folders.push(entry);
            continue;
        }
        unpack_entry(&mut entry, dir)?;
    }
    folders.sort_by(|a, b| b.path_bytes().cmp(&a.path_bytes()));
    for mut folder in folders {
        unpack_entry(&mut folder, dir)?;
    }
    Ok(())
}

fn unpack_entry<R: Read>(entry: &mut tar::Entry<'_, R>, dir: &Path) -> io::Result<()> {
    match entry.unpack_in(dir)? {
        true => Ok(()),
        false => Err(io::Error::other(format!("unsafe path in archive: {:?}", entry.path()?))),
    }
}

/// Unpacks a `.zip`, up to `limit` bytes, refusing entries with paths outside `dir`.
fn unpack_zip(file: impl Read + Seek, dir: &Path, limit: u64) -> io::Result<()> {
    let mut left = limit;
    let mut archive = zip::ZipArchive::new(file).map_err(io::Error::other)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(io::Error::other)?;
        let Some(name) = entry.enclosed_name() else {
            return Err(io::Error::other(format!("unsafe path in archive: {:?}", entry.name())));
        };
        let path = dir.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&path)?;
        // Its size in the listing may not be what it unpacks to.
        let written = io::copy(&mut (&mut entry).take(left + 1), &mut out)?;
        left = left.checked_sub(written).ok_or_else(too_large)?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode & 0o777))?;
        }
    }
    Ok(())
}

/// The registry's icon for an agent: a small SVG (shown as a mask, so nothing in it runs). None when it can't be
/// had; the agent then shows its initial.
fn icon(url: &str) -> Option<String> {
    let mut bytes = Vec::new();
    download(url, &mut bytes, MAX_ICON).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    // An XML declaration or comment may come first.
    let at = text.find("<svg")?;
    Some(text[at..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(json: &str) -> Entry {
        serde_json::from_str(json).unwrap()
    }

    fn here() -> &'static str {
        platforms().first().copied().unwrap_or("none")
    }

    #[test]
    fn archives_by_their_names() {
        assert_eq!(archive_kind("https://x/a/agent-darwin-arm64.tar.gz"), Some(Archive::TarGz));
        assert_eq!(archive_kind("https://x/a/agent.ZIP"), Some(Archive::Zip));
        assert_eq!(archive_kind("https://x/a/agent-linux-x64"), Some(Archive::Plain));
        assert_eq!(archive_kind("https://x/dl?v=1&file=agent-aarch64-macos"), Some(Archive::Plain));
        assert_eq!(archive_kind("https://x/a/agent.exe"), Some(Archive::Plain));
        assert_eq!(archive_kind("https://x/a/agent.tar.bz2"), None);
    }

    #[test]
    fn its_own_build_first_then_npx() {
        let both = entry(&format!(
            r#"{{"id":"a","name":"A","version":"1","distribution":{{
                "binary":{{"{here}":{{"archive":"https://x/a.zip","cmd":"./a"}}}},
                "npx":{{"package":"a@1"}}}}}}"#,
            here = here()
        ));
        assert_eq!(both.listing().via, Some("binary"));
        let bz2 = entry(&format!(
            r#"{{"id":"a","name":"A","distribution":{{
                "binary":{{"{here}":{{"archive":"https://x/a.tar.bz2","cmd":"./a"}}}},
                "uvx":{{"package":"a==1"}}}}}}"#,
            here = here()
        ));
        assert_eq!(bz2.listing().via, Some("uvx"), "what can't be unpacked falls back");
        let other = entry(
            r#"{"id":"a","name":"A","distribution":{"binary":{"plan9-mips":{"archive":"https://x/a.zip","cmd":"./a"}}}}"#,
        );
        assert_eq!(other.listing().via, None);
        let err = prepare(Path::new("/nonexistent"), &other).unwrap_err();
        assert_eq!(err.downcast_ref::<UserError>(), Some(&UserError::AcpNoBuild { agent: "A".into() }));
    }

    #[test]
    fn icons_only_from_the_registry() {
        let e = entry(r#"{"id":"a","name":"A","icon":"https://evil.example/a.svg"}"#);
        assert_eq!(e.listing().icon, None);
        let e = entry(r#"{"id":"a","name":"A","icon":"https://cdn.agentclientprotocol.com/registry/v1/latest/a.svg"}"#);
        assert!(e.listing().icon.is_some());
    }

    #[test]
    fn the_program_stays_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        std::fs::write(dir.path().join("bin/agent"), "").unwrap();
        assert_eq!(program_in(dir.path(), "./bin/agent").unwrap(), dir.path().join("bin/agent"));
        assert!(program_in(dir.path(), "../agent").is_err());
        assert!(program_in(dir.path(), "/bin/sh").is_err());
        assert!(program_in(dir.path(), "./bin/none").is_err());
    }

    #[test]
    fn zips_unpack_inside_their_folder() {
        let mut bytes = io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut bytes);
            let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
            writer.start_file("dist/agent", options).unwrap();
            writer.write_all(b"#!/bin/sh\n").unwrap();
            writer.finish().unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        bytes.set_position(0);
        unpack_zip(bytes.clone(), dir.path(), 64).unwrap();
        assert!(program_in(dir.path(), "./dist/agent").is_ok());
        let err = unpack_zip(bytes, tempfile::tempdir().unwrap().path(), 4).unwrap_err();
        assert_eq!(err.to_string(), too_large().to_string());
    }

    #[test]
    fn a_tar_unpacks_up_to_its_limit() {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut header = tar::Header::new_gnu();
        header.set_size(1024);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, "bin/agent", &[0u8; 1024][..]).unwrap();
        let gz = tar.into_inner().unwrap().finish().unwrap();
        let dir = tempfile::tempdir().unwrap();
        unpack_tar_gz(&gz[..], dir.path(), 1024).unwrap();
        assert!(program_in(dir.path(), "./bin/agent").is_ok());
        let err = unpack_tar_gz(&gz[..], tempfile::tempdir().unwrap().path(), 1023).unwrap_err();
        assert_eq!(err.to_string(), too_large().to_string());
    }

    /// What a PAX header says an entry holds counts, not the plain header's size.
    #[test]
    fn a_tar_counts_the_size_a_pax_header_gives() {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        tar.append_pax_extensions([("size", &b"1024"[..])]).unwrap();
        let mut header = tar::Header::new_ustar();
        header.set_path("bin/agent").unwrap();
        header.set_size(0);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append(&header, &[0u8; 1024][..]).unwrap();
        let gz = tar.into_inner().unwrap().finish().unwrap();
        let err = unpack_tar_gz(&gz[..], tempfile::tempdir().unwrap().path(), 1023).unwrap_err();
        assert_eq!(err.to_string(), too_large().to_string());
        let dir = tempfile::tempdir().unwrap();
        unpack_tar_gz(&gz[..], dir.path(), 1024).unwrap();
        assert_eq!(std::fs::metadata(dir.path().join("bin/agent")).unwrap().len(), 1024);
    }

    /// A read-only folder that comes before its files still gets them.
    #[cfg(unix)]
    #[test]
    fn a_tar_fills_a_read_only_folder() {
        use std::os::unix::fs::PermissionsExt;
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut folder = tar::Header::new_gnu();
        folder.set_entry_type(tar::EntryType::Directory);
        folder.set_size(0);
        folder.set_mode(0o555);
        folder.set_cksum();
        tar.append_data(&mut folder, "bin/", io::empty()).unwrap();
        let mut file = tar::Header::new_gnu();
        file.set_size(4);
        file.set_mode(0o755);
        file.set_cksum();
        tar.append_data(&mut file, "bin/agent", &b"#!/x"[..]).unwrap();
        let gz = tar.into_inner().unwrap().finish().unwrap();
        let dir = tempfile::tempdir().unwrap();
        unpack_tar_gz(&gz[..], dir.path(), 1024).unwrap();
        assert!(program_in(dir.path(), "./bin/agent").is_ok());
        let mode = std::fs::metadata(dir.path().join("bin")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o555, "the folder keeps its mode");
        std::fs::set_permissions(dir.path().join("bin"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A program that links out of its folder is refused, and what it links to is left as it was.
    #[cfg(unix)]
    #[test]
    fn a_program_may_not_link_out_of_its_folder() {
        use std::os::unix::fs::PermissionsExt;
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("victim");
        std::fs::write(&target, "").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("bin")).unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join("bin/agent")).unwrap();
        assert!(program_in(dir.path(), "./bin/agent").is_err());
        std::os::unix::fs::symlink("real", dir.path().join("bin/inside")).unwrap();
        std::fs::write(dir.path().join("bin/real"), "").unwrap();
        assert!(program_in(dir.path(), "./bin/inside").is_ok(), "a link inside its folder is fine");
        assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_build_without_its_program_says_so_in_the_users_language() {
        let mut bytes = io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut bytes);
            writer.start_file("other", zip::write::SimpleFileOptions::default()).unwrap();
            writer.finish().unwrap();
        }
        // Served once from here, as the registry's host would.
        let body = bytes.into_inner();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        let e = entry(&format!(
            r#"{{"id":"a","name":"A","version":"1","distribution":{{
                "binary":{{"{here}":{{"archive":"http://127.0.0.1:{port}/a.zip","cmd":"./agent"}}}}}}}}"#,
            here = here()
        ));
        let root = tempfile::tempdir().unwrap();
        let err = prepare(root.path(), &e).unwrap_err();
        let user = err.downcast_ref::<UserError>().expect("a UserError");
        assert!(
            matches!(user, UserError::AcpBadBuild { agent, detail } if agent == "A" && detail.contains("./agent")),
            "{user:?}"
        );
        assert!(!root.path().join("a/1").exists(), "nothing is kept");
    }

    /// One agent of the live registry, downloaded and unpacked (or run through npx / uvx), answers the ACP
    /// handshake. `ACP_AGENT=vtcode cargo test -p duolo-engine a_live_agent -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the network"]
    fn a_live_agent_answers() {
        use std::io::BufRead;
        let id = std::env::var("ACP_AGENT").unwrap_or_else(|_| "vtcode".into());
        let entries = fetch().unwrap();
        let entry = entries.iter().find(|e| e.id == id).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let agent = prepare(dir.path(), entry).unwrap();
        let words = agent.acp.unwrap();
        println!("{id}: {words:?}");
        let mut cmd = duolo_core::process::command(&words[0]);
        cmd.args(&words[1..]).envs(agent.acp_env).current_dir(dir.path());
        cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
        let (mut child, tree) = duolo_core::process::spawn_tree(&mut cmd).unwrap();
        let init =
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}}"#;
        writeln!(child.stdin.as_mut().unwrap(), "{init}").unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in io::BufReader::new(stdout).lines().map_while(Result::ok) {
                let reply: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
                if reply["id"] == 1 {
                    let _ = tx.send(reply);
                    return;
                }
            }
        });
        let reply = rx.recv_timeout(Duration::from_secs(60));
        tree.kill(None, Duration::from_secs(2));
        let _ = child.kill();
        let _ = child.wait();
        let reply = reply.expect("no answer to initialize");
        println!("{id}: {}", reply["result"]["agentInfo"]);
        assert!(reply["result"]["protocolVersion"].is_number(), "{reply}");
    }

    /// The live registry parses and most of it runs here. `cargo test -p duolo-engine acp_registry -- --ignored`
    #[test]
    #[ignore = "needs the network"]
    fn the_live_registry() {
        let agents = fetch().unwrap();
        assert!(agents.len() > 20, "{}", agents.len());
        let runnable = agents.iter().filter(|a| a.listing().via.is_some()).count();
        println!("{runnable} of {} run here", agents.len());
        assert!(runnable * 2 > agents.len());
    }
}
