# 4. How the context window is decided

Status: accepted, 2026-12-11

## Context

Context % needs each model's context window. Transcripts record the model name
but not the window size, and the same model can run with a 200k or 1M window.
No local file was found that states it.

## Decision

In order, the first rule that applies wins:

1. `--window <tokens>` if given.
2. `[1m]` anywhere in `requestedModel` or `message.model` → 1,000,000.
3. Context in use has ever exceeded 200,000 → 1,000,000.
4. Otherwise 200,000.

Keep this in `window.rs` as one small function with a comment per rule.

## Consequences

- A session on a 1M window shows an inflated percentage until it passes 200k
  or the user passes `--window`. `doctor` and the README say so.
- If Claude Code starts writing the window size locally, use it as rule 2 and
  record that in `docs/data-sources.md`.
