# cctop

An htop-style terminal monitor for Claude Code sessions on your machine. See at
a glance which sessions are running or busy, how full each one's context window
is, and how many tokens each has used. Press Enter on any session, running or
past, to open it with `claude --resume` in a new terminal window.

**Status: in development.** See `docs/PLAN.md` for the plan and phases.

- Read-only and offline: no network calls, no telemetry.
- Never reads credentials, prompts or replies. See `docs/data-sources.md` for
  exactly what it reads.
- Shows local sessions only; cloud sessions are not stored on your machine.

Not affiliated with or endorsed by Anthropic.

## Usage

```
cctop                 # the live screen
cctop list            # print the session table once
cctop --json          # print one snapshot as JSON
cctop doctor          # what cctop detected
cctop open <id>       # open one session, as Enter does
```

Flags: `--config-dir <path>`, `--window <tokens>`, `--since <duration>`
(default `24h`, or `all`), `--private`, `--interval <seconds>`,
`--open-in <auto|here|tmux|terminal|iterm|ghostty|rex|desktop>`.

Keys: `↑↓`/`jk` select · `Enter` open · `/` filter · `s` sort · `c` closed ·
`a` all history · `p` privacy mode · `?` help · `q` quit. Click selects a row,
double-click opens it. Mouse capture stops normal text selection, as in htop:
hold Option (macOS) or Shift (most Linux terminals) to select text anyway.

## Opening sessions

Enter runs `claude --resume <id>` in the session's folder, in the terminal you
run cctop in: a new tmux window if you are inside tmux, else a new window or
tab of your terminal app on macOS (iTerm2, Ghostty, Rex or Terminal), else in
place of cctop until `claude` exits. A running session is never resumed twice;
cctop offers to open a fork (`--fork-session`) instead.

On macOS, the first time cctop opens a Terminal, iTerm2 or Rex window, macOS
asks whether your terminal may control that app (Automation permission). Allow it,
or use `--open-in here` or `--open-in tmux`.

## Numbers

Token counts come from Claude Code's local transcripts. They are not billing
figures. The context window is 200k unless the model asks for 1M or a session
passes 200k; a session on a 1M window may show a high percentage until then.
Pass `--window` to set it.

## License

Licensed under either of MIT or Apache-2.0, at your option.
