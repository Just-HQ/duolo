//! The tokens the agents used, from all their session records, not just those of Duolo's tasks (the way T3 Code's
//! usage page counts them). Each record format says where its sessions are and how a line tells the usage
//! ([`Format::usage`]); this reads them, keeps each reply's usage by the hour, and sums up a period.
//!
//! Reading every session takes a while the first time (gigabytes for a heavy user): what was read is kept in a file,
//! and afterwards only what was written since is read. It is read only when asked (the token pages are open), never
//! on a timer, and never with the engine's lock held. What was counted stays when its session file is deleted (Claude
//! Code deletes those a month old) until it is older than the longest period.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use duolo_core::tokens::{AgentTokens, ModelTokens, TokenBucket, TokenReport, Tokens};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::transcript::{self, Format, UsageState};

/// What is kept, in days: a little more than the longest period asked.
const KEEP_DAYS: u64 = 92;
/// The longest period asked, in days.
pub const MAX_DAYS: u32 = 90;
/// Asked again within this long, the records aren't read again.
const FRESH: Duration = Duration::from_secs(15);
/// Folders deeper than this under a root aren't looked in (a link back up would go on for ever).
const MAX_DEPTH: usize = 8;
/// The start of a file and the end of what was read of it, to tell it was written over rather than added to.
const GUARD_BYTES: usize = 64;
/// Bumped when what is kept changes meaning: an older file is read again from the start.
const VERSION: u32 = 2;
/// Records are kept by the quarter hour, the finest a time zone's offset goes: days and hours start at local midnight
/// and on the local hour in every zone (India's +5:30, Nepal's +5:45).
const QUARTER: u64 = 900;
/// Written to its file at most this often while agents keep adding to their sessions: what wasn't is read again from
/// the sessions next time.
const SAVE_EVERY: Duration = Duration::from_secs(300);

/// Where one kind of agent keeps its sessions ([`crate::Plugin::token_source`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenSource {
    pub agent: String,
    /// Its record format's name ([`transcript::format`]).
    format: String,
    pub roots: Vec<PathBuf>,
}

impl TokenSource {
    fn format(&self) -> &'static dyn Format {
        transcript::format(&self.format).expect("a source is made only for a known format")
    }
}

/// The usage read so far, kept in `file`. Shared by whoever asks: one reads at a time, the others wait for it.
#[derive(Debug)]
pub struct TokenLedger {
    file: PathBuf,
    inner: Mutex<Option<Ledger>>,
}

#[derive(Debug, Default)]
struct Ledger {
    saved: Saved,
    read_at: Option<Instant>,
    /// The sources last read, to read again at once when they change (an account added).
    sources: Vec<TokenSource>,
    /// When it was last written to its file, and whether it changed since.
    saved_at: Option<Instant>,
    unsaved: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    files: BTreeMap<PathBuf, Scanned>,
}

/// What was read of one session file.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Scanned {
    agent: String,
    /// Its length and when it was last written (Unix milliseconds) when it was read.
    len: u64,
    modified: u64,
    /// Read up to here: the end of its last whole line.
    offset: u64,
    guard: u64,
    /// The hash of the bytes just before `offset`.
    #[serde(default)]
    tail: u64,
    #[serde(default)]
    state: UsageState,
    /// The models of its records, by index.
    #[serde(default)]
    models: Vec<String>,
    #[serde(default)]
    records: Vec<Record>,
}

/// One reply: the quarter hour (Unix seconds / [`QUARTER`]), the model's index in [`Scanned::models`] (`u32::MAX`: not said), the
/// hash of its key (0: none, never the same as another) and the tokens by kind.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Record(u32, u32, u64, u64, u64, u64, u64);

impl Record {
    fn tokens(&self) -> Tokens {
        Tokens { input: self.3, cache_read: self.4, cache_write: self.5, output: self.6 }
    }

    fn set_tokens(&mut self, t: &Tokens) {
        (self.3, self.4, self.5, self.6) = (t.input, t.cache_read, t.cache_write, t.output);
    }
}

impl TokenLedger {
    pub fn new(file: PathBuf) -> Self {
        Self { file, inner: Mutex::new(None) }
    }

