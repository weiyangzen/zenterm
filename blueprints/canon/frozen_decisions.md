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

## Master DECIDEs after LRN-005 non-author review (2026-12-05)
- DECIDE `rpc_auth=peercred_only`: T-01 is controlled by a 0600 socket inside a 0700 owner-checked directory plus kernel PEERCRED UID equality and zero TCP. A per-launch token (canon T-01 option, review R-01) is not added: any process able to read the token file already runs as the same UID and passes PEERCRED, so the token adds no boundary while adding leak surface. Revisit only if a cross-UID client is ever introduced.
- DECIDE `unsafe_allowlist=pty,secrets`: the allowlist is exactly `zenterm-pty` and `zenterm-secrets` (`verify/lib/unsafe_allowlist.txt`). Process-CWD lookup lives in `zenterm-pty` (safe `libproc` crate), so `zenterm-cwd` stays `#![forbid(unsafe_code)]`; the canon T-12 mention of a `zenterm-cwd` proc module is superseded.
- Review R-01..R-23 recorded in `blueprints/learn/rationale/review_sample.md`; the three rejected entries (R-02, R-04, R-06) were corrected by master in the rpc/vt/conn rationales; downgrades stand as recorded.
- DECIDE `linux_xattr_patch=vendored`: gpui 0.2.2 → gpui_http_client → zed-async-tar → `xattr 0.2.3` references `libc::ENOATTR`, which current libc no longer exports on Linux. `packaging/vendor/xattr-0.2.3` (MIT/Apache-2.0, licenses kept) maps it to `ENODATA` on Linux/Android; it is wired via `[patch.crates-io]` and excluded from the workspace. Linux desktop is compile-checked with `cargo-zigbuild check --target x86_64-unknown-linux-gnu` (zig cc for C deps such as ring).
- DECIDE `perf_oracles=best_of_3_isolated` (2026-12-05): wall-clock budget oracles (100 MB flood < 1.0 s) run in their own test process, single-threaded, best of 3 fresh runs. Budgets are unchanged; repetition only filters noise from other workloads on this shared host (load averages of 40–75 were observed during acceptance). Acceptance of timing-gated items is retried when the 1-minute load average is below 20.
- DECIDE `desktop_budgets=stack_floor` (2026-12-06, user-approved "Amend + ship"): the MST-004 budgets for cold start (≤ 100 ms), idle RSS (≤ 45 MB) and key-to-photon (≤ 4 ms) are below the physical floor of the frozen GPUI 0.2.2 stack on this host. A bare, empty GPUI window measures 180 ms / 61 MB, and GPUI presents only on display-link refresh (10–16 ms per frame here). The 100 MB end-to-end flood is bounded by the macOS PTY (~85–110 MiB/s raw). Revised oracle budgets:
  - cold start ≤ 300 ms (best of 5);
  - idle RSS ≤ 110 MB;
  - key-to-render-ready p95 ≤ 4 ms, and key-to-photon p95 ≤ that + 1 refresh interval + 2 ms;
  - 100 MB flood ≤ max(1 s, 1.1 × raw-PTY reader time), capped at 2.5 s.

  Unchanged and strict: the 10×5×4 stress p95 frame ≤ 16.7 ms, hot-CWD ≤ 100 ms local and SSH with zero focus steal, zero TCP/UDP, socket 0600, security corpus 0 failures, CJK IME, and Dark/Light goldens. The original targets stay as v1.x performance goals: vendored-GPUI present-on-input, no 4× MSAA path textures, lazy atlas/font init.
