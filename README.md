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

Licensed under either of MIT or Apache-2.0, at your option.