    /// The usage of the last `days` days (1 to [`MAX_DAYS`]; 1 is the last 24 hours, by the hour), the days starting
    /// at midnight `offset` minutes from UTC. Reads what was written since it last read, unless that was just now.
    /// The agents in it have only their ids: names and colors are the caller's to fill in.
    pub fn report(&self, sources: &[TokenSource], days: u32, offset: i32, now: SystemTime) -> TokenReport {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let ledger = inner.get_or_insert_with(|| Ledger { saved: load(&self.file), ..Ledger::default() });
        let fresh = ledger.read_at.is_some_and(|at| at.elapsed() < FRESH) && ledger.sources == sources;
        if !fresh {
            ledger.unsaved |= ledger.saved.scan(sources, now);
            if ledger.unsaved && ledger.saved_at.is_none_or(|at| at.elapsed() >= SAVE_EVERY) {
                ledger.saved_at = Some(Instant::now());
                ledger.unsaved = !save(&self.file, &ledger.saved);
            }
            ledger.read_at = Some(Instant::now());
            ledger.sources = sources.to_vec();
        }
        ledger.saved.report(days.clamp(1, MAX_DAYS), offset, now)
    }
}

fn load(file: &Path) -> Saved {
    let saved: Saved = fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    if saved.version == VERSION {
        saved
    } else {
        Saved { version: VERSION, ..Saved::default() }
    }
}

