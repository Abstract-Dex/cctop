# 1. Rust, with ratatui and a small set of crates

Status: accepted, 2026-12-11

## Context

cctop should be one fast binary anyone can download and run, like `htop`, with
no runtime to install. A Python prototype (`reference/dashboard.py`) proved the
data logic but needs Python and `rich` on the user's machine.

## Decision

Write it in Rust, stable toolchain, edition 2021 or later. Dependencies:

| Crate | Why |
|---|---|
| `ratatui` + `crossterm` | The terminal UI; the standard pairing |
| `serde` + `serde_json` | Parsing registry, transcript and account files |
| `clap` (derive) | Command line |
| `libc` | `kill(pid, 0)` to check a pid is alive |
| `anyhow` | Error context in `main` and commands |

Dev-only: `insta` for UI snapshot tests, `tempfile` for fixtures.

No async runtime, no HTTP client, no file-watching crate (see ADR-0003). Ask
the owner before adding anything else.

## Consequences

- One static binary per platform, fast start, low memory.
- The owner wants simple, well-commented code; plain structs and functions, no
  framework layers.
- `libc` ties the pid check to Unix. Windows support later means swapping one
  function.
