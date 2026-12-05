# Frozen Decisions Receipt (`MST-001`, 2026-12-05)

Authority: `blueprints/OPEN_DECISIONS.md`. This receipt freezes `DEC-01..DEC-08` for execution and records host-reality decisions taken at freeze time.

| id | status | frozen value |
|---|---|---|
| DEC-01 | LOCKED | clean-room private pure-Rust repo; zero upstream files; external read-only refs (`external_ref_pin.md`) |
| DEC-02 | LOCKED | GPUI + `alacritty_terminal` + UDS/PEERCRED; `forbid(unsafe_code)` default; zero TCP |
| DEC-03 | LOCKED | strict term-first scope; tsunami/AI/telemetry/webview dropped |
| DEC-04 | LOCKED | two-layer chrome 34 px + 30 px; Term + GitWorktree tabs |
| DEC-05 | LOCKED | hot-CWD 5-level chain; Following default; AutoPinnedFile/ManualPinned |
| DEC-06 | LOCKED | clean `~/.config/zenterm` + `0600` SQLite WAL; CLI `zenterm-sh` / `zt` |
| DEC-07 | LOCKED (default) | macOS ARM64 primary; Linux musl `zenterm-sh`; Linux desktop compile-checked; Windows Tier-2 |
| DEC-08 | LOCKED (default) | `B3_FORMAL_VERIFIER=off`; python `validate stack|boundaries|export-ir` on every gate |

## Host-reality decisions

- DECIDE execution_substrate=in-session because the operator ran the master in a Claude Code session with subagents and no cron/tmux pool was requested; else `cron+tmux` per `references/substrate-cron.md`.
- DECIDE gpui_source=crates.io gpui 0.2.2 with feature `runtime_shaders` because `xcrun metal` fails (`missing Metal Toolchain`) on this host and runtime shader compilation avoids the offline Metal compiler; else `xcodebuild -downloadComponent MetalToolchain` and drop the feature.
- DECIDE release_signing=adhoc (`codesign -s -`) because `security find-identity -v -p codesigning` reports `0 valid identities`; else Developer ID signing + notarization once an identity is provisioned.
- DECIDE github_remote=deferred because creating `zenkit-labs/zenterm` on GitHub is an outward-facing action that needs explicit operator confirmation; the canonical repo is the local git repo at `/Users/mac/Github/zenterm`; else `gh repo create zenkit-labs/zenterm --private --source . --push`.
- DECIDE rust_toolchain=1.97.1 (stable) because it is installed and matches `C-HOST-M1ULTRA`; else 1.98.0.
- DECIDE git_binary=/usr/bin/git for network ops because `~/.local/bin/git` lacks `git-remote-https`; else install a full git.
