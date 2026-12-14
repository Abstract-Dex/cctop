# cctop

**`htop` for Claude Code.** See every Claude Code session on your machine: which
are running, which are busy, how full each context window is, and how many
tokens each has used. Press Enter on any session to open it again.

[![CI](https://github.com/Abstract-Dex/cctop/actions/workflows/ci.yml/badge.svg)](https://github.com/Abstract-Dex/cctop/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

![cctop showing six Claude Code sessions with context bars, trends and a detail pane](docs/images/cctop.png)

<sub>Screenshot made from sample data, not real sessions.</sub>

- **Live.** Updates every second. A spinner marks the sessions that are working.
- **Context at a glance.** Each session gets a bar that turns yellow above 60%
  and red above 85%, so you can see which session needs a `/compact`.
- **A session browser.** Pick any session, running or past, and press Enter to
  open it with `claude --resume` in a new terminal window.
- **Private and offline.** Read-only, no network, and it never reads your
  prompts, replies or credentials ([details](#privacy)).

Not affiliated with or endorsed by Anthropic.

> **Status:** in development, before v0.1.0. It works on macOS and Linux.
> Prebuilt binaries are not out yet, so install from source for now.

## Install

You need [Rust](https://rustup.rs) 1.85 or newer.

```sh
cargo install --git https://github.com/Abstract-Dex/cctop
```

Or build from a clone:

```sh
git clone https://github.com/Abstract-Dex/cctop
cd cctop
cargo install --path .
```

Then run `cctop` in any terminal.

## Quick start

| You want to… | Run |
|---|---|
| Watch all sessions live | `cctop` |
| Print the table once (for scripts or a quick look) | `cctop list` |
| Get the data as JSON | `cctop --json` |
| Check what cctop found on your machine | `cctop doctor` |
| Open one session without the live screen | `cctop open <session-id>` |

`cctop list` prints a plain table, with no colour when piped:

```
SESSION                   STATUS             CONTEXT     %  OUTPUT  LAST  FOLDER
Fix login redirect        closed            23k/200k   12%     400    3d  /tmp/work/fix-login
Refactor parser           closed            10k/200k    5%     170    3d  /tmp/work/parser
Tune infra                closed           compacted     —      10    3d  /tmp/work/infra
ffffffff                  closed             300k/1M   30%    1.0k    3d  /tmp/work/big
```

## Reading the screen

The screen has three parts: a summary at the top, the session table, and a
detail pane for the selected session.

**Summary.** How many sessions are running and busy, the context they hold
together, total output tokens, and the fullest session.

**Session table.** One row per session:

| Column | Meaning |
|---|---|
| Session | The session's name. Closed sessions are dimmed. |
| Status | `⠋ busy`: the model is working. `● idle`: waiting for you. `○ closed`: no process running. |
| Context | How much of the context window the last API call used, as a bar, tokens and a percentage. |
| Trend | How context grew over the session's recent API calls. |
| Out | Output tokens the session has produced. |
| Agents | Subagents the session started. |
| Last | Time since the session was last active. |

Columns drop off as the terminal gets narrower. It stays usable at 80×24.

**Detail pane.** Everything about the selected session: its id, folder, model,
process, how much of the last turn came from cache, and token totals for the
whole session and its subagents.

After a `/compact`, the context column says "compacted, waiting for next…"
until the session makes its next API call. Until then, cctop has no new number
to show.

## Keys

| Key | Action |
|---|---|
| `↑` `↓` or `j` `k` | Select a session |
| `Enter` or double-click | Open the selected session |
| `/` | Filter by name or folder (`Esc` clears) |
| `s` | Sort by: recent, context %, output, folder |
| `c` | Show or hide closed sessions |
| `a` | Switch between the last 24h and all history |
| `p` | Privacy mode |
| `?` | Help |
| `q` or `Ctrl-C` | Quit |

The mouse works too: click selects, double-click opens, scroll moves the
selection. As in `htop`, this stops normal text selection. Hold Option (macOS)
or Shift (most Linux terminals) to select text anyway.

## Opening sessions

Press Enter on a session, or run `cctop open <id>`, and cctop runs
`claude --resume <id>` in that session's folder. It opens it in the terminal
you are already using:

```mermaid
flowchart TD
    A[Enter on a session] --> B{Is the session running?}
    B -- yes --> F["Ask first: press f to open a fork<br/>(claude --resume --fork-session)"]
    B -- no --> C{Where is cctop running?}
    F --> C
    C -- inside tmux --> T[New tmux window]
    C -- "iTerm2, Ghostty, Rex<br/>or Terminal (macOS)" --> M[New window or tab in that app]
    C -- anywhere else --> H["In place of cctop,<br/>back to cctop when claude exits"]
```

- **A running session is never resumed twice.** Two processes writing one
  transcript would corrupt it, so cctop offers a fork instead: a new session
  that starts from the same history. The original is left alone.
- **Choose a different place** with `--open-in`: `here`, `tmux`, `terminal`,
  `iterm`, `ghostty`, `rex`, or `desktop` (the Claude desktop app).
- **macOS asks for permission** the first time cctop opens a window in
  Terminal, iTerm2 or Rex (Automation permission). Allow it, or use
  `--open-in here` or `--open-in tmux`.

## Privacy

cctop reads files that Claude Code already keeps on your machine. It is built
so that it cannot leak them.

```mermaid
flowchart LR
    subgraph local["~/.claude (read-only)"]
        R["sessions/*.json<br/>which sessions are running"]
        T["projects/**/*.jsonl<br/>transcripts: token counts only"]
    end
    R --> S[cctop]
    T --> S
    S --> UI[Live screen]
    S --> L[list / --json]
    S --> D[doctor]
    X["Credentials, Keychain,<br/>prompt history, network"] -. never read .-> S
    classDef never fill:#3a1d1d,stroke:#c94f4f,color:#f2c4c4
    class X never
```

- **Read-only.** It never writes, locks, renames or deletes anything in the
  Claude config folder.
- **No network.** No HTTP library, no telemetry, no update checks.
- **Never keeps content.** When cctop reads a transcript, it keeps only token
  counts and metadata. Prompt text, replies and tool inputs are skipped as the
  file is parsed and never stored.
- **Never opens secrets.** Not `.credentials.json`, not the macOS Keychain, not
  `history.jsonl`. It checks whether `ANTHROPIC_API_KEY` is set but never reads
  its value.
- **Tested.** [`tests/privacy.rs`](tests/privacy.rs) plants fake secrets in the
  sample files and checks that none of them shows up in any output.

The full list of files cctop opens is in
[`docs/data-sources.md`](docs/data-sources.md).

### Privacy mode

Sharing your screen? Press `p`, or start with `cctop --private`. Session names
and folder paths are replaced with short ids:

![cctop in privacy mode: session names replaced by short ids, folder hidden](docs/images/privacy-mode.png)

## Options

All flags except `--interval` also work with `list`, `--json`, `doctor` and `open`.

| Flag | Default | Meaning |
|---|---|---|
| `--config-dir <path>` | `$CLAUDE_CONFIG_DIR`, else `~/.claude` | Where Claude Code keeps its files |
| `--since <duration>` | `24h` | Show closed sessions active within this long, such as `30m`, `7d` or `all` |
| `--window <tokens>` | detected | Context window size to use for every session |
| `--private` | off | Start in privacy mode |
| `--open-in <where>` | `auto` | Where opened sessions run (see [Opening sessions](#opening-sessions)) |
| `--interval <seconds>` | `1` | How often the live screen refreshes |

## About the numbers

- **Token counts are not billing figures.** They come from Claude Code's local
  transcripts and can differ from what you are billed.
- **The context window is guessed.** cctop assumes 200k unless the model asks
  for 1M or a session goes past 200k. A session on a 1M window may show a high
  percentage until then. Pass `--window 1000000` to set it.
- **Only local sessions.** Sessions on claude.ai/code run on Anthropic's
  machines and are not stored on yours, so cctop cannot see them.
- **Claude Code's files can change.** Their format is undocumented. cctop skips
  lines it cannot read and `cctop doctor` reports how many it skipped.

## Troubleshooting

Run `cctop doctor` first. It shows the config folder cctop found, your Claude
Code version, whether you are signed in, how many sessions it sees, and how
many transcript lines it could not read.

| Problem | Fix |
|---|---|
| "Claude Code not found" | cctop found no config folder. Pass `--config-dir` if yours is not `~/.claude`. |
| "No sessions in the last 24h" | Press `a`, or start with `--since all`. |
| A session won't open in a new window on macOS | Allow Automation permission for your terminal in System Settings → Privacy & Security → Automation, or use `--open-in here`. |
| Can't select text with the mouse | Hold Option (macOS) or Shift (Linux) while selecting. |

## Contributing

```sh
cargo run                      # the live screen
cargo test                     # includes the privacy test
cargo clippy -- -D warnings
cargo fmt --check
```

CI runs the last three on macOS and Linux for every push. Before you change
anything, read:

- [`docs/adr/0002-read-only-local-no-secrets.md`](docs/adr/0002-read-only-local-no-secrets.md):
  the privacy rules every change must follow.
- [`docs/PLAN.md`](docs/PLAN.md): scope and phases.
- [`docs/data-sources.md`](docs/data-sources.md): every file cctop reads.
- [`GLOSSARY.md`](GLOSSARY.md): the terms used in code and docs.
- [`docs/adr/`](docs/adr): decisions already made, and why.

Test fixtures are synthetic. Never add a real transcript to the repo, even a
trimmed one.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at
your option.
