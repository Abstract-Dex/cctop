//! Joins registry entries and transcripts into one `Snapshot`: the list of
//! sessions every output (live screen, `list`, `--json`, `doctor`) shows.
//!
//! `Poller` keeps each `Transcript` between polls so only appended bytes are
//! read (ADR-0003). Call `poll` once per refresh.

use crate::registry::{self, RegistryEntry};
use crate::transcript::{Transcript, Usage};
use crate::window::context_window;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What to poll and how to judge it.
#[derive(Debug, Clone)]
pub struct Options {
    pub config_dir: PathBuf,
    /// `--window`: overrides the context window for every session.
    pub window: Option<u64>,
    /// `--since`: closed sessions older than this are left out. `None` = all.
    pub since: Option<Duration>,
}

/// Everything cctop knows at one moment.
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    /// Seconds since the epoch.
    pub generated_at: u64,
    pub config_dir: String,
    /// Whether the config folder exists. If not, Claude Code is not set up.
    pub config_found: bool,
    pub sessions: Vec<Session>,
    /// Transcript lines that did not parse, across all files read.
    pub unreadable_lines: u64,
}

/// One session, running or closed.
#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub id: String,
    /// Registry name, else the AI-written title, else the id's first block.
    pub name: String,
    /// The session's working folder.
    pub folder: Option<String>,
    /// `busy`, `idle` (or another registry value) when running; `closed` otherwise.
    pub status: String,
    pub running: bool,
    pub pid: Option<i32>,
    pub entrypoint: Option<String>,
    pub version: Option<String>,
    pub model: Option<String>,
    /// Context in use on the latest main-chain API call.
    pub context: u64,
    pub context_window: u64,
    /// A compaction happened since the last API call, so `context` is stale.
    pub compacted: bool,
    pub compactions: u32,
    pub last_turn: Usage,
    /// Context in use per main-chain API call, oldest first.
    pub history: Vec<u64>,
    pub api_calls: usize,
    pub totals: Usage,
    /// Number of subagent transcripts.
    pub subagents: usize,
    pub subagent_totals: Usage,
    /// Seconds since the epoch of the last write to the transcript.
    pub last_active: u64,
}

impl Session {
    /// Context in use as a fraction of the context window.
    pub fn context_fraction(&self) -> f64 {
        if self.context_window == 0 {
            return 0.0;
        }
        self.context as f64 / self.context_window as f64
    }

    /// The model is working (registry status `busy`).
    pub fn is_busy(&self) -> bool {
        self.status == "busy"
    }

    /// Output tokens of the session and its subagents.
    pub fn all_output(&self) -> u64 {
        self.totals.output + self.subagent_totals.output
    }
}

/// The first block of a session id, used where a name is missing or hidden.
pub fn short_id(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}

impl Snapshot {
    /// Privacy mode: replaces session names and folders so nothing that could
    /// identify the user's work is shown (ADR-0002 point 5).
    pub fn redact(&mut self) {
        self.config_dir = crate::config_dir::tilde(Path::new(&self.config_dir));
        for session in &mut self.sessions {
            session.name = short_id(&session.id).to_string();
            session.folder = None;
        }
    }

    pub fn running(&self) -> impl Iterator<Item = &Session> {
        self.sessions.iter().filter(|s| s.running)
    }
}

/// Keeps parsed transcripts between polls.
#[derive(Default)]
pub struct Poller {
    transcripts: HashMap<PathBuf, Transcript>,
}

impl Poller {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lists running and recent sessions and brings their numbers up to date.
    pub fn poll(&mut self, opts: &Options) -> Snapshot {
        let now = SystemTime::now();
        let running = registry::read_running(&opts.config_dir);
        let found = list_transcripts(&opts.config_dir.join("projects"));
        let cutoff = opts.since.and_then(|d| now.checked_sub(d));

        // Which transcript each session uses: running ones always, closed ones
        // only if written to since the cutoff.
        let mut chosen: Vec<(String, Option<PathBuf>)> = Vec::new();
        for entry in &running {
            let path = found.get(&entry.session_id).map(|(p, _)| p.clone());
            chosen.push((entry.session_id.clone(), path));
        }
        for (id, (path, modified)) in &found {
            let is_running = running.iter().any(|e| &e.session_id == id);
            let recent = cutoff.is_none_or(|c| *modified >= c);
            if !is_running && recent {
                chosen.push((id.clone(), Some(path.clone())));
            }
        }

        let mut touched: HashSet<PathBuf> = HashSet::new();
        let mut sessions = Vec::new();
        for (id, path) in chosen {
            let entry = running.iter().find(|e| e.session_id == id);
            if let Some(path) = &path {
                self.update(path, &mut touched);
            }
            let main = path.as_ref().and_then(|p| self.transcripts.get(p));
            if entry.is_none() && main.is_none_or(|t| t.api_calls() == 0) {
                continue; // a closed session that never got a reply
            }
            let (subagents, subagent_totals) = match &path {
                Some(path) => self.read_subagents(path, &mut touched),
                None => (0, Usage::default()),
            };
            let main = path.as_ref().and_then(|p| self.transcripts.get(p));
            sessions.push(build_session(
                id,
                entry,
                main,
                opts.window,
                subagents,
                subagent_totals,
            ));
        }

        // Forget transcripts we no longer show, so memory stays flat.
        self.transcripts.retain(|path, _| touched.contains(path));
        let unreadable_lines = self.transcripts.values().map(|t| t.unreadable_lines).sum();

        sort_recent(&mut sessions);
        Snapshot {
            generated_at: epoch_secs(now),
            config_dir: opts.config_dir.display().to_string(),
            config_found: opts.config_dir.is_dir(),
            sessions,
            unreadable_lines,
        }
    }

