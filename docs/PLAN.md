# Plan

## Goal

Anyone with Claude Code can install `cctop`, run it, and in under a second see
every Claude Code session on their machine: which are running, which are busy,
how full each context window is, and how many tokens each has used. It works
like `htop`: full screen, live, keyboard driven. It shows nothing sensitive and
never touches the network.

It is also a session browser: pick any session, running or past, and press
Enter (or double-click) to open it with `claude --resume` in a new terminal
window, a new tmux window, or right there in place of cctop.

## Non-goals (v1)

- Cloud sessions. Their data is not on the machine.
- Billing or cost in dollars. Token counts from files are not billing figures.
- Controlling sessions (killing, messaging, sending prompts). cctop watches and
  opens sessions through the `claude` command; it never acts inside one.
- Searching conversation content. Filtering matches names and folders only
  (ADR-0002).
- Windows. Design so it can come later (keep the pid check in one function),
  but do not build or test it in v1.
- A config file, themes. Add them only if users ask.
- Opening sessions in Linux desktop terminals (GNOME Terminal, Konsole, …).
  On Linux, v1 uses tmux or opens in place (ADR-0006).

## What the user sees

```
╭─ ◆ cctop ─────────────────────────────────────────────────────────────────────╮
│ 4 running   2 busy   342k context held   225k output   88% fullest: my-api    │
╰───────────────────────────────────────────────────────── ~/.claude · 08:43:46 ─╯
╭─ 6 sessions · sorted by recent ───────────────────────────────────────────────╮
│   Session              Status    Context                    Trend     Out  Last│
│ ▌ fix-login            ⠸ busy    ━━━━━━━━━━  90k/200k  45%  ▂▂▃▃▃▄   28k    0s│
│   my-api               ⠸ busy    ━━━━━━━━━━ 176k/200k  88%  ▅▆▆▇▇▇   35k    2m│
│   infra                ● idle    ━━━━━━━━━━  76k/200k  38%  ▂▂▂▃▃▃   15k    1d│
│   old-refactor         ○ closed  ━━━━━━━━━━ 125k/200k  62%  ▅▅▅▅▅▅   32k    2d│
╰───────────────────────────────────────────────────────────────────────────────╯
╭─ ▌ fix-login ─────────────────────────────────────────────────────────────────╮
│ context    90k  ━━━━━━━━━━━━━━━━━━━━ 45.0% of 200k                            │
│   cached   87k  read from cache last turn                                     │
│   new     2.9k  added last turn                                               │
│ session    28k  output · 70k input · 1.23M cache read · 18 API calls          │
│ subagents    —                                                                │
╰───────────────────────────────────────────────────────────────────────────────╯
 ↑↓ select  ⏎ open  / filter  s sort  c closed  a all  p private  ? help  q quit
```

- Bars and percentages: green below 60%, yellow to 85%, red above.
- Busy sessions show a spinner; idle a green dot; closed a grey circle and dim text.
- Columns drop as the terminal narrows; it must be usable at 80×24.
- `reference/dashboard.py` renders very close to this and is a good guide.
- Opening a running session shows a one-line prompt in the footer instead of
  launching (ADR-0006):

```
 my-api is running (pid 41234). f open a fork · esc cancel
```

## Commands

| Command | Does |
|---|---|
| `cctop` | Live screen |
| `cctop list` | Prints the session table once and exits (pipe-friendly, no colour when not a TTY) |
| `cctop --json` | Prints one snapshot as JSON |
| `cctop doctor` | Prints what was detected: config folder, Claude Code version, signed in or not, running and closed session counts, unreadable transcript lines, and the cloud-sessions note |

| `cctop open <session-id>` | Opens one session the same way Enter does, then exits |

Flags: `--config-dir <path>`, `--window <tokens>`, `--since <duration>`
(default `24h`, or `all`), `--private`, `--interval <seconds>` (default `1`),
`--open-in <auto|here|tmux|terminal|iterm|desktop>` (default `auto`, ADR-0006).

Keys: `↑↓`/`jk` select · `Enter` open · `/` filter by name or folder (`Esc`
clears) · `s` cycle sort (recent, context %, output, folder) · `c` show or hide
closed · `a` toggle last `--since` ↔ all history · `p` privacy mode · `?` help
overlay · `q`/`Ctrl-C` quit.

