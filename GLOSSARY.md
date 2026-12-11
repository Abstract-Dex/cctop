# Glossary

Use these terms exactly, in code identifiers, UI text and docs.

**Config folder**
The folder Claude Code keeps its local state in: `$CLAUDE_CONFIG_DIR` if set,
otherwise `~/.claude`. cctop reads from it and never writes to it.

**Session**
One Claude Code conversation, identified by a UUID (`sessionId`). It has one
transcript and may have a registry entry.

**Registry entry**
The file `sessions/<pid>.json` Claude Code writes while a session's process is
running. It gives the pid, session id, working folder, a display name and a
status.

**Running session**
A session with a registry entry whose pid is alive. Its status is `busy` (the
model is working) or `idle` (waiting for the user).

**Closed session**
A session with a transcript but no running process. cctop lists closed sessions
active within `--since` (default 24h).

**Transcript**
The append-only JSON Lines file `projects/<folder-slug>/<sessionId>.jsonl`
holding a session's history. cctop reads only token and metadata fields.

**API call**
One request to the model. Claude Code may write one API call as several
`assistant` records, one per content block, all with the same `message.id`.
Count each `message.id` once.

**Main chain**
The records of the session itself, as opposed to subagent records
(`isSidechain: true`). Context in use comes from the main chain only.

**Context in use**
The tokens the model read on the session's latest main-chain API call:
`input_tokens + cache_creation_input_tokens + cache_read_input_tokens`.
This is the number the context bar shows.

**Context window**
The most tokens the model accepts in one call, such as 200k or 1M. See ADR-0004
for how cctop decides it.

**Context %**
Context in use divided by context window.

**Token totals**
Sums over every API call in a transcript: input, cache write, cache read and
output. These are counts from local files, not billing figures.

**Subagent**
A helper agent a session starts. Its records live in separate transcripts under
`projects/<folder-slug>/<sessionId>/subagents/`.

**Compaction**
Claude Code summarizing a session to free context. It writes a `system` record
with `subtype: "compact_boundary"`. Context in use is stale until the next API
call after it.

**Open**
Starting `claude --resume` for a session so the user can continue it. What
Enter, double-click and `cctop open` do (ADR-0006).

**Fork**
Opening a running session as a new session that starts from its history
(`--fork-session`). The original session and its process are left alone.

**Launcher**
Where an opened session runs: `here` (in place of cctop), `tmux`, `terminal`
(macOS Terminal.app), `iterm`, `ghostty`, `rex`, or `desktop` (the Claude
desktop app). `auto` picks the terminal cctop runs in (ADR-0007).

**Privacy mode**
A display mode (`p` key, `--private`) that hides session names and folder
paths, for screen sharing.
