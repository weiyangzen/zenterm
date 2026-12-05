# LRN-005 Validation Policy

An invariant in `traceability_index.tsv` is **absorbed** only when a mechanically run check exercises it. Text in a rationale file is not enough. This policy names, for each target crate, the oracle gate, the black-box acceptance surface, the LRN-006 fixture corpora, and the goldens.

## Shared rules

1. **Black-box.** Gates compile tests against the frozen public API (`.b3/platform_contract.md`, `.b3/leaf_contract.md`) and never against private items. A crate passes when its own item's gate is green, after `cargo fmt --check`, `cargo clippy --all-targets -D warnings` and `cargo test`.
2. **Fixtures (LRN-006).** Fixtures live under `platform/learn_fixtures/` and are frozen by `MANIFEST.sha256`. They are independently authored from the notes, never copied from upstream tests (`gate_lrn_diff_fixtures.sh` scans for upstream source text). There are four corpora:
   - `vt/`: OSC 7/52/8/133/16162 streams.
   - `layout/`: action-replay traces.
   - `hot_cwd/`: steps that expect each of the 5 levels.
   - `security/`: at least 30 cases with `threat: T-NN`, `expect` ∈ `reject|strip|cap|confirm|block`, and at least 2 cases per threat row.
3. **Upstream tests are audit-only.** Rows with `mapping_mode=generated_support` that are tests become LRN-006 fixture cases or crate unit tests written from the note's behavior description, which gives test parity without code reuse.
4. **Security parity.** Each threat row T-01..T-15 is kept green by the gate listed in `canon/zenterm_security_threat_model.md` §3. A crate that absorbs a hardened invariant (`invariants` prefix `harden:`) must have at least one red/green case for it in its gate or in the security corpus.
5. **Goldens.** Visual crates render deterministic scenes and compare them against `zenterm_visual_craft_tokens.md` §14 goldens, in both Dark and Light. All geometry and colour come from `DesignTokens`, and no hex literal appears in views.
6. **Boundary.** `gate_plt_workspace.sh` and the master boundary scanner enforce `leaf ↛ leaf`, `platform ↛ leaf`, `forbid(unsafe_code)` (with an allowlist of `zenterm-pty` and `zenterm-secrets`), zero TCP, and `cargo-deny`.

## Per-crate validation matrix

