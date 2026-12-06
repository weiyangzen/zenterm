# Zenterm v1.0 closure report (MST-005)

Date: 2026-12-06. Repo: public at https://github.com/weiyangzen/zenterm under Apache-2.0 (DECIDE `github_remote=weiyangzen/zenterm`, `license=Apache-2.0`). Release: **1.0.0, GitHub pre-release, labelled community testing** (DECIDE `release_gate=headless_community_testing`).

Zenterm v1.0 is a clean-room, pure-Rust GPUI terminal built around three ideas:
- terminal-first: zenterm-pty/vt/term-view;
- a files explorer linked to the hot terminal's CWD, which never opens at `~` while a context exists;
- zenpi-style two-layer chrome tabs: a 34 px workspace row over a 30 px tab/worktree row.

All 31 items across the 6 blueprints were executed under the b3ehive v3 protocol. Each was accepted by the master after re-running its oracle; evidence is in `verify/receipts/acceptance.tsv` and the per-item logs.

## What shipped
| Layer | Crates |
|---|---|
| platform (7 items) | zenterm-view-api, core, store (0600 SQLite WAL), wps, rpc (0600 UDS + PEERCRED, zero TCP), secrets (Keychain), config, layout, cwd (5-level hot-CWD bus), conn (russh, strict known_hosts), fs (contained VFS, atomic writes), srv (daemon, in-process or standalone) |
| term leaf (5) | zenterm-pty, shell-integration (zsh/bash/fish/pwsh, OSC 7/133/16162), durable-job (reattachable jobs), vt (alacritty core + security sanitizer), sh (`zt` CLI, 14 subcommands), term-view (GPUI pane) |
| chrome leaf (4) | zenterm-workspace-model (Layer-1/Layer-2, argv-only git worktrees), two-layer-tabbar, window-shell (tiling, rail, menus) |
| files leaf (4) | zenterm-files-model (Following/Pinned state machine), file-preview (tree-sitter ×41, safe markdown/SVG/CSV/images, atomic quick-edit), files-view, side-widgets |
| app | `app/zenterm-desktop`: thin assembly, 1,462 LOC |

Totals: 25 workspace crates, about 65k lines of Rust, 1,401 tracked files. The learn corpus covers 518 in-scope WaveTerm files, 1:1 against the 1080-file manifest. There are 232 frozen fixtures, 164 of them adversarial.

## Release artifacts (`target/release-bundle/`, built by `packaging/build_release.sh`)
| Artifact | Detail |
|---|---|
| `Zenterm.app` | arm64, bundle id `dev.zenkit.zenterm`, version 1.0.0. Signed **ad-hoc** with hardened runtime (`codesign` flags `adhoc,runtime`). Includes `zenterm-sh` and the app icon. |
| `Zenterm-1.0.0-arm64.dmg` | 20 MB, UDZO, passes `hdiutil verify`, ad-hoc signed |
| `zenterm-sh-aarch64-apple-darwin` | 1.63 MB |
| `zenterm-sh-x86_64-unknown-linux-musl` | 2.13 MB, static, stripped |
| `zenterm-sh-aarch64-unknown-linux-musl` | 2.03 MB, static, stripped |
| `zenterm.cdx.json` | CycloneDX SBOM, 676 components; no wry/webkit/tauri/openssl/v8/deno |
| `zenterm-1.0.0-x86_64-linux.tar.gz` | Ubuntu 24.04 x86_64 desktop + `zt`, built natively by `.github/workflows/release-linux.yml` with gpui Wayland/X11 backends. Smoke-tested only (Xvfb + lavapipe first frame). Locally, `cargo-zigbuild check` also passes. |
| `SHA256SUMS` | Checksums for all of the above |

## Security receipt
- **cargo-deny** (advisories, bans, licenses, sources): passes. **cargo-audit**: 0 vulnerabilities; informational "unmaintained" warnings only. RUSTSEC-2026-0459 was fixed with rusqlite 0.41.
- **Unsafe code:** `#![forbid(unsafe_code)]` audit passes on 25 crates. The allowlist is exactly zenterm-pty and zenterm-secrets, and zenterm-pty ships with zero `unsafe`.
- **Network:** zero TCP/UDP sockets (checked with `lsof` against the live app and daemon). The socket is 0600 inside a 0700 dir, a peer-UID mismatch is rejected, and the daemon exits cleanly on SIGTERM.
- **Adversarial corpus:** the T-01..T-15 corpus replays with 0 failures through the platform, through every leaf closure gate, and through the assembled app (`--probe security`: 107 cases, 0 failures). It covers:
  - OSC 52 readback and >64 KiB bombs;
  - OSC 8 javascript/bidi links;
  - CSI 21t/19t reports and DECRQSS;
  - bracketed-paste spoofing;
  - SSH MITM, revoked keys and TOFU;
  - `../` and symlink VFS escapes;
  - markdown `<script>`;
  - SVG external fetch;
  - oversized RPC frames;
  - cd injection;
  - in-band zt verbs that read data.
- **Secrets:** the secret scan has 0 hits, and srv.log redacts secrets.
- **Clean room:** no upstream-style legacy files (Go/TS/SCSS/package.json) and no upstream attribution text outside `blueprints/`.

