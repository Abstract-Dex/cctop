# Data sources

Everything cctop shows comes from files Claude Code already writes on the local
machine. These formats are internal to Claude Code and undocumented. They were
observed on Claude Code 2.1.337–2.1.345 (December 2026) and can change in any
release. Parse leniently: ignore unknown fields and record types, skip lines
that do not parse, and never crash on a missing field.

All examples below are synthetic.

## The allowlist

cctop opens these paths and nothing else (ADR-0002):

| Path (under the config folder unless noted) | Used for |
|---|---|
| `sessions/*.json` | Running sessions |
| `projects/*/*.jsonl` | Transcripts |
| `projects/*/<sessionId>/subagents/**/*.jsonl` | Subagent transcripts |
| `~/.claude.json` (see below) | Signed-in check only |
| env `CLAUDE_CONFIG_DIR` | Locating the config folder |
| env `ANTHROPIC_API_KEY` | Whether it is set, never its value |
| env `TMUX`, `TERM_PROGRAM`, `__CFBundleIdentifier` | Which terminal cctop runs in, for `--open-in auto` (ADR-0007) |
| `claude --version` on `PATH` | Claude Code version, for `doctor` |

Never open: `.credentials.json`, `remote/` (the desktop app keeps an access
token there), `history.jsonl` (raw prompts), `paste-cache/`, `file-history/`,
`shell-snapshots/`, `session-env/`, or the macOS Keychain.

## Config folder

`$CLAUDE_CONFIG_DIR` if set and non-empty, otherwise `~/.claude`. `--config-dir`
overrides both. If the folder does not exist, Claude Code is not set up for this
user: show the empty state, do not error.

## Registry entries: `sessions/<pid>.json`

One file per running Claude Code process. Claude Code may leave files behind
after a crash, so a file only counts when its pid is alive.

```json
{
  "pid": 41234,
  "sessionId": "0b6f1e2a-1111-4c3d-9e8f-aaaaaaaaaaaa",
  "cwd": "/Users/example/code/my-app",
  "startedAt": 1796889604188,
  "version": "2.1.345",
  "kind": "interactive",
  "entrypoint": "cli",
  "name": "my-app-3f",
  "nameSource": "derived",
  "status": "busy",
  "updatedAt": 1796889604262
}
```

Fields cctop uses: `pid`, `sessionId`, `cwd`, `name`, `status`, `version`,
`entrypoint`, `startedAt` (milliseconds since the epoch).

- `status` was seen as `busy` or `idle`. Show any other value as-is.
- `entrypoint` was seen as `cli` and `sdk-ts`.
- `name` is either derived from the folder or an AI-written title
  (`nameSource: "auto"`). Hidden in privacy mode.
- The same folder also holds `<pid>.<hash>.key` files. Never open them.

**Is the pid alive?** On Unix, `kill(pid, 0)` returning success or `EPERM`
means alive; `ESRCH` means gone. A reused pid can make a dead session look
alive; this is rare and accepted.

## Transcripts: `projects/<folder-slug>/<sessionId>.jsonl`

`<folder-slug>` is the session's working folder with separators replaced by
`-`. Do not try to rebuild it; find a transcript by globbing
`projects/*/<sessionId>.jsonl` and taking the newest if there are several.

The file is JSON Lines, append-only while the session runs. The last line may
be half-written: keep it in a buffer until its newline arrives.

Every line has a `type`. cctop uses three; skip all others (there are many:
`user`, `attachment`, `api-request`, `mode`, `last-prompt`, …).

### `assistant`: one per content block of an API call

```json
{
  "type": "assistant",
  "isSidechain": false,
  "sessionId": "0b6f1e2a-1111-4c3d-9e8f-aaaaaaaaaaaa",
  "timestamp": "2026-12-11T08:39:14.214Z",
  "cwd": "/Users/example/code/my-app",
  "gitBranch": "main",
  "requestedModel": "claude-opus-5-5",
  "message": {
    "id": "msg_01ABC",
    "model": "claude-opus-5-5",
    "content": ["… never deserialize this …"],
    "usage": {
      "input_tokens": 2,
      "cache_creation_input_tokens": 1149,
      "cache_read_input_tokens": 56605,
      "output_tokens": 210
    }
  }
}
```

Rules:

1. **Count each API call once.** Several records share one `message.id`. Keep a
   set of seen ids; fall back to `requestId`, then `uuid`, if `id` is missing.
2. **Token totals** add the four `usage` fields from every first-seen record,
   main chain and sidechain alike.
3. **Context in use** is `input_tokens + cache_creation_input_tokens +
   cache_read_input_tokens` of the latest first-seen record with
   `isSidechain` false. Also record it in the trend history.
4. **Model** comes from `message.model`; `requestedModel` may carry a `[1m]`
   suffix that matters for the context window (ADR-0004).
5. Missing usage fields count as 0.

The serde struct for this record must not have a `content` field.

### `ai-title`: the session's AI-written title

```json
{ "type": "ai-title", "aiTitle": "Fix login redirect", "sessionId": "…" }
```

Use the latest one as the session name when there is no registry entry. Hidden
in privacy mode.

### `system` with `subtype: "compact_boundary"`

Marks a compaction. Until the next main-chain `assistant` record, show
"compacted, waiting for next turn" instead of a stale context figure, and count
compactions for the detail pane.

## Subagent transcripts

Found under `projects/<folder-slug>/<sessionId>/subagents/`, recursively, as
`*.jsonl`. Same record format. cctop adds their token totals to the parent
session's subagent figures and counts the files. Files with other extensions in
that folder (one was seen named `calls.jsonl.record`) are ignored.

## Signed-in check: `~/.claude.json`

This file holds the user's email, name, organization and IDs. cctop reads it
with a serde struct that names only these fields, so nothing else is kept:

```rust
struct ClaudeJson { #[serde(rename = "oauthAccount")] oauth_account: Option<OauthAccount> }
struct OauthAccount { #[serde(rename = "billingType")] billing_type: Option<String> }
```

- `oauthAccount` present → "signed in with a Claude account".
- `ANTHROPIC_API_KEY` set → "API key in environment".
- Neither → "not signed in" (sessions can still be listed).

Show `billingType` only in `doctor`, and only if it is a short lowercase
identifier; otherwise omit it.

Location: `~/.claude.json`. When `CLAUDE_CONFIG_DIR` is set, Claude Code is
believed to keep it at `$CLAUDE_CONFIG_DIR/.claude.json` instead; check both,
and verify this on first build.

## Commands cctop runs

Only when the user opens a session (ADR-0006, ADR-0007), and only these:

| Command | When |
|---|---|
| `claude --resume <id>` | Opening a closed session |
| `claude --resume <id> --fork-session` | Forking a running session |
| `claude --desktop --resume <id>` | `--open-in desktop` |
| `tmux new-window -c <cwd> -n <name> -- claude …` | Inside tmux |
| `osascript -e …` | macOS, to open a Terminal or iTerm2 window, or a Rex tab |
| `open -na Ghostty.app --args --working-directory=<cwd> -e claude …` | macOS, to open a Ghostty window (ADR-0007) |
| `claude --version` | `doctor` only |

`claude --resume` finds sessions by the folder it runs in, so it is always
started in the session's `cwd` (from the registry entry, else the latest
transcript record).

## Not available locally

Cloud sessions (claude.ai/code, scheduled cloud tasks) run on Anthropic's
machines. Their transcripts never reach the local disk, so cctop cannot show
them. Say so in the README and in `doctor`.