    /// Brings one transcript up to date, parsing it in full the first time.
    fn update(&mut self, path: &Path, touched: &mut HashSet<PathBuf>) -> &Transcript {
        touched.insert(path.to_path_buf());
        let t = self
            .transcripts
            .entry(path.to_path_buf())
            .or_insert_with(|| Transcript::new(path.to_path_buf()));
        t.update();
        t
    }

    /// Counts and sums the subagent transcripts that belong to `main`.
    fn read_subagents(&mut self, main: &Path, touched: &mut HashSet<PathBuf>) -> (usize, Usage) {
        let dir = main.with_extension("").join("subagents");
        let mut files = Vec::new();
        collect_jsonl(&dir, &mut files);
        let mut totals = Usage::default();
        for file in &files {
            totals.add(&self.update(file, touched).totals);
        }
        (files.len(), totals)
    }
}

fn build_session(
    id: String,
    entry: Option<&RegistryEntry>,
    main: Option<&Transcript>,
    window_flag: Option<u64>,
    subagents: usize,
    subagent_totals: Usage,
) -> Session {
    let empty = Transcript::new(PathBuf::new());
    let t = main.unwrap_or(&empty);
    let name = entry
        .and_then(|e| e.name.clone())
        .filter(|n| !n.is_empty())
        .or_else(|| t.title.clone())
        .unwrap_or_else(|| short_id(&id).to_string());
    let status = match entry {
        Some(e) => e.status.clone().unwrap_or_else(|| "idle".to_string()),
        None => "closed".to_string(),
    };
    let last_active = t
        .modified
        .map(epoch_secs)
        .or_else(|| entry.and_then(|e| e.started_at).map(|ms| ms / 1000))
        .unwrap_or(0);
    Session {
        name,
        folder: entry.and_then(|e| e.cwd.clone()).or_else(|| t.cwd.clone()),
        status,
        running: entry.is_some(),
        pid: entry.map(|e| e.pid),
        entrypoint: entry.and_then(|e| e.entrypoint.clone()),
        version: entry.and_then(|e| e.version.clone()),
        model: t.model.clone(),
        context: t.context,
        context_window: context_window(
            window_flag,
            t.requested_model.as_deref(),
            t.model.as_deref(),
            t.peak_context,
        ),
        compacted: t.compacted,
        compactions: t.compactions,
        last_turn: t.last_turn,
        history: t.history.clone(),
        api_calls: t.api_calls(),
        totals: t.totals,
        subagents,
        subagent_totals,
        last_active,
        id,
    }
}

/// Running sessions first, then most recently active.
pub fn sort_recent(sessions: &mut [Session]) {
    sessions.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then(b.last_active.cmp(&a.last_active))
            .then(a.id.cmp(&b.id))
    });
}

/// Every `projects/*/<sessionId>.jsonl`, by session id. When a session id
/// appears under several folders, the newest file wins (docs/data-sources.md).
fn list_transcripts(projects: &Path) -> HashMap<String, (PathBuf, SystemTime)> {
    let mut found: HashMap<String, (PathBuf, SystemTime)> = HashMap::new();
    let Ok(folders) = std::fs::read_dir(projects) else {
        return found;
    };
    for folder in folders.flatten() {
        let Ok(files) = std::fs::read_dir(folder.path()) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(String::from) else {
                continue;
            };
            let Ok(modified) = file.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            match found.get(&id) {
                Some((_, newest)) if *newest >= modified => {}
                _ => {
                    found.insert(id, (path, modified));
                }
            }
        }
    }
    found
}

/// Every `*.jsonl` under `dir`, recursively. Other extensions (one was seen
/// named `calls.jsonl.record`) are ignored.
fn collect_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(items) = std::fs::read_dir(dir) else {
        return;
    };
    for item in items.flatten() {
        let path = item.path();
        let Ok(kind) = item.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_jsonl(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
    out.sort();
}

/// Parses `--since`: `all`, or a number with `s`, `m`, `h` or `d`.
pub fn parse_since(text: &str) -> Result<Option<Duration>, String> {
    if text == "all" {
        return Ok(None);
    }
    let (number, unit) = text.split_at(text.len().saturating_sub(1));
    let seconds = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        _ => {
            return Err(format!(
                "expected `all` or a duration like 24h, 30m, 7d; got `{text}`"
            ));
        }
    };
    let number: u64 = number
        .parse()
        .map_err(|_| format!("expected `all` or a duration like 24h, 30m, 7d; got `{text}`"))?;
    Ok(Some(Duration::from_secs(number * seconds)))
}

pub fn epoch_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_durations() {
        assert_eq!(parse_since("all"), Ok(None));
        assert_eq!(parse_since("24h"), Ok(Some(Duration::from_secs(86_400))));
        assert_eq!(parse_since("7d"), Ok(Some(Duration::from_secs(7 * 86_400))));
        assert!(parse_since("soon").is_err());
        assert!(parse_since("").is_err());
    }
}