## Performance (measured on this host: Mac Studio, 20 cores, 100 Hz panel, other workloads raising the load average to 20–75)
| Budget (DECIDE `desktop_budgets=stack_floor`, user-approved) | Measured at acceptance |
|---|---|
| Cold start ≤ 300 ms (original target 100 ms; empty-GPUI floor 180 ms) | 211–255 ms |
| Idle RSS ≤ 110 MB (original 45 MB; empty-GPUI floor 61 MB) | 103.5–104.2 MB |
| Key-to-render-ready p95 ≤ 4 ms | 0.51–1.3 ms |
| Key-to-photon p95 ≤ render-ready + 1 refresh + 2 ms (original 4 ms; refresh is 10 ms) | 9.1–11.1 ms |
| 100 MB flood ≤ max(1 s, 1.1 × raw PTY) | 1.66–2.39 s, tracking the raw macOS PTY rate; the parser alone takes 0.70–0.82 s |
| Stress 10 workspaces × 5 tabs × 4 panes, p95 frame ≤ 16.7 ms | 11.7–11.9 ms |
| Hot-CWD sync ≤ 100 ms, zero focus steal | local 18–20 ms, SSH 9–12 ms |
| CJK IME | commits `你好` |

## Visual craft
Golden baselines were reviewed by the master and approved by sha256 (`verify/golden_approved/`):
- term: 8;
- chrome: 12;
- files: 10;
- desktop: 2.

Every set covers Dark and Light. All renders are deterministic (two renders differ by 0.00000). Every colour and size comes from `DesignTokens`, aligned to the visual-craft canon (OKLCH accents, 34+30 px chrome, 1.5 px focus ring, 60% inactive panes, Reduce Motion respected). The app icon is rendered by CoreGraphics from `packaging/macos/make_icon.swift`.

## Release gate (MST-005)
The final gate is headless. It re-runs no window or timing tests, because those take over the operator's desktop and flip with host load: four automated attempts hit a flood timeout, a key-latency failure and an oracle self-match bug. Instead, it checks that:
- every GUI/timing item has its passing acceptance receipt;
- Dark/Light golden approvals are recorded;
- the `docs/COMMUNITY_TESTING.md` checklist exists.

It re-runs the security checks (cargo-deny, cargo-audit, unsafe audit, secret scan), the release build, codesign/hdiutil verification, the SBOM, the musl size and static-linking checks, the Linux compile check and the clean-room checks.

## Oracle revisions and decisions made during execution (all recorded in `blueprints/canon/frozen_decisions.md`)
- **Oracle bugs fixed by the master:** a PLT-003 parent-side env assert, and `@ROOT@` substitution in black-box tests.
- **`perf_oracles`:** wall-clock budgets run isolated, best of 3, with unchanged limits.
- **`desktop_budgets=stack_floor`:** the user approved revising the MST-004 cold start/RSS/photon/flood budgets to the measured GPUI 0.2.2 floor.
- **Other decisions:** `rpc_auth=peercred_only`, `unsafe_allowlist=pty,secrets`, `linux_xattr_patch=vendored`, `linux_desktop=ci_ubuntu_24_04`, `macos_signing=adhoc_until_developer_id`, `windows=port_then_vm_test`.
- **MST-005 oracle bug fixed by the master:** the upstream-attribution grep matched its own source line.
- **Learn review:** the LRN-005 non-author review rejected 3 entries (R-02, R-04, R-06), which were corrected, and downgraded 7, which stand.

## Known limitations
1. **Signing:** ad-hoc only. Developer ID signing and notarization need an Apple Developer identity, which this host lacks. `ZT_SIGN_IDENTITY` is supported by the build script.
2. **Performance targets below the GPUI 0.2.2 floor:** the original targets (cold start 100 ms, RSS 45 MB, photon 4 ms) remain v1.x goals. Levers:
   - a vendored GPUI that presents on input;
   - precompiled Metal shaders instead of `runtime_shaders`;
   - dropping 4× MSAA path textures.
3. **Flood:** bounded by macOS PTY throughput (~1 KiB per read, roughly 20–118 MiB/s depending on host load).
4. **Linux desktop:** built on Ubuntu 24.04 CI and smoke-tested under Xvfb only; it has not run on real Linux hardware (community testing). Saved secrets are unavailable on Linux: there is no Secret Service backend yet. The `zt` musl helpers are fully built.
5. **Untested shells:** fish and pwsh integration scripts are written but were not executed on this host, which has neither installed.
6. **Remote files:** remote preview/edit and create/rename/delete each still make one synchronous SFTP round-trip on the UI thread. Symlink resolution in SftpVfs is serial.
7. **CLI gaps:** `zt edit --wait` is not implemented. Side-widgets capture their theme when created, so they don't follow live theme changes.
8. **Item size:** some crates exceed the soft per-item LOC budget (files-view, term-view, tabbar, window-shell).
9. **Windows:** not available. A port (ConPTY, named pipes, credential store) follows, tested in a Windows VM before release.
10. **Release verification:** GUI and timing checks were not re-run for the final gate; see `docs/COMMUNITY_TESTING.md`.