Mouse: click selects a row, double-click opens it, scroll moves the selection.

## Phases

Each phase ends with `cargo test`, `cargo clippy -- -D warnings` and
`cargo fmt --check` clean, and a commit.

### 1. Scaffold and data core

- `cargo new cctop`, add `LICENSE-MIT` and `LICENSE-APACHE` (official texts),
  `README.md`, CI workflow (fmt, clippy, test on ubuntu-latest and macos-latest).
- `config_dir.rs`, `registry.rs`, `transcript.rs`, `window.rs`, `snapshot.rs`,
  following `docs/data-sources.md`.
- Fixtures in `tests/fixtures/`: a synthetic config folder with a running
  session (use the test process's own pid so it reads as alive), a closed one,
  one with a subagent, one with a compaction, one with duplicate `message.id`
  records, one with a half-written last line, and one 1M-context session.
- `tests/privacy.rs`: fixtures planted with marker strings (`SECRET-PROMPT`,
  `SECRET-EMAIL@example.com`, `sk-ant-SECRET`) in message content, tool inputs,
  `~/.claude.json` and `.credentials.json`. Assert no marker appears in
  `--json`, `list`, `doctor`, or a rendered UI frame, in normal or privacy mode.

Done when `cargo run -- --json` against fixtures prints correct numbers and the
privacy test passes.

### 2. Live screen

- `ui/` with ratatui + crossterm: header, session table, detail pane, footer.
- Main loop: every `--interval`, refresh the snapshot (incremental reads, ADR-0003);
  redraw on each tick and on each key; animate the spinner.
- Selection stays on the same session id across re-sorts and refreshes.
- Restore the terminal on quit, on panic (set a panic hook), and on Ctrl-C.
- Snapshot-test frames with ratatui's `TestBackend` at 120×30 and 80×24.

Done when it matches the mock above on the owner's Mac with real sessions.

### 3. Polish and remaining commands

- `list`, `doctor`, `--private`, `p`, `?` help overlay, sort cycling, closed toggle.
- Empty states: no config folder ("Claude Code not found"), no sessions
  ("No sessions in the last 24h"), not signed in (a hint, not an error).
- Check speed: with 50 transcripts totalling 500 MB, first frame under 1 s
  and idle CPU under 1%. If the first frame is slow, the fix is in ADR-0003.

### 4. Open sessions (the browser)

Follow ADR-0006.

- `launch.rs`: builds the `claude` argument list, picks a launcher, starts it.
  One small function per launcher: `here`, `tmux`, `terminal`, `iterm`,
  `desktop`.
- `Enter`, double-click and `cctop open <id>`. For a running session, show the
  fork prompt in the footer instead of launching.
- After launching, show a short status line ("Opened my-api in a new Terminal
  window") or the error ("Folder no longer exists: …", "`claude` not found on
  PATH").
- `here`: restore the terminal, run `claude` as a child in the session's folder
  with inherited stdin/stdout/stderr, wait for it, then redraw cctop.
- Mouse capture (crossterm), `/` filter, `a` all-history toggle, folder sort.
- Tests: argument lists for every launcher; shell and AppleScript quoting with
  folders containing spaces, `'`, `"`, `\`, `$(…)`, backticks and newlines;
  rejection of a session id that is not a UUID. Launchers are tested by the
  command they *would* run; no test starts a terminal.
- Check by hand on the Mac (Terminal.app, iTerm2, tmux, `desktop`) and over
  SSH on the devbox (`here`, tmux).
- Speed check from phase 3 again with `--since all`.

### 5. Release

- `cargo-dist` (ADR-0005): GitHub Releases for macOS (arm64, x86_64) and Linux
  (x86_64, arm64, musl), plus the shell installer.
- README: what it is, a screenshot, install, usage, privacy statement (what is
  read, what is never read), the cloud-sessions limit, "not affiliated with
  Anthropic".
- Tag `v0.1.0`.
- Install on the work devbox with the installer (Linux x86_64, no Rust
  needed there).

### Later (not v1)

crates.io, Homebrew tap, Windows, Linux desktop terminals and other macOS
terminals (Ghostty, WezTerm, kitty) for `--open-in`, a subagent tree view.
