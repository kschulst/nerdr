# nerdr-core

Runs terminals for coding agents and keeps them alive while no client is
connected. Draws nothing. Clients (the nerdr TUI, later a GPUI app) connect over
a Unix socket with JSON-RPC 2.0. `docs/design.md` is the agreed design: read it
before changing behavior, and update it when a decision changes.

## Rules

- English everywhere under `core/`: names, comments, docs, CLI output, errors.
  The rest of the repo is Norwegian.
- Comments explain why, not what. New code starts with no comments.
- Nothing under `core/` depends on the nerdr crates. `nerdr-core-protocol` depends only on `serde`
  and `serde_json`, so clients build without Zig.
- All crates `publish = false`. No crates.io.
- The crates here share a version of their own. `scripts/release.sh` raises it only
  when `core/` changed, and clients compare it with the running core's.
- Few dependencies. Plain threads, no async runtime.
- The API only grows: add fields and methods, never change or remove them.
  Regenerate the schema when the types change:
  `NERDR_CORE_UPDATE_SCHEMA=1 cargo test -p nerdr-core-protocol`.
- Deciding code stays separate from IO, so it tests without processes.
- Aim for source files under ~32 KB; split along a real seam when one grows past it.
  Generated files (`bindings.rs`, `schema/openrpc.json`) are exempt.

## Before commit

```
cargo fmt --check -p nerdr-core -p nerdr-core-protocol -p ghostty-sys
cargo test && cargo clippy --all-targets -- -D warnings && cargo build
```

## Traps

- Tests run in their own session (`NERDR_CORE_SESSION`) with the socket and
  state under a short temp directory. Never touch the user's real core, nerdr,
  tmux sessions or running agents.
- Never kill a process found by matching a name or path, only PIDs you started.
- No stress tests, floods or long build loops without asking: the machine is in
  use.
- Never run a bare `nerdr-core server` from an agent shell for the real
  session: that core and every terminal in it would take the agent's
  environment.
- First build on a machine needs Zig (version from Ghostty's `build.zig.zon`) and
  `core/scripts/fetch-ghostty.sh`. libghostty is built once per Ghostty commit into
  `~/.cache/nerdr-core/ghostty`, shared by all worktrees. Do not delete that cache.
