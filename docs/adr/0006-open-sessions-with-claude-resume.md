# 6. Open sessions with `claude --resume`, through a small set of launchers

Status: accepted, 2026-12-11

## Context

The owner wants cctop to double as a session browser: pick a session and open
it in a new terminal window. Claude Code already has the commands for this:

- `claude --resume <session-id>` continues a session.
- `claude --resume <session-id> --fork-session` starts a new session from that
  session's history, leaving the original untouched.
- `claude --desktop --resume <session-id>` opens it in the Claude desktop app.

(Seen in `claude --help` on 2.1.345.) Resume looks up sessions by the folder it
is run in, so it must start in the session's working folder.

There is no portable way to open a new terminal window. It depends on the OS,
the terminal app, and whether a display exists at all (an SSH session on a
devbox has none).

## Decision

**What runs.** Always the `claude` binary from `PATH`, as an argument list:

| Session | Command | Working folder |
|---|---|---|
| Closed | `claude --resume <id>` | session's `cwd` |
| Running, after the user presses `f` | `claude --resume <id> --fork-session` | session's `cwd` |

A running session is never resumed directly: two processes writing one
transcript would corrupt it. cctop says which pid owns it and offers a fork.
It never kills or signals the running process.

**Where it runs.** `--open-in` picks the launcher; `auto` (default) picks the
first that applies:

1. `tmux`: if `$TMUX` is set. `tmux new-window -c <cwd> -n <name> -- claude …`.
   Arguments are passed separately, so no shell is involved.
2. `iterm`: on macOS if `$TERM_PROGRAM` is `iTerm.app`. AppleScript via
   `osascript`, creating a window that runs `cd <cwd> && claude …`.
3. `terminal`: on macOS otherwise. AppleScript `tell application "Terminal" to
   do script "cd <cwd> && claude …"`.
4. `here`: everywhere else (Linux without tmux, SSH). cctop leaves the alternate
   screen, runs `claude` in the foreground, and comes back when it exits.

`desktop` (`claude --desktop --resume <id>`, started detached) is only used
when asked for with `--open-in desktop`.

**Safety.**

- Launch only on an explicit action: Enter, double-click, `f` in the fork
  prompt, or `cctop open <id>`.
- The session id must match the UUID pattern before it goes into any command.
- Check the folder exists before launching; show an error if not.
- Where a shell string is unavoidable (the two AppleScript launchers), build it
  with one quoting function: wrap each argument in single quotes, turning `'`
  into `'\''`. Then escape `\` and `"` for the AppleScript string literal. Both
  functions are unit-tested with hostile folder names.
- cctop does not pass any other flags or environment to `claude`; the user's
  own Claude Code settings apply.

## Consequences

- Works everywhere: at worst it opens in place, which is what an SSH user wants
  anyway.
- Linux desktop terminals and other macOS terminals are left for later; adding
  one is one function and one `auto` rule.
- The first AppleScript launch makes macOS ask the user to allow their terminal
  to control Terminal or iTerm2 (Automation permission). The README must say so.
- cctop now starts processes. ADR-0002 is amended accordingly: cctop itself
  still writes nothing and makes no network calls; the `claude` it starts does
  both, as it always does.
- Mouse capture (for click and double-click) stops normal text selection while
  cctop runs, as in htop. Holding Option (macOS) or Shift (most Linux
  terminals) selects text anyway; the help overlay says so.
