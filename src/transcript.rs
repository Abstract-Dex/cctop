//! Incremental parser for one transcript `.jsonl` file (ADR-0003).
//!
//! A transcript is append-only while its session runs, so we remember the byte
//! offset we have read up to and, on each poll, read only the new bytes. See
//! `docs/data-sources.md` for the record formats this understands.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::SystemTime;

/// How many context-in-use samples to keep for the trend sparkline.
pub const HISTORY_LEN: usize = 48;

/// Token counts from one API call, or summed over many.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
}

impl Usage {
    /// What the model read on this call: the "context in use" formula.
    pub fn context(&self) -> u64 {
        self.input + self.cache_write + self.cache_read
    }

    pub fn add(&mut self, other: &Usage) {
        self.input += other.input;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
        self.output += other.output;
    }
}

/// The parsed state of one transcript file, kept between polls.
#[derive(Debug)]
pub struct Transcript {
    pub path: PathBuf,
    offset: u64,
    /// Bytes after the last newline: a line Claude Code is still writing.
    partial: Vec<u8>,
    /// Keys of API calls already counted (see `call_key`).
    seen: HashSet<String>,
    /// Context in use on the latest main-chain API call.
    pub context: u64,
    /// Highest context in use ever seen; ADR-0004 rule 3 needs it.
    pub peak_context: u64,
    /// Usage of the latest main-chain API call.
    pub last_turn: Usage,
    /// Context in use after each main-chain API call, oldest first.
    pub history: Vec<u64>,
    pub totals: Usage,
    pub model: Option<String>,
    pub requested_model: Option<String>,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub compactions: u32,
    /// A compaction happened after the latest main-chain API call, so
    /// `context` is stale until the next one.
    pub compacted: bool,
    /// Complete lines that did not parse as JSON. Reported by `doctor`.
    pub unreadable_lines: u64,
    /// Modification time at the last poll.
    pub modified: Option<SystemTime>,
}

impl Transcript {
    pub fn new(path: PathBuf) -> Self {
        Transcript {
            path,
            offset: 0,
            partial: Vec::new(),
            seen: HashSet::new(),
            context: 0,
            peak_context: 0,
            last_turn: Usage::default(),
            history: Vec::new(),
            totals: Usage::default(),
            model: None,
            requested_model: None,
            title: None,
            cwd: None,
            compactions: 0,
            compacted: false,
            unreadable_lines: 0,
            modified: None,
        }
    }

    pub fn api_calls(&self) -> usize {
        self.seen.len()
    }

    /// Reads whatever was appended since the last call. Errors (file gone,
    /// unreadable) leave the previous state in place: a transcript that
    /// vanishes mid-poll should not blank the screen.
    pub fn update(&mut self) {
        let Ok(meta) = std::fs::metadata(&self.path) else {
            return;
        };
        self.modified = meta.modified().ok();
        let size = meta.len();
        if size < self.offset {
            // The file shrank, so it was rewritten: start over.
            let modified = self.modified;
            *self = Transcript::new(std::mem::take(&mut self.path));
            self.modified = modified;
        }
        if size == self.offset {
            return;
        }
        let Ok(mut file) = File::open(&self.path) else {
            return;
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut chunk = Vec::with_capacity((size - self.offset) as usize);
        // `take` so a file still growing does not make us read past `size`;
        // the rest is picked up on the next poll.
        if file
            .take(size - self.offset)
            .read_to_end(&mut chunk)
            .is_err()
        {
            return;
        }
        self.offset += chunk.len() as u64;
        self.partial.extend_from_slice(&chunk);

        let Some(last_newline) = self.partial.iter().rposition(|&b| b == b'\n') else {
            return;
        };
        let rest = self.partial.split_off(last_newline + 1);
        let complete = std::mem::replace(&mut self.partial, rest);
        for line in complete.split(|&b| b == b'\n') {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            match serde_json::from_slice::<Record>(line) {
                Ok(record) => self.ingest(record),
                Err(_) => self.unreadable_lines += 1,
            }
        }
    }

    fn ingest(&mut self, record: Record) {
        match record.kind.as_deref() {
            Some("ai-title") => {
                if let Some(title) = record.ai_title.filter(|t| !t.is_empty()) {
                    self.title = Some(title);
                }
            }
            Some("system") if record.subtype.as_deref() == Some("compact_boundary") => {
                self.compactions += 1;
                self.compacted = true;
            }
            Some("assistant") => self.ingest_assistant(record),
            _ => {}
        }
    }

    fn ingest_assistant(&mut self, record: Record) {
        let Some(message) = record.message else {
            return;
        };
        let Some(usage) = message.usage else {
            return;
        };
        if let Some(cwd) = record.cwd {
            self.cwd = Some(cwd);
        }
        // Claude Code writes one API call as several records, one per content
        // block, all sharing `message.id`. Count each call once.
        let Some(key) = message.id.or(record.request_id).or(record.uuid) else {
            return;
        };
        if !self.seen.insert(key) {
            return;
        }
        let usage = Usage {
            input: usage.input_tokens.unwrap_or(0),
            cache_write: usage.cache_creation_input_tokens.unwrap_or(0),
            cache_read: usage.cache_read_input_tokens.unwrap_or(0),
            output: usage.output_tokens.unwrap_or(0),
        };
        self.totals.add(&usage);
        if record.is_sidechain.unwrap_or(false) {
            return;
        }
        self.context = usage.context();
        self.peak_context = self.peak_context.max(self.context);
        self.last_turn = usage;
        self.compacted = false;
        if self.history.len() == HISTORY_LEN {
            self.history.remove(0);
        }
        self.history.push(self.context);
        if let Some(model) = message.model {
            self.model = Some(model);
        }
        if let Some(requested) = record.requested_model {
            self.requested_model = Some(requested);
        }
    }
}

// The serde structs below name only the fields cctop uses (ADR-0002). There
// is deliberately no `content` field anywhere: prompt text, replies and tool
// inputs are skipped by serde and never stored. Every field is optional
// because these formats are undocumented and change between releases.

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: Option<String>,
    subtype: Option<String>,
    #[serde(rename = "isSidechain")]
    is_sidechain: Option<bool>,
    cwd: Option<String>,
    #[serde(rename = "requestedModel")]
    requested_model: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    uuid: Option<String>,
    #[serde(rename = "aiTitle")]
    ai_title: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct RawUsage {
    input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(path: &std::path::Path, text: &str) {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }

    fn assistant(id: &str, sidechain: bool, usage: [u64; 4]) -> String {
        format!(
            r#"{{"type":"assistant","isSidechain":{sidechain},"message":{{"id":"{id}","model":"claude-opus-5-5","content":[{{"type":"text","text":"hi"}}],"usage":{{"input_tokens":{},"cache_creation_input_tokens":{},"cache_read_input_tokens":{},"output_tokens":{}}}}}}}"#,
            usage[0], usage[1], usage[2], usage[3]
        ) + "\n"
    }

    #[test]
    fn counts_each_api_call_once_and_takes_context_from_latest_main_chain_call() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        write(&path, &assistant("msg_1", false, [10, 1000, 20000, 100]));
        write(&path, &assistant("msg_1", false, [10, 1000, 20000, 100]));
        write(&path, &assistant("msg_2", true, [7, 0, 1000, 20]));
        let mut t = Transcript::new(path);
        t.update();
        assert_eq!(t.api_calls(), 2);
        assert_eq!(t.context, 21010);
        assert_eq!(
            t.totals,
            Usage {
                input: 17,
                cache_write: 1000,
                cache_read: 21000,
                output: 120
            }
        );
        assert_eq!(t.history, vec![21010]);
    }