/// True when it was written. Not written, it is tried again the next time it is read (after [`SAVE_EVERY`]).
fn save(file: &Path, saved: &Saved) -> bool {
    let written = serde_json::to_vec(saved)
        .map_err(anyhow::Error::from)
        .and_then(|bytes| duolo_core::store::save_bytes(file, &bytes));
    if let Err(err) = &written {
        eprintln!("tokens: {err:#}");
    }
    written.is_ok()
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Saved {
    /// Reads what was written since; true when anything changed.
    fn scan(&mut self, sources: &[TokenSource], now: SystemTime) -> bool {
        let cutoff = now.checked_sub(Duration::from_secs(KEEP_DAYS * 86_400)).unwrap_or(UNIX_EPOCH);
        let oldest = (millis(cutoff) / 1000 / QUARTER) as u32;
        let mut seen = HashSet::new();
        let mut changed = false;
        for source in sources {
            let mut roots: Vec<PathBuf> = source.roots.iter().filter_map(|r| r.canonicalize().ok()).collect();
            roots.sort();
            roots.dedup();
            for root in roots {
                for (path, len, modified) in session_files(&root, cutoff) {
                    if !seen.insert(path.clone()) {
                        continue;
                    }
                    let entry = self.files.entry(path.clone()).or_default();
                    if entry.agent != source.agent || entry.len != len || entry.modified != millis(modified) {
                        changed |= read(entry, &path, source, len, millis(modified));
                    }
                }
            }
        }
        for file in self.files.values_mut() {
            let had = file.records.len();
            file.records.retain(|r| r.0 >= oldest);
            changed |= file.records.len() != had;
        }
        // A file gone (deleted, or its agent's package turned off) keeps what was counted until that is too old.
        let before = self.files.len();
        self.files.retain(|path, file| seen.contains(path) || !file.records.is_empty());
        changed | (self.files.len() != before)
    }

    fn report(&self, days: u32, offset: i32, now: SystemTime) -> TokenReport {
        let now_secs = millis(now) / 1000;
        let shift = i64::from(offset) * 60;
        let hourly = days == 1;
        // Buckets: local hours (the last 24, this one included) or local days (the last `days`, today included).
        let (count, length) = if hourly { (24usize, 3600i64) } else { (days as usize, 86_400) };
        let first = (now_secs as i64 + shift).div_euclid(length) - count as i64 + 1;
        let bucket_of = |quarter: u32| -> Option<usize> {
            let at = i64::from(quarter) * QUARTER as i64;
            let index = (at + shift).div_euclid(length) - first;
            (0..count as i64).contains(&index).then_some(index as usize)
        };

        // Each reply once, its biggest copy: the same one in two files (a session copied on resume or archived).
        let mut replies: HashMap<u64, (usize, &str, Option<&str>, Tokens)> = HashMap::new();
        let mut once: Vec<(usize, &str, Option<&str>, Tokens)> = Vec::new();
        let mut sessions: BTreeMap<&str, u32> = BTreeMap::new();
        for file in self.files.values() {
            let mut used = false;
            for record in &file.records {
                let Some(bucket) = bucket_of(record.0) else { continue };
                used = true;
                let model = file.models.get(record.1 as usize).map(String::as_str);
                let reply = (bucket, file.agent.as_str(), model, record.tokens());
                if record.2 == 0 {
                    once.push(reply);
                    continue;
                }
                replies.entry(record.2).and_modify(|had| had.3 = biggest(&had.3, &reply.3)).or_insert(reply);
            }
            if used {
                *sessions.entry(file.agent.as_str()).or_default() += 1;
            }
        }

        let mut agents: BTreeMap<&str, Tokens> = BTreeMap::new();
        let mut models: BTreeMap<(&str, &str), Tokens> = BTreeMap::new();
        let mut buckets: Vec<BTreeMap<&str, u64>> = vec![BTreeMap::new(); count];
        let mut total = Tokens::default();
        for (bucket, agent, model, tokens) in replies.into_values().chain(once) {
            total.add(&tokens);
            agents.entry(agent).or_default().add(&tokens);
            if let Some(model) = model {
                models.entry((agent, model)).or_default().add(&tokens);
            }
            *buckets[bucket].entry(agent).or_default() += tokens.total();
        }
        let mut agents: Vec<AgentTokens> = agents
            .into_iter()
            .map(|(agent, tokens)| AgentTokens {
                agent: agent.into(),
                name: agent.into(),
                color: None,
                tokens,
                sessions: sessions.get(agent).copied().unwrap_or(0),
            })
            .collect();
        agents.sort_by(|a, b| b.tokens.total().cmp(&a.tokens.total()).then_with(|| a.agent.cmp(&b.agent)));
        let mut models: Vec<ModelTokens> = models
            .into_iter()
            .map(|((agent, model), tokens)| ModelTokens { model: model.into(), agent: agent.into(), tokens })
            .collect();
        models.sort_by(|a, b| b.tokens.total().cmp(&a.tokens.total()).then_with(|| a.model.cmp(&b.model)));
        let buckets = buckets
            .into_iter()
            .enumerate()
            .map(|(i, by)| TokenBucket {
                start: ((first + i as i64) * length - shift).max(0) as u64,
                agents: agents.iter().map(|a| by.get(a.agent.as_str()).copied().unwrap_or(0)).collect(),
            })
            .collect();
        TokenReport {
            at: millis(now),
            days,
            hourly,
            total,
            sessions: sessions.values().sum(),
            agents,
            models,
            buckets,
            request: None,
        }
    }
}

fn biggest(a: &Tokens, b: &Tokens) -> Tokens {
    Tokens {
        input: a.input.max(b.input),
        cache_read: a.cache_read.max(b.cache_read),
        cache_write: a.cache_write.max(b.cache_write),
        output: a.output.max(b.output),
    }
}

/// The `.jsonl` files under `root` (its real path) written since `cutoff`, by their real paths, with their lengths and
/// when they were written. Only links are resolved: what is under a real folder is already at its real path.
fn session_files(root: &Path, cutoff: SystemTime) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut found = Vec::new();
    let mut dirs = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = dirs.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            // Follows links: an account's folder links to the shared one.
            let (path, is_dir) = if kind.is_symlink() {
                let Ok(path) = entry.path().canonicalize() else { continue };
                let is_dir = path.is_dir();
                (path, is_dir)
            } else {
                (entry.path(), kind.is_dir())
            };
            if is_dir {
                if depth < MAX_DEPTH {
                    dirs.push((path, depth + 1));
                }
                continue;
            }
            if path.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            let meta = if kind.is_symlink() { fs::metadata(&path) } else { entry.metadata() };
            let Ok(meta) = meta else { continue };
            // Only plain files: opening a pipe would wait for it to be written to.
            if !meta.is_file() {
                continue;
            }
            let Ok(modified) = meta.modified() else { continue };
            if modified >= cutoff {
                found.push((path, meta.len(), modified));
            }
        }
    }
    found
}

