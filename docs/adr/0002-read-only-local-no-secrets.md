# 2. Read-only, local only, and never touch secrets or content

Status: accepted, 2026-12-11; amended by ADR-0006 the same day

## Context

cctop is public and runs on other people's machines, next to files that hold
OAuth tokens, emails, raw prompts and source code. Users must be able to trust
it at a glance, and the owner asked that it never show anything sensitive.

## Decision

1. cctop only reads, and only the allowlisted paths in `docs/data-sources.md`.
2. It makes no network connections of any kind.
3. Serde structs name only the fields cctop needs, so message content, tool
   inputs, email, name, organization and IDs are skipped during parsing and
   never held in memory as values.
4. It never opens credential stores: `.credentials.json`, `remote/`, `*.key`,
   the macOS Keychain. For `ANTHROPIC_API_KEY` it checks presence only.
5. Session names and folder paths are shown by default, as `htop` shows
   command lines, because they are the user's own and needed to tell sessions
   apart. Privacy mode (`p`, `--private`) hides them for screen sharing.
6. A privacy test with planted markers guards every output path.
7. Amendment (ADR-0006): cctop may start the user's own `claude` command, and
   `tmux` or `osascript` to host it, when the user explicitly opens a session.
   Points 1–4 still hold for cctop itself; what `claude` reads, writes and
   sends is Claude Code's own behavior, exactly as if the user had typed it.
8. The `/` filter matches session names and folders only, never conversation
   content.

## Consequences

- Features that need content (searching prompts, showing the last message) are
  out of scope.
- Adding a newly needed file means updating the allowlist doc and this ADR's
  reasoning, in the same change.
- Default visibility of names and paths (point 5) is the one choice the owner
  may revisit; flipping it is a one-line default change.