    #[test]
    fn holds_a_half_written_line_until_its_newline_arrives() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let line = assistant("msg_1", false, [1, 2, 3, 4]);
        let (head, tail) = line.split_at(40);
        write(&path, head);
        let mut t = Transcript::new(path.clone());
        t.update();
        assert_eq!(t.api_calls(), 0);
        assert_eq!(t.unreadable_lines, 0);
        write(&path, tail);
        t.update();
        assert_eq!(t.api_calls(), 1);
        assert_eq!(t.context, 6);
    }

    #[test]
    fn compaction_marks_context_stale_until_the_next_main_chain_call() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        write(&path, &assistant("msg_1", false, [0, 0, 150_000, 1]));
        write(
            &path,
            "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n",
        );
        let mut t = Transcript::new(path.clone());
        t.update();
        assert!(t.compacted);
        assert_eq!(t.compactions, 1);
        write(&path, &assistant("msg_2", true, [0, 0, 5, 1]));
        t.update();
        assert!(t.compacted, "a subagent call does not refresh main context");
        write(&path, &assistant("msg_3", false, [0, 0, 20_000, 1]));
        t.update();
        assert!(!t.compacted);
        assert_eq!(t.context, 20_000);
        assert_eq!(t.peak_context, 150_000);
    }

    #[test]
    fn skips_unparseable_lines_and_unknown_record_types() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        write(&path, "not json\n");
        write(
            &path,
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"x\"}}\n",
        );
        write(&path, "{\"type\":\"ai-title\",\"aiTitle\":\"Fix login\"}\n");
        write(
            &path,
            "{\"type\":\"assistant\",\"requestId\":\"req_1\",\"message\":{\"usage\":{\"output_tokens\":5}}}\n",
        );
        write(
            &path,
            "{\"type\":\"assistant\",\"requestId\":\"req_1\",\"message\":{\"usage\":{\"output_tokens\":5}}}\n",
        );
        let mut t = Transcript::new(path);
        t.update();
        assert_eq!(t.unreadable_lines, 1);
        assert_eq!(t.title.as_deref(), Some("Fix login"));
        assert_eq!(
            t.api_calls(),
            1,
            "falls back to requestId when message.id is missing"
        );
        assert_eq!(t.totals.output, 5);
    }

    #[test]
    fn starts_over_when_the_file_shrinks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        write(&path, &assistant("msg_1", false, [1, 0, 0, 1]));
        write(&path, &assistant("msg_2", false, [2, 0, 0, 1]));
        let mut t = Transcript::new(path.clone());
        t.update();
        std::fs::write(&path, assistant("msg_9", false, [9, 0, 0, 1])).unwrap();
        t.update();
        assert_eq!(t.api_calls(), 1);
        assert_eq!(t.totals.input, 9);
    }
}