/// Reads what was added to `path` since `file` was read, or all of it again when it was written over. True when
/// anything changed.
fn read(file: &mut Scanned, path: &Path, source: &TokenSource, len: u64, modified: u64) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let mut head = vec![0; GUARD_BYTES];
    let head_len = read_up_to(&mut f, &mut head);
    let guard = hash(&head[..head_len]);
    // Written over with the same start (the same session header) and no shorter: what was read isn't there any more.
    let tail = hash_before(&mut f, file.offset);
    if file.agent != source.agent || len < file.offset || guard != file.guard || tail != file.tail {
        *file = Scanned { agent: source.agent.clone(), guard, ..Scanned::default() };
    }
    file.len = len;
    file.modified = modified;
    if f.seek(SeekFrom::Start(file.offset)).is_err() {
        return true;
    }
    let format = source.format();
    let markers = format.usage_markers();
    let mut reader = BufReader::new(f);
    let mut line = Vec::new();
    // The last few replies read, to put a repeated one (a line for each part of it) together with the first.
    let mut recent: Vec<(u64, usize)> =
        file.records.iter().enumerate().rev().take(RECENT).filter(|(_, r)| r.2 != 0).map(|(i, r)| (r.2, i)).collect();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            // The line being written now: read next time.
            Ok(_) if line.last() != Some(&b'\n') => break,
            Ok(n) => file.offset += n as u64,
        }
        let Ok(text) = std::str::from_utf8(&line) else { continue };
        if !markers.iter().any(|m| text.contains(m)) {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(text) else { continue };
        let Some(usage) = format.usage(&value, &mut file.state) else { continue };
        let at = timestamp(&value).unwrap_or(modified / 1000);
        let model = match usage.model {
            Some(model) => match file.models.iter().position(|m| *m == model) {
                Some(i) => i as u32,
                None => {
                    file.models.push(model);
                    (file.models.len() - 1) as u32
                }
            },
            None => u32::MAX,
        };
        let key = usage.key.map(|k| hash(format!("{}\0{k}", source.agent).as_bytes()).max(1)).unwrap_or(0);
        if let Some(&(_, i)) = recent.iter().find(|(k, _)| key != 0 && *k == key) {
            let had = file.records[i].tokens();
            file.records[i].set_tokens(&biggest(&had, &usage.tokens));
            continue;
        }
        let mut record = Record((at / QUARTER) as u32, model, key, 0, 0, 0, 0);
        record.set_tokens(&usage.tokens);
        file.records.push(record);
        if key != 0 {
            recent.insert(0, (key, file.records.len() - 1));
            recent.truncate(RECENT);
        }
    }
    file.tail = hash_before(reader.get_mut(), file.offset);
    true
}

/// The hash of the [`GUARD_BYTES`] (or fewer, at the start) before `end`.
fn hash_before(f: &mut File, end: u64) -> u64 {
    let start = end.saturating_sub(GUARD_BYTES as u64);
    let mut bytes = vec![0; (end - start) as usize];
    let read = f.seek(SeekFrom::Start(start)).map_or(0, |_| read_up_to(f, &mut bytes));
    hash(&bytes[..read])
}

/// How many replies back a repeated line is looked for.
const RECENT: usize = 16;

