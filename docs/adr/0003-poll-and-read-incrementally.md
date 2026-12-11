# 3. Poll on a timer and read transcripts incrementally

Status: accepted, 2026-12-11

## Context

Transcripts are append-only and can reach tens of megabytes. cctop must update
within about a second and stay near 0% CPU when idle. File-watching crates
(`notify`) give instant events but add platform quirks, threads and code paths
that are harder to follow.

## Decision

- Every `--interval` (default 1 s), list registry entries and recently
  modified transcripts.
- Keep a `Transcript` per file with its byte offset. On each poll, `stat` the
  file; if it grew, read only the new bytes and parse complete lines. Keep a
  trailing partial line in a buffer. If it shrank, start over.
- Parse each transcript in full the first time it is seen.

## Consequences

- Simple: one loop, no threads, no event plumbing.
- Up to one interval of delay, which is fine for this tool.
- Idle cost is a few `stat` calls per second.
- If first start is slow with very large histories, the planned fix is to read
  the tail of each file first for the current context and fill in totals
  afterwards. Do this only if measuring shows the need.
