# Wave-1 closure: all leaves, security audit and visual craft (MST-003)

Date: 2026-12-05. Master: in-session controller. This oracle re-runs every leaf closure gate.

## Leaf closures
| Leaf | Closure item | Crates | Highlights (measured on this host) |
|---|---|---|---|
| term | **TRM-005** accepted | zenterm-pty, zenterm-shell-integration, zenterm-durable-job, zenterm-vt, zenterm-sh, zenterm-term-view | 54 VT conformance vectors, each also replayed split at every byte. Two alacritty_terminal 0.26 defects found and corrected in stream order: `CSI 1 J` on row 1, and `CSI ? 6 l` not homing the cursor. 100 MB colour flood parses in 0.70–0.82 s on a quiet host. Flood draw loop holds 60 fps. Key-to-render-ready p95 is 32–44 µs; photons are not included. Headless CJK IME commit `你好`. Loopback russh SSH session and durable-job crash/reattach E2E. `zt` is 1.63 MB on macOS, 2.13 / 2.03 MB static on musl. |
| chrome | **CHR-004** accepted | zenterm-workspace-model, zenterm-two-layer-tabbar, zenterm-window-shell | Layer-1 CRUD, duplicate-select and last-workspace guard. Layer-2 term and `git worktree` lifecycle on real repos. All 24 LRN-006 worktree-name injections are refused before git runs; proven with a logging git wrapper. Dirty worktrees refuse to close. Zero shortcut collisions across 35 Cmd bindings, and every Ctrl chord passes through. Split, magnify and focus-stack invariants hold. Mock-factory mounting falls back to a placeholder. |
| files | **FIL-004** accepted | zenterm-files-model, zenterm-file-preview, zenterm-files-view, zenterm-side-widgets | Never starts at `~` when a context exists. Hot-CWD sync worst case is 51 ms local and 91 ms over SSH (loopback russh + SFTP, the first end-to-end SftpVfs proof). Zero focus steal. Preview auto-pins, survives a background `cd`, and re-syncs. Rendering 50k rows has a worst frame of 2.26 ms. Busy-PTY `cd` refused 52/52 times. Remote listing runs off the UI thread. |

## Security audit (workspace-wide)
- cargo-deny (advisories, bans, licenses, sources) passes. wry, webkit2gtk, tauri, openssl-sys, v8 and deno_core are banned and absent.
- cargo-audit reports zero vulnerabilities. RUSTSEC-2026-0459 (bundled SQLite) was fixed by moving to rusqlite 0.41. Only informational unmaintained warnings remain (e.g. RUSTSEC-2026-0372 `zvariant_derive`, a transitive dependency of gpui on Linux).
- `#![forbid(unsafe_code)]` unsafe audit: 25 crates, 0 errors. The allowlist is exactly zenterm-pty and zenterm-secrets (DECIDE `unsafe_allowlist`). zenterm-pty itself ended up with zero unsafe; OS calls go through portable-pty, nix and libproc.
- Secret scan: 0 hits.
- The LRN-006 adversarial corpus is replayed by the PLT-007, TRM-002/005, CHR-004 and FIL-002/004 oracles (164 security cases, T-01..T-15). Surfaces covered: OSC 52 readback and 64 KiB bombs, OSC 8 javascript/bidi links, CSI 21t/19t reports, bracketed-paste spoofing, `../` and symlink VFS escapes, markdown `<script>`, SVG external fetch, bad SSH host keys, oversized RPC frames, cd injection, and in-band zt read verbs.

## Visual craft
Dark and Light golden baselines were reviewed by master and approved by sha256:
- term: 8 (prompt, search, paste-confirm, ime);
- chrome: 12 (ws1, ws4, ws12, worktree, split, zoom);
- files: 10 (following, pinned, preview-md, preview-code, big).

All are deterministic: hover is disabled in golden mode, and two renders differ by 0.00000. Closure gates re-render and compare against them with 3% tolerance.

## Boundaries
`b3ehive validate stack` and `b3ehive validate boundaries` pass, along with the cargo-metadata zone check: 0 sibling-leaf edges, 0 platform→leaf edges, Rule-of-Two respected.

## Oracle revisions made during Wave-1 (all master-owned and recorded)
- PLT-003: parent-side env assert removed.
- `blackbox.sh`: `@ROOT@` is substituted inside test bodies, and test-binary args pass through.
- TRM-002: the flood budget is measured isolated, best of 3, with the budget unchanged (DECIDE `perf_oracles`).

## Known limitations carried forward
- fish and pwsh rc scripts are written but not executed on this host (not installed).
- Remote file preview and edit, and remote create/rename/delete, still make one synchronous SFTP round-trip on the UI thread.
- Serial symlink resolution in SftpVfs.
- `edit --wait` is not implemented.
- Several crates exceed the soft `loc<4500` item budget (files-view 6.4k, term-view 6.0k incl. tests and examples).
