# 5. Distribute with cargo-dist through GitHub Releases

Status: accepted, 2026-12-11

## Context

The repo is public on the owner's personal GitHub. Users should install with
one command and no Rust toolchain. The owner develops on a Mac; a Linux devbox
also needs the tool.

## Decision

- `cargo-dist` generates the release workflow. On a `v*` tag it builds and
  uploads binaries for `aarch64-apple-darwin`, `x86_64-apple-darwin`,
  `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`, plus a
  `curl … | sh` installer.
- License: MIT OR Apache-2.0.
- crates.io and a Homebrew tap come after v0.1.0.

## Consequences

- Linux builds are static (musl), so they run on any distribution, including
  the devbox, without Rust installed.
- Unsigned macOS binaries downloaded by a browser hit Gatekeeper; the shell
  installer avoids that. Notarization is out of scope for v1.