fn read_up_to(f: &mut File, buf: &mut [u8]) -> usize {
    let mut filled = 0;
    while filled < buf.len() {
        match f.read(&mut buf[filled..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => filled += n,
        }
    }
    filled
}

/// FNV-1a: the same everywhere and in every build, unlike `std`'s hasher.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// The line's `timestamp` (Unix seconds): RFC 3339, or Unix milliseconds.
fn timestamp(line: &Value) -> Option<u64> {
    match &line["timestamp"] {
        Value::String(text) => chrono::DateTime::parse_from_rfc3339(text).ok().map(|t| t.timestamp().max(0) as u64),
        Value::Number(n) => n.as_u64().map(|ms| if ms > 100_000_000_000 { ms / 1000 } else { ms }),
        _ => None,
    }
}

/// The format named `name`, for a [`TokenSource`].
pub(crate) fn source(agent: &str, format: &str, roots: Vec<PathBuf>) -> Option<TokenSource> {
    let found = transcript::format(format)?;
    (!found.usage_markers().is_empty()).then(|| TokenSource { agent: agent.into(), format: format.into(), roots })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn claude_line(at: &str, id: &str, input: u64, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{at}","requestId":"r{id}","message":{{"id":"m{id}","model":"claude-opus-5-5","usage":{{"input_tokens":{input},"cache_read_input_tokens":100,"output_tokens":{output}}}}}}}"#
        )
    }

    fn write(path: &Path, lines: &[String]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
        for line in lines {
            writeln!(f, "{line}").unwrap();
        }
    }

    fn claude(root: &Path) -> TokenSource {
        source("claude", "claude", vec![root.join("projects")]).unwrap()
    }

    fn at(stamp: &str) -> SystemTime {
        let secs = chrono::DateTime::parse_from_rfc3339(stamp).unwrap().timestamp() as u64;
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn counts_each_reply_once_across_its_lines_and_copies() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("projects/-work/a.jsonl");
        // Two lines of one reply (the second with the final output), then another reply.
        write(
            &session,
            &[
                claude_line("2026-12-15T10:00:00Z", "1", 10, 1),
                claude_line("2026-12-15T10:00:01Z", "1", 10, 5),
                claude_line("2026-12-15T11:30:00Z", "2", 20, 7),
            ],
        );
        // A resumed session's copy of the first reply.
        write(&dir.path().join("projects/-work/b.jsonl"), &[claude_line("2026-12-15T10:00:00Z", "1", 10, 5)]);
        let ledger = TokenLedger::new(dir.path().join("tokens.json"));
        let now = at("2026-12-15T12:00:00Z");
        let report = ledger.report(&[claude(dir.path())], 1, 0, now);
        assert_eq!(report.total, Tokens { input: 30, cache_read: 200, cache_write: 0, output: 12 });
        assert_eq!(report.sessions, 2);
        assert_eq!(report.agents[0].agent, "claude");
        assert_eq!(report.models[0].model, "claude-opus-5-5");
        assert!(report.hourly);
        assert_eq!(report.buckets.len(), 24);
        // The last bucket is this hour.
        assert_eq!(report.buckets[21].start, millis(at("2026-12-15T10:00:00Z")) / 1000);
        assert_eq!(report.buckets[21].agents, vec![115]);
        assert_eq!(report.buckets[22].agents, vec![127]);

        // Added to later: only the new line is read, from the file kept.
        write(&session, &[claude_line("2026-12-15T11:40:00Z", "3", 1, 1)]);
        let again = TokenLedger::new(dir.path().join("tokens.json"));
        let report = again.report(&[claude(dir.path())], 7, 0, now);
        assert_eq!(report.total.input, 31);
        assert!(!report.hourly);
        assert_eq!(report.buckets.len(), 7);
        assert_eq!(report.buckets[6].agents, vec![115 + 127 + 102]);
    }

    #[test]
    fn days_start_at_the_local_midnight() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("projects/-w/a.jsonl"), &[claude_line("2026-12-14T23:30:00Z", "1", 1, 0)]);
        let ledger = TokenLedger::new(dir.path().join("tokens.json"));
        let now = at("2026-12-15T12:00:00Z");
        // UTC: yesterday. Eight hours ahead of it: already today there.
        let utc = ledger.report(&[claude(dir.path())], 2, 0, now);
        assert_eq!(utc.buckets.iter().map(|b| b.agents[0]).collect::<Vec<_>>(), vec![101, 0]);
        let ahead = ledger.report(&[claude(dir.path())], 2, 480, now);
        assert_eq!(ahead.buckets.iter().map(|b| b.agents[0]).collect::<Vec<_>>(), vec![0, 101]);
        assert_eq!(ahead.buckets[1].start, millis(at("2026-12-14T16:00:00Z")) / 1000);
    }

    #[test]
    fn hours_and_days_are_local_in_half_hour_zones() {
        let dir = tempfile::tempdir().unwrap();
        // 23:50 local in India (+5:30): the day before, the 23:00 hour there.
        write(&dir.path().join("projects/-w/a.jsonl"), &[claude_line("2026-12-14T18:20:00Z", "1", 1, 0)]);
        let ledger = TokenLedger::new(dir.path().join("tokens.json"));
        let now = at("2026-12-15T06:00:00Z");
        let days = ledger.report(&[claude(dir.path())], 2, 330, now);
        assert_eq!(days.buckets.iter().map(|b| b.agents[0]).collect::<Vec<_>>(), vec![101, 0]);
        assert_eq!(days.buckets[1].start, millis(at("2026-12-14T18:30:00Z")) / 1000);
        let hours = ledger.report(&[claude(dir.path())], 1, 330, now);
        // Now is 11:30 there: the last bucket is the 11:00 hour, the 23:00 one twelve before it.
        assert_eq!(hours.buckets[23].start, millis(at("2026-12-15T05:30:00Z")) / 1000);
        assert_eq!(hours.buckets[11].start, millis(at("2026-12-14T17:30:00Z")) / 1000);
        assert_eq!(hours.buckets[11].agents, vec![101]);
    }

    #[test]
    fn keeps_what_was_counted_when_a_session_file_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("projects/-w/old.jsonl");
        write(&old, &[claude_line("2026-12-10T10:00:00Z", "1", 40, 0)]);
        let now = at("2026-12-15T12:00:00Z");
        assert_eq!(
            TokenLedger::new(dir.path().join("tokens.json")).report(&[claude(dir.path())], 7, 0, now).total.input,
            40
        );
        fs::remove_file(&old).unwrap();
        let again = TokenLedger::new(dir.path().join("tokens.json"));
        assert_eq!(again.report(&[claude(dir.path())], 7, 0, now).total.input, 40);
        // Its agent no longer asked about (its package turned off): still there.
        assert_eq!(again.report(&[], 7, 0, now).total.input, 40);
        // Gone when it is older than what is kept.
        let later = now + Duration::from_secs(KEEP_DAYS * 86_400);
        let third = TokenLedger::new(dir.path().join("tokens.json"));
        assert_eq!(third.report(&[claude(dir.path())], MAX_DAYS, 0, later).total.input, 0);
        assert!(load(&dir.path().join("tokens.json")).files.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_linked_to_from_another_account_counts_once() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("shared/projects/-w/a.jsonl"), &[claude_line("2026-12-15T10:00:00Z", "1", 9, 0)]);
        fs::create_dir_all(dir.path().join("account")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("shared/projects"), dir.path().join("account/projects")).unwrap();
        let both = source("claude", "claude", vec![dir.path().join("shared/projects"), dir.path().join("account")]);
        let report =
            TokenLedger::new(dir.path().join("tokens.json")).report(&[both.unwrap()], 1, 0, at("2026-12-15T12:00:00Z"));
        assert_eq!((report.total.input, report.sessions), (9, 1));
    }

    #[test]
    fn pi_replies_of_two_sessions_with_one_id_both_count() {
        let dir = tempfile::tempdir().unwrap();
        let session = |id: &str| {
            [
                format!(r#"{{"type":"session","version":3,"id":"{id}","timestamp":"2026-12-15T10:00:00Z","cwd":"/w"}}"#),
                r#"{"type":"message","id":"a1b2c3d4","timestamp":"2026-12-15T10:00:01Z","message":{"role":"assistant","model":"m","usage":{"input":10,"output":2,"cacheRead":0,"cacheWrite":0}}}"#.to_string(),
            ]
        };
        write(&dir.path().join("sessions/--w--/one.jsonl"), &session("s1"));
        write(&dir.path().join("sessions/--w--/two.jsonl"), &session("s2"));
        let pi = source("pi", "pi", vec![dir.path().join("sessions")]).unwrap();
        let report = TokenLedger::new(dir.path().join("tokens.json")).report(&[pi], 1, 0, at("2026-12-15T12:00:00Z"));
        assert_eq!(report.total.input, 20);
    }

    #[test]
    fn a_codex_session_moved_to_the_archive_counts_once() {
        let dir = tempfile::tempdir().unwrap();
        let lines = [
            r#"{"timestamp":"2026-12-15T10:00:00Z","type":"session_meta","payload":{"id":"s1","cwd":"/w"}}"#,
            r#"{"timestamp":"2026-12-15T10:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":15},"last_token_usage":{"input_tokens":10,"output_tokens":5}}}}"#,
        ]
        .map(str::to_string);
        let live = dir.path().join("sessions/2026/12/15/rollout-s1.jsonl");
        write(&live, &lines);
        let codex =
            || source("codex", "codex", vec![dir.path().join("sessions"), dir.path().join("archived_sessions")]);
        let ledger = TokenLedger::new(dir.path().join("tokens.json"));
        let now = at("2026-12-15T12:00:00Z");
        assert_eq!(ledger.report(&[codex().unwrap()], 1, 0, now).total.input, 10);
        // Moved between two reads: what was counted at the old path stays, and is the same requests.
        fs::create_dir_all(dir.path().join("archived_sessions")).unwrap();
        fs::rename(&live, dir.path().join("archived_sessions/rollout-s1.jsonl")).unwrap();
        let again = TokenLedger::new(dir.path().join("tokens.json"));
        assert_eq!(again.report(&[codex().unwrap()], 1, 0, now).total.input, 10);
    }

    #[test]
    fn a_file_written_over_with_the_same_start_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("projects/-w/a.jsonl");
        let header = r#"{"type":"summary","summary":"a header line longer than the guard at the start of the file"}"#;
        write(&session, &[header.to_string(), claude_line("2026-12-15T10:00:00Z", "1", 10, 0)]);
        let now = at("2026-12-15T12:00:00Z");
        assert_eq!(
            TokenLedger::new(dir.path().join("tokens.json")).report(&[claude(dir.path())], 1, 0, now).total.input,
            10
        );
        fs::remove_file(&session).unwrap();
        write(&session, &[header.to_string(), claude_line("2026-12-15T10:00:00Z", "1", 100, 0)]);
        let again = TokenLedger::new(dir.path().join("tokens.json"));
        assert_eq!(again.report(&[claude(dir.path())], 1, 0, now).total.input, 100);
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_named_like_a_session_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("projects/-w")).unwrap();
        let made =
            std::process::Command::new("mkfifo").arg(dir.path().join("projects/-w/pipe.jsonl")).status().unwrap();
        assert!(made.success());
        write(&dir.path().join("projects/-w/a.jsonl"), &[claude_line("2026-12-15T10:00:00Z", "1", 3, 0)]);
        let ledger = TokenLedger::new(dir.path().join("tokens.json"));
        assert_eq!(ledger.report(&[claude(dir.path())], 1, 0, at("2026-12-15T12:00:00Z")).total.input, 3);
    }

    #[test]
    fn codex_counts_each_request_once() {
        let dir = tempfile::tempdir().unwrap();
        let token_count = |total: u64, input: u64, cached: u64| {
            format!(
                r#"{{"timestamp":"2026-12-15T10:00:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":{total}}},"last_token_usage":{{"input_tokens":{input},"cached_input_tokens":{cached},"output_tokens":5}}}}}}}}"#
            )
        };
        let lines = [
            r#"{"timestamp":"2026-12-15T10:00:00Z","type":"session_meta","payload":{"id":"s1","cwd":"/w"}}"#
                .to_string(),
            r#"{"timestamp":"2026-12-15T10:00:00Z","type":"turn_context","payload":{"model":"gpt-5.5"}}"#.to_string(),
            token_count(105, 100, 60),
            // Said again with a rate limit update: no new request.
            token_count(105, 100, 60),
            token_count(230, 120, 100),
        ];
        write(&dir.path().join("sessions/2026/12/15/rollout-s1.jsonl"), &lines);
        // Archived with the same requests in it.
        write(&dir.path().join("archived_sessions/rollout-s1.jsonl"), &lines);
        let codex = source("codex", "codex", vec![dir.path().join("sessions"), dir.path().join("archived_sessions")]);
        let ledger = TokenLedger::new(dir.path().join("tokens.json"));
        let report = ledger.report(&[codex.unwrap()], 1, 0, at("2026-12-15T12:00:00Z"));
        assert_eq!(report.total, Tokens { input: 60, cache_read: 160, cache_write: 0, output: 10 });
        assert_eq!(report.models[0].model, "gpt-5.5");
    }

    #[test]
    fn a_file_written_over_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("projects/-w/a.jsonl");
        write(&session, &[claude_line("2026-12-15T10:00:00Z", "1", 50, 0)]);
        let ledger = TokenLedger::new(dir.path().join("tokens.json"));
        let now = at("2026-12-15T12:00:00Z");
        assert_eq!(ledger.report(&[claude(dir.path())], 1, 0, now).total.input, 50);
        fs::remove_file(&session).unwrap();
        write(&session, &[claude_line("2026-12-15T10:00:00Z", "9", 7, 0)]);
        let again = TokenLedger::new(dir.path().join("tokens.json"));
        assert_eq!(again.report(&[claude(dir.path())], 1, 0, now).total.input, 7);
        // The partly written last line waits for the rest.
        let mut f = fs::OpenOptions::new().append(true).open(&session).unwrap();
        write!(f, "{}", &claude_line("2026-12-15T11:00:00Z", "8", 3, 0)[..40]).unwrap();
        let third = TokenLedger::new(dir.path().join("tokens.json"));
        assert_eq!(third.report(&[claude(dir.path())], 1, 0, now).total.input, 7);
    }
}
