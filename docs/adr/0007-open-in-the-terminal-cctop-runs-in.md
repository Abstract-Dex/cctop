# 7. `auto` opens sessions in the terminal cctop runs in

Status: accepted, 2026-12-11; changes the `auto` order in ADR-0006

## Context

ADR-0006's `auto` fell back to Terminal.app on macOS whenever cctop was not in
tmux or iTerm2. The owner runs cctop in other terminals (Ghostty, Rex), so a
fork opened in Terminal.app, an app they do not use. macOS has no "default
terminal" setting cctop could read. What it does have is
`__CFBundleIdentifier`: the bundle id of the app that started the shell,
inherited by every program in that terminal.

## Decision

`auto` opens a session in the terminal cctop is running in. The first rule
that applies wins:

1. `tmux`: if `$TMUX` is set.
2. On macOS, the terminal app, by `__CFBundleIdentifier`, else `TERM_PROGRAM`:
   - iTerm2 (`com.googlecode.iterm2`, `iTerm.app`) → `iterm`
   - Ghostty (`com.mitchellh.ghostty`, `ghostty`) → `ghostty`
   - Rex (`com.superlogical.rex`) → `rex`
   - Terminal.app (`com.apple.Terminal`, `Apple_Terminal`) → `terminal`

   The bundle id is checked first: Rex draws with Ghostty and may report
   `TERM_PROGRAM=ghostty`.
3. `here`: everywhere else, including editors' built-in terminals, SSH and
   Linux. cctop never opens a session in an app the user is not using.

Two launchers are added, each one function:

- `ghostty`: `open -na Ghostty.app --args --working-directory=<cwd> -e claude …`.
  Ghostty 1.2 has no AppleScript on macOS and `ghostty +new-window` is
  Linux-only, so `open -na` (a new Ghostty process) is the documented way.
  Arguments stay separate; no shell string. Checked on Ghostty 1.2.3: the
  command runs in the folder with the user's login PATH.
- `rex`: AppleScript `tell application "Rex" to run command <line> at <cwd>`,
  from Rex's scripting dictionary. The command line goes through
  `shell_quote`, then both strings through `applescript_string`, as for the
  other AppleScript launchers. Folders with line breaks are refused.

## Consequences

- Sessions open in the app the user is looking at, or in place.
- Inside an unknown terminal, Enter now takes over cctop's window until
  `claude` exits, instead of opening Terminal.app. `--open-in terminal`
  still forces Terminal.app.
- Supporting another terminal is still one function and one line in
  `host_terminal`.
- The first Rex launch asks for Automation permission, like Terminal and
  iTerm2. Ghostty via `open` does not.
