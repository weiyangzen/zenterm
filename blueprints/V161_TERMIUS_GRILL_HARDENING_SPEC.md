# Zenterm v1.6.1 Termius-Replacement Adversarial Grill & Hardening Spec (`C-ZT-V161-GRILL-SPEC`)

> **Status**: Active minor-append hardening specification (`2026-12-09`), preserving all accepted `[x]` v1.0–v3.0 items under non-regression (`DEC-01..DEC-16`).
> **Method**: Three consecutive adversarial user-perspective rounds (`Grill → Patch Blueprint → Fix Real Code → Verify Oracle Gates`) comparing Zenterm `v1.6.0` desktop feel head-to-head against Termius (excluding operator-declined items: mandatory SaaS cloud account, commercial team sync in v1.6, mobile app in v1.6, automatic output-triggered password injection per `DEC-13`, replacing Hot-CWD single-pane default per `DEC-10`, and Termius's permanent giant sidebar per `DEC-09`).

---

## 1. Round 1 Grill Findings — 🔴 Red Blockers (`R1`–`R5`)

| ID | Severity | Defect Summary | Root Cause & Affected Files | Fix Owner |
|---|---|---|---|---|
| **R1** | 🔴 Red | **120 s GPUI main-thread deadlock on unknown SSH host (TOFU) or 2FA + UI freeze on slow/unreachable SSH connect + non-retryable failure** | `TermViewFactory::build` (`zenterm-term-view/src/lib.rs`) and `TermBlockView::reconnect_now` (`view.rs`) call `open_channel_backend` synchronously on the GPUI main thread; `ConnManager::remote_opener` blocks on `rt.block_on(SshConnection::connect_chain(...))` while `wire_challenge_modal` waits up to 120 s for the GPUI main thread to open the modal. On error, `mount.rs` replaces the block with a non-retryable `PlaceholderView`. | `TRM-014`, `MST-017` |
| **R2** | 🔴 Red | **MITM Red-Alert modal & interactive Password/Passphrase auth fallback unwired** | `ConnManager::connect_vault_host` & `connect_ssh_for_spec` convert `ConnError::HostKeyMismatch` straight to `io::Error` without invoking `challenge_handler(InteractiveChallenge::HostKeyMismatch)`, so the fail-closed Red-Alert MITM modal in `WindowShell` never appears on real connections. Password-only hosts and passphrase-encrypted keys fail immediately instead of prompting interactively. | `PLT-017`, `MST-017` |
| **R3** | 🔴 Red | **Hosts / Tunnels / Snippets / Identities / Vault Sync UI missing interactive CRUD forms, Ed25519 Keygen, Multi-Host checkbox picker, and `.ztvault` Export/Import controls** | `zenterm-hosts-view/src/view.rs` sets `host_draft` on `+ New Host` without rendering any editor drawer; lacks Host Edit/Delete/Favorite/Protocol/Group/Jump/Identity forms, `+ New Group`, `+ New Tunnel` + live TX/RX refresh timer, `+ New Snippet` + `{{var}}` inputs + host checkboxes (`batch_selected_hosts` always empty), `+ New Identity` + pure-Rust Ed25519 Keygen, and `.ztvault` Export/Import + `Copy ~/.ssh/config` actions. | `PLT-017`, `CHR-016` |
| **R4** | 🔴 Red | **Three broken `zt` CLI-to-Desktop wirings** | (1) `zenterm-sh` sends `"native": true` (and `"system_ssh": true`) while `app/zenterm-desktop/src/zt.rs` only checks `"transport": "native"` — so `zt ssh` always falls back to system `ssh(1)`; `--system-ssh` also undocumented in `SSH.help`. (2) `zt tunnel start/stop <id>` verb `"tunnel"` unhandled in `zt.rs` (`HostError::Unsupported`). (3) `zt broadcast on` without `--blocks` sends empty `blocks: []`, which `WindowShell::set_broadcast` treats as disabling broadcast. | `PLT-017`, `TRM-014`, `CHR-016`, `MST-017` |
| **R5** | 🔴 Red | **Missing scroll containers + broken real-world Dual-Pane SFTP flow** | `zenterm-hosts-view` panels (plus hardcoded `.take(12)` on `~/.ssh/config`) and `zenterm-files-view/src/dual_ui.rs` clip overflow without vertical scrolling. Clicking `SFTP` on an unconnected host errors (`"not connected"`) instead of lazily connecting SSH. `FilesView::tick` does not poll `TransferEngine` progress or auto-refresh the opposite pane on completion, and `DualPaneModel::refresh` blocks the GPUI main thread on remote `SftpVfs::read_dir`. | `FIL-007`, `CHR-016`, `MST-017` |

---

## 2. Round 2 Grill Targets — 🟡 Yellow UX Gaps (`Y1`–`Y9` + Round 2 Newly Discovered Issues)

| ID | Severity | Gap Summary | Fix Owner |
|---|---|---|---|
| **Y1** | 🟡 Yellow | `⇧⌘K` Palette, `AuthModalState`, and `HostsView` inputs must support `⌘V` clipboard paste, `⌘A` select/clear, and clean keystroke handling without focus leaks. | `CHR-016` |
| **Y2** | 🟡 Yellow | `~/.ssh/config` `Connect` action in `HostsView` must pass `ssh://<alias>` (not expanded `user@hostname:port`) so `load_ssh_config_full` preserves `IdentityFile`, `ProxyJump`, and `ProxyCommand`. | `CHR-016` |
| **Y3** | 🟡 Yellow | `WindowShell::block_spec_from_effective` must populate `term:log_path` (`0600` file under `<data_dir>/session-logs/`) whenever `eff.options.session_logging == true`. | `CHR-016` |
| **Y4** | 🟡 Yellow | `TermBlockView` must defer `META_STARTUP_SNIPPET` until first remote PTY output (or 600 ms fallback timer) instead of firing at `t = 0 ms` before shell readiness. | `TRM-014` |
| **Y5** | 🟡 Yellow | Broadcast Input must forward `⌘V` pasted text via `write_user_input` and provide per-pane include/exclude toggle controls so users can drop a pane from broadcast without killing the whole group. | `PLT-017`, `TRM-014`, `CHR-016` |
| **Y6** | 🟡 Yellow | Dual-Pane SFTP must allow clicking Left/Right endpoint badges to switch between `Local` and any connected/Vault SSH host (`Remote ↔ Remote`) plus drag-and-drop transfer between panes. | `FIL-007` |
| **Y7** | 🟡 Yellow | `HostsView` must render a live search input bar (`model.search`) and let `Templates` enter a custom name with immediate `refresh()` and Delete support. | `CHR-016` |
| **Y8** | 🟡 Yellow | `SysinfoView` must render remote Disk, Network RX/TX, and Load Avg cards (already parsed by `RemoteStatsSnapshot`), and `ProcessesView` must display a crisp `Host · <label>` remote badge header. | `FIL-007` |
| **Y9** | 🟡 Yellow | Wire `list_serial_ports()` into Host creation UI, honor `serial_local_echo` in `TermBlockView`, and offset the Broadcast pill when `Cmd+F` search bar is open so overlays never collide. | `TRM-014`, `CHR-016` |

### Round 2 Newly Discovered Findings (`R2-1`..`R2-6`)

| ID | Severity | Defect Summary | Root Cause & Affected Files | Fix Owner |
|---|---|---|---|---|
| **R2-1** | 🔴 Red | **Synchronous Multi-Host Snippet Execution & Tunnel Start in `HostsView` Deadlocks / Freezes GPUI Main Thread** | Clicking `Multi-Host` or `Start Tunnel` in `zenterm-hosts-view/src/view.rs` called `run_snippet_on_selected_hosts` / `toggle_tunnel` synchronously on the GPUI main thread (`rt.block_on`), freezing UI during SSH exec and deadlocking 120 s on TOFU/2FA. Move both onto `cx.background_executor().spawn(...)` with live busy indicators. | `CHR-016` |
| **R2-2** | 🔴 Red | **`KeyKeychain` Passphrase Keys Unprompted + `~/.ssh/config` `ProxyJump` / `ProxyCommand` Ignored on Quick Connect + Dead-Conn Eviction Missing** | `ConnManager::build_auth_for_effective` used `Auth::KeyPem` without passphrase prompt fallback (`Auth::KeyPemWithPrompt` added to `zenterm-conn`); `connect_ssh_for_spec` ignored `resolved.proxy_jump` chains & `resolved.proxy_command`, and only cached by resolved IP rather than alias `ConnectionRef`; `remote_opener` didn't evict & retry on stale `RemoteSession::open` failure. | `PLT-017`, `MST-017` |
| **R2-3** | 🟡 Yellow | **`AuthModalState` `[x] Save in OS Keychain` Checkbox Was Never Persisted** | `AuthModalState` rendered `[ ] Save in OS Keychain`, toggled `save_to_keychain`, then discarded it in `submit()`. Wire `WindowShell::resolve_auth_modal` to persist password into `VaultStore` + `SecretStore` (`KeychainStore`) when checked (zero plaintext in SQLite). | `CHR-016` |
| **R2-4** | 🟡 Yellow | **`HostsView` Missing Empty-State Guidance, Split-Pane Launch, Focus Auto-Refresh, and `Enter`-to-Submit on Forms** | Empty Tunnels/Snippets/Identities/KnownHosts/Templates tabs rendered blank void; clicking `Connect` only supported `NewTab` (added `Split`); switching back to `HostsView` didn't refresh external Vault changes (`cx.on_focus` refresh); pressing `Enter` in single-line form fields didn't submit. | `CHR-016` |
| **R2-5** | 🟡 Yellow | **Serialized `wire_challenge_modal` & `AuthModalState::Drop` Fail-Closed Cleanup** | Concurrent background SSH connects could overwrite `WindowShell.auth_modal` and stall the superseded thread for 120 s. Added `oneshot` serialization in `wire_challenge_modal` and `Drop` -> `InteractiveResponse::Reject` cleanup on `AuthModalState`. | `CHR-016`, `MST-017` |
| **R2-6** | 🟡 Yellow | **Dual-Pane `OpenDualSftp` `host_id` Preservation** | Preserve `host_id` on `files:left_host_id` / `files:right_host_id` when opening `DualSftpTarget::Remote` so multi-identity hosts sharing `user@host:port` resolve deterministically. | `CHR-016` |

### Round 3 Newly Discovered Findings (`R3-1`..`R3-3`)

| ID | Severity | Defect Summary | Root Cause & Affected Files | Fix Owner |
|---|---|---|---|---|
| **R3-1** | 🔴 Red | **Vault Host Label & Default Port `:22` Mismatch Breaks SSH Pool Reuse, SFTP Cache & Live Remote Telemetry** | `ConnManager::build_hop` sets `target.host = eff.host.label` and `SshTarget::connection_ref()` sets `port: None` for `:22`, whereas `Host::to_connection_ref()` sets `host = eff.hostname` and `port: Some(22)`. Furthermore `connect_vault_host` called `register_connection()` (keyed only by `SshTarget`) instead of `register_connection_for_ref(eff.connection_ref(), ...)`, `register_connection_for_ref` did not alias `vfs_factory`, and `wire_vfs_hooks` compared raw `==`. Add `canonical_conn_key` (`port: Some(port.unwrap_or(22))`), `ConnVfsFactory::register_ssh_alias`, and pooled alias/canonical lookup in `conn_mgr.rs` + `vfs.rs`. | `FIL-007`, `MST-017` |
| **R3-2** | 🟡 Yellow | **Layered Global/Tab/Page Env Overrides Dropped on Remote SSH PTYs** | `ConnManager::remote_opener` passed `&[]` to `RemoteSession::open` instead of forwarding `EnvOverride::Set(k, v)` pairs from `spec.env`. Forward resolved `env_pairs` on both initial open and reconnect retry. | `MST-017` |
| **R3-3** | 🟡 Yellow | **Dual-Pane SFTP State Lost on Workspace Restart & Async `PaneIo::start` Error Header Missing `HeaderChanged`** | `FilesView::spec()` did not serialize `files:dual`, `files:left_conn`, `files:right_conn`, `files:left_path`, `files:right_path` on workspace snapshot; `TermBlockView::finish_async_connect` omitted `HostRequest::HeaderChanged` when `PaneIo::start` failed. | `TRM-014`, `FIL-007` |

---

## 3. Architecture & Blueprint Decomposition (`v1.6.1` Minor-Append)

1. **`plt#PLT-017` (`zenterm-conn`, `zenterm-view-api`)**:
   - Pure-Rust Ed25519 SSH keypair generator (`keygen.rs`: `generate_ed25519_keypair(comment)` → OpenSSH PEM in `SecretString` + `ssh-ed25519` public key + SHA-256 fingerprint, `#![forbid(unsafe_code)]`, zero new crates).
   - Interactive `PasswordPrompt` & `PassphrasePrompt` auth hooks inside `Auth` (`session.rs` + `handler.rs`) so password-only hosts and passphrase-encrypted keys prompt cleanly on the same SSH handshake without leaking secrets in `Debug`/logs.
   - Additive `HostRequest::ToggleBroadcastPane { block_id: BlockId }` and `HostRequest::SetBroadcastActiveTab { enabled: bool }` in `zenterm-view-api`.
2. **`term#TRM-014` (`zenterm-term-view`, `zenterm-sh`)**:
   - Non-blocking background remote channel open & reconnect (`ConnPhase::{Connecting, Connected, Failed(String)}`): `TermViewFactory::build` returns immediately on GPUI main thread with a live `TermBlockView` showing `Connecting to <target>…`, connects via `cx.background_executor()`, attaches `PaneIo` live on success, or renders an in-pane error card with 1-click **`Retry`** button on failure (never falls back to dead `PlaceholderView`, eliminates the 120 s TOFU/2FA main-thread deadlock).
   - Deferred `META_STARTUP_SNIPPET` delivery (fires after first output chunk or 600 ms fallback).
   - Broadcast-safe `⌘V` paste (`paste_text`/`confirm_paste` routes through `write_user_input`), `serial_local_echo` support, and non-overlapping Broadcast pill vs `Cmd+F` search bar.
   - `zenterm-sh` documents `--system-ssh` in `SSH.help`.
3. **`files#FIL-007` (`zenterm-files-model`, `zenterm-files-view`, `zenterm-side-widgets`)**:
   - `ConnVfsFactory::with_auto_connect` lazy SSH auto-connect hook so SFTP works seamlessly on unconnected Vault hosts.
   - Async background `DualPaneModel` directory refresh & transfer dispatch + `.overflow_y_scroll()` on both panes + live `TransferEngine` polling in `FilesView::tick` with automatic destination-pane refresh upon transfer completion.
   - Interactive Left/Right endpoint picker (`Local` + connected/Vault SSH hosts for `Remote ↔ Remote`) and drag-and-drop between panes.
   - `SysinfoView` remote Disk / Network RX·TX / Load Avg cards + `ProcessesView` `Host · <label>` remote badge header.
4. **`chrome#CHR-016` (`zenterm-hosts-view`, `zenterm-window-shell`)**:
   - Complete interactive `HostsView` CRUD UI (all themed via `DesignTokens`, zero hard-coded colors, `.overflow_y_scroll()` everywhere, no `.take(12)` truncation): Host Editor Drawer (Create/Edit/Delete/Favorite/Protocol/Group/Identity/Jump/Serial Port picker), `+ Group`, `+ Tunnel` + 1 s live TX/RX poll, `+ Snippet` + `{{var}}` inputs + Multi-Host checkboxes, `+ Identity` + Ed25519 Keygen + copy public key, `.ztvault` Export/Import controls + `Copy ~/.ssh/config`, Templates naming + Delete + `refresh()`, and live Search bar.
   - Alias-preserving `~/.ssh/config` `Connect` (`ssh://<alias>`).
   - `WindowShell`: `⌘V` paste + `⌘A`/clear in `⇧⌘K` Palette and `AuthModalState`, `session_logging` → `term:log_path` (`0600`), `SetBroadcastActiveTab` + `ToggleBroadcastPane` per-pane toggle.
5. **`top#MST-017` (`app/zenterm-desktop`, `Cargo.toml`, `docs/COMMUNITY_TESTING.md`)**:
   - Workspace `1.6.1`.
   - `ConnManager`: MITM `HostKeyMismatch` → Red-Alert modal dispatch (strict fail-closed), interactive `PasswordPrompt` / `PassphrasePrompt` wiring, dead-connection eviction before reconnect, lazy SFTP auto-connect wiring.
   - `zt.rs`: fix `zt ssh` native key (`"native": true || "transport": "native"` while preserving legacy tests), implement `zt tunnel start/stop <id>`, fix `zt broadcast on` all-panes default.
   - Real headless GPUI E2E tests proving non-deadlocking async TOFU accept, MITM Red-Alert fail-closed, interactive Password auth, Dual-Pane SFTP auto-connect + transfer + refresh, `HostsView` full CRUD + keygen, and `zt ssh/tunnel/broadcast`.
   - Full non-regression (`v1.1`–`v1.6.0`), security audits (`cargo-deny`, `cargo-audit`, `unsafe_audit`, `secret_scan`), isolated release build (`ZT_RELEASE_OUT=target/release-bundle-1.6.1`), codesign verify, Linux `cargo-zigbuild` check, and `zt_validate_stack`.

---

## 4. Security Non-Regression Invariants
- `#![forbid(unsafe_code)]` across all non-FFI crates.
- Zero plaintext secrets in SQLite, TOML, logs, or `Debug` output.
- Strict fail-closed MITM (`HostKeyMismatch` displays Red-Alert warning with ZERO 1-click accept bypass).
- Zero automatic output-triggered password injection (`DEC-13`).
- SSH agent forwarding OFF by default (`DEC-12`).
- Permanent red `CLEARTEXT · TELNET` warning badge (`DEC-14`).
- `/Applications/Zenterm.app` untouched during isolated `v1.6.1` release builds.