| crate | owning item | oracle gate | black-box acceptance (what the gate asserts) | LRN-006 fixtures / threat rows | goldens |
|---|---|---|---|---|---|
| zenterm-view-api | PLT-001 | `verify/gates/gate_plt_workspace.sh` | ids, `ConnectionRef`, `HotCwdSnapshot`, `BlockViewFactory`/`ShellHostApi`, and `DesignTokens` compile without gpui. The gpui feature is gated, and the crate is the only cross-leaf surface | T-11, T-12 (workspace policy) | token values feed every golden |
| zenterm-core | PLT-002 | `verify/gates/gate_plt_store.sh` | `new_id` prefix plus UUIDv7, version counters, serde round-trip of Window/Workspace/Tab/Block/Job | — | — |
| zenterm-store | PLT-002 | `verify/gates/gate_plt_store.sh` | db, -wal and -shm files are `0600` in a `0700` dir. WAL, foreign keys, cascade delete. Hostile strings round-trip unchanged. Prepared statements only | `security/` T-15 (symlink-planted db) | — |
| zenterm-wps | PLT-003 | `verify/gates/gate_plt_rpc_config.sh` | `*` matches one segment and `**` matches the tail. Ring history is bounded. A slow subscriber drops the oldest event and counts the drop. Dropping a `Subscription` unsubscribes | — | — |
| zenterm-rpc | PLT-003 | `verify/gates/gate_plt_rpc_config.sh` | Frames are 4-byte BE length plus JSON. An oversize frame (over 8 MiB) closes the connection. The socket is `0600` in a `0700` dir. A wrong peer uid is rejected and counted. Unknown method returns -32601 | `security/` T-01 | — |
| zenterm-secrets | PLT-003 | `verify/gates/gate_plt_rpc_config.sh` | `MemoryStore` round-trip works. `redact` masks every occurrence. `Redacted<T>` prints `***`. No secret appears in `Debug` output | `security/` T-07 | — |
| zenterm-config | PLT-003 | `verify/gates/gate_plt_rpc_config.sh` | `ZENTERM_HOME` paths are correct. The default files widget is `$HOT_CWD` and never `~`. The OSC 52 policy is never Read. An invalid edit keeps the last good config | `security/` T-02 (policy default) | — |
| zenterm-layout | PLT-004 | `verify/gates/gate_plt_layout.sh` | `apply` is atomic, leaving state unchanged on error. MRU focus is restored after remove. Rects tile exactly. Ratios are clamped to 0.1..0.9. `replay` is deterministic | `layout/` action traces | — |
| zenterm-cwd | PLT-005 | `verify/gates/gate_plt_hot_cwd.sh` | Resolution follows 5 levels: focused term, then MRU term, then tab root, then workspace root, then home. A focused non-terminal block never steals the hot terminal. Updates are debounced and emit only on change. OSC 7 parsing rejects control characters and relative paths | `hot_cwd/` (all 5 levels), `vt/` OSC 7 | — |
| zenterm-conn | PLT-006 | `verify/gates/gate_plt_conn_fs.sh` | A known_hosts Mismatch or Revoked entry fails before auth. An Unknown host prompts and appends only on accept. Agent forwarding is off by default. Hashed hosts and `[host]:port` entries parse | `security/` T-06 (bad host keys) | — |
| zenterm-fs | PLT-006 | `verify/gates/gate_plt_conn_fs.sh` | `safe_join` rejects absolute paths, `..`, NUL and symlink escape. Writes are atomic (temp, fsync, rename). A changed mtime yields Conflict. Writes use `O_NOFOLLOW` | `security/` T-08 (`../`, symlink) | — |
| zenterm-srv | PLT-007 | `verify/gates/gate_plt_daemon_parity.sh` | Zero listening TCP ports (lsof). Core RPC methods respond. `cwd:hot` is forwarded. The log file is `0600` and redacted. SIGTERM causes a clean exit. A wrong uid is rejected via `ZENTERM_TEST_EXPECT_UID` | `security/` T-01, T-07, plus full `MANIFEST.sha256` presence | — |
| zenterm-pty | TRM-001 | `verify/gates/gate_trm_pty.sh` | spawn/resize/try_wait work. Foreground pid and name are reported. Every unsafe block carries `// SAFETY:` | T-12 | — |
| zenterm-shell-integration | TRM-001 | `verify/gates/gate_trm_pty.sh` | rc files are `0600`. `quote_arg` and `cd_command` never interpolate unquoted text. OSC 16162 `ready/running/exit/meta` is emitted | `vt/` OSC 16162/133/7, `security/` T-13 | — |
| zenterm-durable-job | TRM-001 | `verify/gates/gate_trm_pty.sh` | Reattach replays the bounded ring (2 MiB) and then streams live. The attach socket is `0600` and checked with PEERCRED | T-01 | — |
| zenterm-vt | TRM-002 | `verify/gates/gate_trm_vt.sh` | Sanitizer behavior: OSC 52 `?` read is blocked. Writes over 64 KiB are capped. OSC 8 links are filtered by scheme. CSI 21t and other window reports are blocked. Bracketed-paste markers are stripped | `vt/` all OSC; `security/` T-02, T-03, T-04, T-05, T-14 | — |
| zenterm-sh | TRM-003 | `verify/gates/gate_trm_wsh.sh` | The subcommand set is complete. The client uses `RpcClient` over the UDS. The in-band OSC fallback covers only view/edit/notify/badge/focus. Stripped musl/macOS binaries are 6 MB or less. No tokio or gpui in the tree | T-01 (no read-back over in-band) | — |
| zenterm-term-view | TRM-004 | `verify/gates/gate_trm_view.sh`, closure `gate_trm_closure.sh` | IME marked text works. Paste confirms when `needs_confirm`. OSC 8 Cmd-click follows `link_verdict`. `CdTo` is accepted only when the shell is Ready, otherwise `TerminalBusy` | `security/` T-05, T-13, T-14; 100 MB flood, key-to-photon | term pane goldens, gutter ticks |
| zenterm-workspace-model | CHR-001 | `verify/gates/gate_chr_workspace_model.sh` | Opening the same path selects the existing workspace. The 64-workspace cap holds. Closing the last workspace asks for quit confirmation. `validate_worktree_name`. A dirty worktree refuses close | `security/` T-10, T-15 | — |
| zenterm-two-layer-tabbar | CHR-002 | `verify/gates/gate_chr_tabbar.sh` | `route_keystroke` routes plain Ctrl to the terminal. `bindings()` shows zero collisions. `layout_tabs` handles overflow | — | 34 px + 30 px two-row bar, Dark/Light |
| zenterm-window-shell | CHR-003 | `verify/gates/gate_chr_window_shell.sh`, closure `gate_chr_closure.sh` | The tiling canvas is driven by `compute_rects`. Focus goes to `HotCwdBus::set_focus`. Layout persists. Headers are 100%/60%. The focus ring is 1.5 px | T-10 end-to-end via tabbar | golden example binary scenes |
| zenterm-files-model | FIL-001 | `verify/gates/gate_fil_hot_cwd_model.sh` | The initial location is `bus.resolve()`, never `~` unless at level Home. The model follows the Following, AutoPinnedFile and ManualPinned states. `cd_hot_term_here` requires a Ready shell on the same connection | `hot_cwd/`, `security/` T-08 | — |
| zenterm-file-preview | FIL-002 | `verify/gates/gate_fil_preview.sh` | `classify` caps files at 10 MiB and CSV at 1 MiB. Raw HTML never becomes an element. `javascript:` and `data:` links are disallowed. SVG fetches no external resources. `EditBuffer` save returns Conflict on an mtime change | `security/` T-09 (`<script`) | preview goldens |
| zenterm-files-view | FIL-003 | `verify/gates/gate_fil_view.sh`, closure `gate_fil_closure.sh` | `uniform_list` is virtualized. Following and Pinned pills are shown. The view never steals focus on a hot-CWD update. The cd button is disabled when the shell is busy | `security/` T-13 (busy-PTY cd) | files header pill goldens |
| zenterm-side-widgets | FIL-003 | `verify/gates/gate_fil_view.sh` | The sysinfo ring is fixed-capacity. Process signals require confirmation and a pid-reuse check | — | widget rail goldens |
| zenterm-desktop | MST-004 | `verify/gates/gate_mst_desktop_e2e.sh` | Cold start 100 ms or less. Idle RSS 45 MB or less. Zero TCP. Live hot-CWD sync in 100 ms or less with zero focus steal. Exploit rejections end-to-end | full `security/` corpus | Dark/Light full-window goldens |

## Gate availability

Gates that already exist in `verify/gates/`:
- `gate_plt_workspace`
- `gate_plt_store`
- `gate_plt_rpc_config`
- `gate_plt_layout`
- `gate_plt_hot_cwd`
- `gate_plt_conn_fs`
- `gate_plt_daemon_parity`
- `gate_trm_vt`
- `gate_lrn_diff_fixtures`

The `trm_pty`, `trm_wsh`, `trm_view`, `chr_*`, `fil_*` and `mst_desktop_e2e` gates are declared as oracles in blueprints `02`..`05` and `00`, and they are authored by their owning items. Until a gate exists, the crate's rows count as **mapped but not absorbed**. The master must not accept the owning item without it.

## Re-validation triggers

- A change to a crate's public API in `.b3/*_contract.md` reruns that crate's gate and every gate of crates whose traceability rows name it.
- A change to the LRN-006 corpus (new `MANIFEST.sha256`) reruns `gate_plt_daemon_parity.sh`, `gate_trm_vt.sh`, and every closure gate.
- A change to `traceability_index.tsv` reruns `gate_lrn_transform_contract.sh`.
