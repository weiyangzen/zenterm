# Zenterm v1.5.0–v3.0.0 — Full Termius Replacement Specification (`C-ZT-TERMIUS-SPEC`)

> **Status**: Normative specification (`C-ZT-TERMIUS-SPEC`) addressing GitHub Issue [#2 (`fully replace termius.`)](https://github.com/weiyangzen/zenterm/issues/2) and implementing operator-locked decisions `DEC-09..DEC-16` (`2026-12-09`).
> **1:1 Learn Basis**: [`blueprints/learn/termius/termius_1to1_dossier.md`](learn/termius/termius_1to1_dossier.md), [`source_manifest.tsv`](learn/termius/source_manifest.tsv), [`gap_diff_matrix.tsv`](learn/termius/gap_diff_matrix.tsv) (`LRN-007`).
> **Scope & Phasing**:
> - **Phase 1 — `v1.5.0` (P0 Desktop Core Replacement)**: `PLT-014`, `PLT-015`, `TRM-012`, `CHR-014`, `FIL-005`, `MST-014` — Production `russh` SSH wiring, Mobile/Team-ready encrypted Vault, Hosts/Groups/Identities/Known-Hosts UI, 2FA/TOFU/MITM modals, Jump Hosts & Proxies, Visual Port Forwarding (`-L`/`-R`/`-D`), Dual-Pane Streaming SFTP + Queue + `chmod`, `⌘K` Quick Connect, Auto-Reconnect & Session Logging.
> - **Phase 2 — `v1.6.0` (P1 Channels, Bulk Ops & Remote Stats)**: `PLT-016`, `TRM-013`, `CHR-015`, `FIL-006`, `MST-015` — Serial / Telnet / Mosh channels, Snippets + `{{var}}` + Multi-Host Parallel Runner, Broadcast Input, Host Group → Bento Grid + Workspace Templates, Remote Live Server Stats (`Sysinfo` + `Processes`).
> - **Phase 3 — `v2.0.0` (P2 Cloud/Container/Windows)**: AWS EC2 & DigitalOcean read-only inventory sync, Docker/K8s/Tailscale channels, Windows desktop + WSL2 VFS (`MST-016`).
> - **Phase 4 — `v3.0.0` (P3 Mobile & E2EE Team Vaults)**: Native iOS/Android apps sharing the pure-Rust `zenterm-conn`/`zenterm-vault`/`zenterm-vt` core via UniFFI + self-hostable zero-knowledge E2EE Team Vault sync & RBAC (`MST-016`).

---

## 1. Non-Negotiable Security & Architectural Invariants

1. **Zero Regression of Zenterm Moats (`DEC-02`, `DEC-04`, `DEC-05`)**:
   - `#![forbid(unsafe_code)]` across all new crates (`zenterm-vault`, `zenterm-hosts-view`, etc.).
   - Zero localhost TCP control listeners (`0600` UDS + `PEERCRED` only; note `-L`/`-D` SSH port-forward listeners bind `127.0.0.1` by default and ONLY on explicit user-started tunnel rules, never exposing Zenterm RPC).
   - Cold-start budget (`<= 300 ms` stack floor), idle RSS, 120 Hz GPUI rendering, Hot-CWD zero-focus-steal `files`, and Threat Model T-02..T-15 remain 100% intact.
2. **Strict SSH Host-Key & Jump-Host Hygiene**:
   - Every hop in a `ProxyJump` Host Chain independently verifies its host key against `known_hosts`.
   - `HostKeyVerdict::Mismatch` and `HostKeyVerdict::Revoked` ALWAYS fail closed before any credential is transmitted; the MITM modal MUST NOT offer a 1-click "accept anyway" bypass.
   - SSH Agent Forwarding defaults `false` globally and per host/group; Telnet sessions MUST display a permanent red cleartext badge and warning on connect.
3. **Zero Plaintext Secrets in Vault / SQLite / Logs / Config**:
   - Passwords, key passphrases, and private key blobs live exclusively in OS Keychain (`zenterm-secrets`) or inside the AEAD-encrypted payload of a BYO `.ztvault` bundle (Argon2id + AES-256-GCM envelope encryption). SQLite and `settings.toml` hold opaque secret references only.
   - Explicit user-triggered credential/snippet fill (`DEC-13`) NEVER runs automatically on terminal output regex matches; it requires a direct user click or shortcut and passes through T-05 bracketed-paste / NUL hygiene.
4. **Anti-Cartesian Isolation (`leaf ↛ leaf`, `platform ↛ leaf`)**:
   - `zenterm-vault` lives in `platform/crates/` with ZERO GPUI dependency so desktop (`chrome`, `term`, `files`, `app`) AND future mobile FFI (`v3.0.0`) share one pure-Rust core.
   - New UI views (`zenterm-hosts-view`) live inside `targets/chrome/crates/` and communicate with `term` / `files` strictly through `zenterm-view-api` (`HostRequest`, `BlockCommand`, `ConnectionRef`).
5. **Mobile & Team Forward Compatibility (`DEC-16`)**:
   - Every Vault entity (`Host`, `HostGroup`, `Identity`, `SshKeyMeta`, `PortForwardRule`, `Snippet`, `WorkspaceTemplate`, `KnownHostEntry`) carries:
     - `id: Uuid` (UUIDv7), `vault_id: Uuid` (Personal default; Team vaults later), `updated_ms: i64`, `rev: u64`, `deleted_ms: Option<i64>` (CRDT tombstone for conflict-free LWW merge).
     - Envelope encryption: per-vault random 256-bit DEK wrapped by master passphrase / KEK (Personal BYO today; X25519 per-member wrapping for Team RBAC in `v3.0.0`).

---

## 2. Phase 1 — `v1.5.0` Normative Requirements (P0 Desktop Replacement)

### 2.1 `plt#PLT-014` — Mobile/Team-Ready `zenterm-vault` & `zenterm-view-api` Contracts

1. **New Crate `platform/crates/zenterm-vault/` (`#![forbid(unsafe_code)]`, zero GPUI)**:
   - Schema & SQLite migration `SCHEMA_VERSION = 2` in `zenterm-store` (additive tables only; v1 workspace/tab/layout/block/job tables untouched and downgrade-safe):
     - `vaults` (`id`, `name`, `kind` [`personal`|`team`], `sync_path`, `updated_ms`, `rev`, `deleted_ms`)
     - `host_groups` (`id`, `vault_id`, `parent_id`, `name`, `defaults_json`, `sort_order`, `updated_ms`, `rev`, `deleted_ms`)
     - `hosts` (`id`, `vault_id`, `group_id`, `label`, `protocol` [`ssh`|`serial`|`telnet`|`mosh`], `hostname`, `port`, `username`, `identity_id`, `jump_host_id`, `proxy_json`, `options_json` [keepalive, timeout, auto_reconnect, agent_forwarding, theme, startup_snippet_id, use_system_ssh, proxy_command, env_json, protocol_params], `tags_json`, `favorite`, `last_connected_ms`, `updated_ms`, `rev`, `deleted_ms`)
     - `identities` (`id`, `vault_id`, `label`, `username`, `auth_kind` [`password`|`key_file`|`key_keychain`|`agent`|`cert`], `secret_ref`, `key_path`, `cert_path`, `updated_ms`, `rev`, `deleted_ms`)
     - `port_forwards` (`id`, `vault_id`, `host_id`, `label`, `kind` [`local`|`remote`|`dynamic`], `bind_host`, `bind_port`, `target_host`, `target_port`, `auto_start`, `updated_ms`, `rev`, `deleted_ms`)
     - `snippets` (`id`, `vault_id`, `folder`, `label`, `body`, `variables_json`, `updated_ms`, `rev`, `deleted_ms`)
     - `workspace_templates` (`id`, `vault_id`, `label`, `layout_json`, `panes_json`, `updated_ms`, `rev`, `deleted_ms`)
   - **Group Inheritance Resolver** (`resolve_host(&VaultSnapshot, host_id) -> EffectiveHost`): walks parent `host_groups` chain with cycle detection; child fields override parent defaults (`username`, `identity_id`, `jump_host_id`, `proxy`, `port`, `keepalive`, `theme`, `startup_snippet_id`, `agent_forwarding`).
   - **BYO Encrypted Vault Bundle (`.ztvault`)**:
     - `export_vault(snapshot, passphrase, include_secrets_from: &dyn SecretStore) -> Vec<u8>` (Argon2id KDF → 256-bit KEK → wraps random 256-bit DEK → AES-256-GCM AEAD over canonical JSON with schema version + header AAD).
     - `import_and_merge_vault(bytes, passphrase, target_store, target_secrets) -> MergeReport`: authenticates AAD, merges entities via LWW `(updated_ms, rev)` + tombstone rules without clobbering newer local edits.
2. **`platform/crates/zenterm-view-api/`**:
   - Extend `ConnectionRef` with `Serial { port: String, baud: u32 }`, `Telnet { host: String, port: u16 }`, `Mosh { user: Option<String>, host: String, port: Option<u16> }` (serde-compatible with existing `Local`/`Ssh`/`Wsl`).
   - Add `view_kind::{HOSTS, TUNNELS, SNIPPETS}`.
   - Add `HostRequest::{ConnectHost { host_id, placement }, QuickConnect { uri, placement }, OpenDualSftp { left, right }, SetBroadcast { tab_id, blocks }, SaveWorkspaceTemplate { name }, OpenWorkspaceTemplate { template_id }}`.
   - Add `InteractiveChallenge::{HostKeyTofu { host, port, algo, fingerprint_sha256 }, HostKeyMismatch { host, port, expected, presented }, Password { prompt, host }, Passphrase { key_path }, KeyboardInteractive { name, instructions, prompts }}` for UI-agnostic auth dialogs.

### 2.2 `plt#PLT-015` — Full `zenterm-conn` SSH/Jump/Proxy/Tunnels & `zenterm-fs` Streaming SFTP

1. **`platform/crates/zenterm-conn/`**:
   - **Full `~/.ssh/config` Discovery & Export** (`ssh_config.rs`):
     - Recursive `Include` support (glob expansion, canonical-path cycle guard, max depth 8).
     - Parse `ProxyJump`, `ProxyCommand`, `LocalForward`, `RemoteForward`, `DynamicForward`, `ForwardAgent`, `ServerAliveInterval`, `CertificateFile`, `IdentitiesOnly`.
     - Add `discover_ssh_config_hosts(path) -> Vec<DiscoveredHost>` (lists concrete non-wildcard `Host` aliases for live read-only display in Hosts UI) and `export_hosts_to_ssh_config(hosts) -> String` (emits clean `# Managed by Zenterm` include file).
   - **Extended Auth (`session.rs`)**:
     - Add `Auth::KeyboardInteractive(Arc<dyn InteractiveAuthPrompt>)` via `russh` `authenticate_keyboard_interactive_start` / `authenticate_keyboard_interactive_respond`.
     - Add `Auth::Certificate { key_path, cert_path, passphrase }` and pass through OpenSSH agent FIDO2/SK keys (`sk-ssh-ed25519@openssh.com`, `sk-ecdsa-sha2-nistp256@openssh.com`).
     - Multi-method auth chain (`AuthChain`: Agent → KeyFile(s) → KeyboardInteractive → Password, stopping on first success or user cancel).
   - **Multi-Hop Jump Hosts & Proxies**:
     - `SshConnection::connect_chain(hops: &[SshHop], opts, prompt)`: connects hop 0 over TCP (or HTTP CONNECT / SOCKS5 proxy), opens `channel_open_direct_tcpip` to hop 1, runs `russh::client::connect_stream` over the tunnel stream, verifying `known_hosts` at EVERY hop (max chain depth 8, cycle guard).
     - `ProxySpec::{Http { host, port, auth }, Socks5 { host, port, auth }, ProxyCommand(String)}` (for `ProxyCommand`, supports explicit system OpenSSH fallback mode per `DEC-12`).
   - **Port Forwarding Manager (`tunnel.rs`)**:
     - `TunnelManager` over `Arc<SshConnection>`:
       - Local (`-L`): binds TCP listener (default `127.0.0.1`), pipes each accepted socket to `channel_open_direct_tcpip`.
       - Remote (`-R`): calls `tcpip_forward` + handles `server_channel_open_forwarded_tcpip` to dial local target.
       - Dynamic (`-D`): lightweight RFC 1928 SOCKS5 server (no-auth local bind) piping `CONNECT` requests to `channel_open_direct_tcpip`.
     - Tracks `TunnelStatus { state, active_conns, bytes_tx, bytes_rx, last_error }` with clean cancellation on stop or SSH disconnect.
   - **Reconnect Policy (`reconnect.rs`)**: bounded exponential backoff (`1s → 2s → 4s → 8s → 15s`, jittered) + explicit `reconnect_now()` trigger.
2. **`platform/crates/zenterm-fs/`**:
   - Add `fn chmod(&self, path: &str, mode: u32) -> Result<(), FsError>` to `Vfs` (implemented on `LocalVfs` and `SftpVfs`, enforcing path containment & no-symlink-escape).
   - Add `transfer.rs` (`TransferEngine` + `TransferQueue`):
     - Chunked streaming transfer (`64 KiB` buffers, zero whole-file RAM buffering) supporting `Local → Sftp`, `Sftp → Local`, and **`Sftp A → Sftp B` (Remote ↔ Remote)**.
     - Recursive directory traversal (symlink-safe, depth-capped, conflict policy `Overwrite | Skip | Rename`).
     - Live `TransferProgress { id, src, dst, bytes_done, bytes_total, rate_bps, state }` + `pause`, `resume`, `cancel`, `retry`.
3. **`platform/crates/zenterm-srv/`**:
   - Host `Vault` CRUD + BYO `.ztvault` export/import + `ConnManager` status + `TunnelManager` RPC methods over `0600` UDS.

### 2.3 `term#TRM-012` — Production SSH `RemoteSession`, Reconnect, Logging & `zt` SSH/Tunnel CLI

- Wire `ProcessBackend<RemoteSession>` in `TermViewFactory` for `ConnectionRef::Ssh` (keeping local `DurableJobs` path untouched).
- Add non-intrusive top status banner inside `TermBlockView` on SSH disconnect (`Disconnected · Reconnecting in Ns…` with **Reconnect now** button) and auto-reattach on recovery.
- Run configured Host **Startup Snippet** once session is ready (opt-in per host, T-05 sanitized).
- Add explicit user-triggered **Fill Credential / Run Snippet** action (`BlockCommand::FillSnippet`, never triggered automatically by terminal output).
- Add opt-in **Session Output Logging** (`TermLogWriter` writing timestamped raw/stripped transcript to `0600` log file, never logging passwords).
- Upgrade `zenterm-sh`: `zt ssh <host-or-alias>` opens a native `zenterm-conn` session (instead of spawning raw `/usr/bin/ssh`), plus `zt hosts list|connect`, `zt tunnel list|start|stop`.

### 2.4 `chrome#CHR-014` — Hosts/Vault/Keychain/Tunnels UI, `⌘K` Quick Connect & Interactive Auth/TOFU Modals

- New crate `targets/chrome/crates/zenterm-hosts-view/` (`#![forbid(unsafe_code)]`):
  - **Hosts View**: collapsible left tree of nested Groups (with inheritance badges), Tags & Favorites filter chips, searchable Host grid/list cards (showing protocol badge, user@host:port, group, quick **Connect** / **SFTP** / **Edit** actions), live read-only **`~/.ssh/config` section** with 1-click **Import to Vault** and **Export Vault → `~/.ssh/config`** actions.
  - **Host Editor Drawer**: Label, Group, Tags, Protocol, Hostname, Port, Identity selector, Jump Host selector, Proxy / `ProxyCommand` / System OpenSSH fallback toggle, Keepalive / Auto-reconnect / Agent Forwarding (default OFF) / Startup Snippet / Env overrides.
  - **Identities & Known Hosts Sub-tabs**: create/import/delete Identities (secrets routed to `zenterm-secrets`), generate Ed25519/RSA keypairs, inspect/remove `known_hosts` fingerprints, and **BYO Encrypted Vault Sync** panel (Export `.ztvault` / Import & Merge `.ztvault` / Set sync folder path).
  - **Tunnels (Port Forwarding) View**: visual cards for `-L` / `-R` / `-D` rules with 1-click Start/Stop, Auto-start toggle, live active connections & throughput indicator.
- **`zenterm-window-shell` upgrades**:
  - Widget Rail adds **Hosts** & **Tunnels** icons (preserving slim 40 px collapsible rail and terminal-first canvas per `DEC-09`).
  - **`⌘K` Command Palette & Quick Connect**: global fuzzy switcher across Hosts, `ssh://user@host:port` instant connect, Tunnels, Snippets, Workspace Templates, and shell actions (verified collision-free in chrome key grammar!).
  - **Layer-1 `[+]` Menu**: pick **Open Local Folder…** OR **Connect SSH Host / Quick Connect…** (opening an SSH workspace in Layer 1 or tab in Layer 2).
  - **Interactive Auth / TOFU / MITM Modal**: handles `InteractiveChallenge` (red-alert MITM mismatch screen with zero accidental-continue button; SHA-256 TOFU accept/reject; masked Password/Passphrase/2FA OTP prompt).

### 2.5 `files#FIL-005` — Dual-Pane SFTP, Transfer Queue & `chmod` UI

- Preserve `⌘E` Hot-CWD `● Following <term>` single-pane default (`DEC-05`, `DEC-10`).
- Add **1-click Dual-Pane toggle** in `zenterm-files-view` header: splits into Left (`Local` or `Remote A`) and Right (`Remote B` or `Local`) with independent connection/path selectors, drag-and-drop & `Copy →` / `← Copy` transfer actions.
- Add collapsible bottom **Transfer Queue** strip showing live progress bar, transfer rate, Pause/Resume, Cancel, Retry, and conflict resolution (`Overwrite` / `Skip` / `Rename`).
- Add right-click **Permissions (`chmod`) modal** with `Owner / Group / Other × R / W / X` toggles + octal input (`755`, `644`).

### 2.6 `top#MST-014` — `v1.5.0` Production Desktop Assembly & Loopback E2E Gate

- Wire production `ConnManager` (shared Tokio runtime + `SshConnection` registry + `TunnelManager` + `TransferEngine` + `ConnVfsFactory::register_ssh` + `InteractiveChallenge` UI bridge) in `app/zenterm-desktop/`.
- Register `HostsViewFactory` (`view = "hosts"`) and `TunnelsViewFactory` (`view = "tunnels"`).
- Headless loopback E2E gate (`verify/gates/gate_mst_v15_assembly.sh`) proving: multi-hop SSH jump host, 2FA keyboard-interactive challenge, MITM rejection & TOFU accept, `-L`/`-R`/`-D` port forwarding live TCP round-trip, Dual-Pane `Local↔Remote` & `Remote↔Remote` streaming SFTP + `chmod`, BYO `.ztvault` encrypt/merge round-trip, `~/.ssh/config` `Include` discovery + export, plus full `v1.1`–`v1.4.2` non-regression, `cargo-deny`/`cargo-audit`/`unsafe_audit`/`secret_scan`, codesign, and Linux compile check.

---

## 3. Phase 2 — `v1.6.0` Normative Requirements (P1 Channels, Bulk Ops & Remote Stats)

### 3.1 `plt#PLT-016` — Multi-Protocol Adapters, Parallel Runner & Remote Telemetry

- **Serial Port (`zenterm-conn/src/serial.rs`)**: pure-Rust `serialport` discovery + blocking `Read`/`Write` adapter supporting baud rates (`9600`..`921600`), data bits (`5`–`8`), parity (`None`/`Odd`/`Even`), stop bits (`1`/`2`), flow control (`None`/`Hardware`/`Software`), DTR/RTS control, and local echo.
- **Telnet (`zenterm-conn/src/telnet.rs`)**: pure-Rust RFC 854 state machine (IAC negotiation, `NAWS` window-size, `TTYPE`, `SGA`, `ECHO`), unconditionally flagged `cleartext = true`.
- **Mosh (`zenterm-conn/src/mosh.rs`)**: clean argv-only launcher wrapping local `mosh-client` (zero shell interpolation, option-injection validation matching `zenterm-conn`), reporting actionable install hint when absent.
- **Parallel Snippet Runner (`zenterm-conn/src/batch.rs`)**: bounded-concurrency (`max_parallel`, default 8) `SshConnection::exec` fan-out across selected Host IDs returning per-host `(host_id, exit_code, stdout, stderr, duration_ms)` with per-stream cap & timeout.
- **Remote Telemetry Probe (`zenterm-conn/src/stats.rs`)**: throttled (`>= 2 s`), read-only SSH `exec` probe reading `/proc/stat`, `/proc/meminfo`, `/proc/net/dev`, `df -P`, and `ps` on Linux/macOS targets without installing any remote agent.

### 3.2 `term#TRM-013` — Serial / Telnet / Mosh Panes, Broadcast Input & `zt template`

- Wire Serial, Telnet (with permanent red `CLEARTEXT · TELNET` warning badge in pane header), and Mosh backends into `TermViewFactory`.
- Implement **Broadcast Input**: `TermBlockView` forwards typed keystrokes/IME commits to `HostRequest::BroadcastBytes` when pane participates in an active broadcast group, rendering a high-contrast amber/coral border + header badge (`BROADCAST · N panes`) to prevent accidental production mistakes.
- Add `zt template list|save|run <name>` and `zt broadcast on|off` CLI verbs in `zenterm-sh`.

### 3.3 `chrome#CHR-015` — Snippets, Multi-Host Report, Broadcast UI & Workspace Templates

- **Snippets View** (`view = "snippets"`): foldered library, `{{var}}` syntax highlighter & runtime variable fill dialog, 1-click **Insert** / **Run in Active Pane** / **Run on Multiple Hosts** (opens structured multi-host output report drawer with exit-status pills and diff/export).
- **Host Group → Bento Grid**: right-clicking any Host Group offers **"Open Group in Bento Grid"** (spawns all group hosts in an optimal symmetric Bento grid in one frame via `HostRequest::OpenGrid`).
- **Workspace Templates UI**: save current Tab (layout + host/local bindings + cwds + startup snippets) as a reusable template; launch from Hosts panel or `⌘K`.
- **Broadcast Toolbar**: 1-click toggle in tab header / `⌘K` to select participating panes + instant `Esc` or toggle-off exit.

### 3.4 `files#FIL-006` — Remote Live Server Stats (`SysinfoView` + `ProcessesView`)

- Extend `SysinfoView` and `ProcessesView` (`zenterm-side-widgets`) to subscribe to `HotCwdBus`: when the focused terminal is `ConnectionRef::Ssh`, switch seamlessly to the remote host's `RemoteTelemetryProbe` (showing remote host badge + CPU/RAM/Disk/Network sparklines and remote process table, read-only unless user explicitly confirms signal).

### 3.5 `top#MST-015` — `v1.6.0` Assembly & Full Desktop Parity Gate

- Assemble all P1 channels, Snippets, Multi-Host Runner, Broadcast Input, Workspace Templates, and Remote Stats in `app/zenterm-desktop`, update `docs/COMMUNITY_TESTING.md`, and pass `verify/gates/gate_mst_v16_assembly.sh` (loopback PTY serial-pair + mock telnet + multi-host parallel runner + broadcast E2E + remote stats + full non-regression + release build).

---

## 4. Phase 3 & Phase 4 — `v2.0.0` & `v3.0.0` Long-Term Roadmap (`top#MST-016`, `DEC-14`, `DEC-16`)

1. **`v2.0.0` (P2 — Cloud, Containers & Windows Desktop)**:
   - Read-only AWS EC2/Lightsail & DigitalOcean dynamic host inventory sync into Vault Groups (API credentials in OS Keychain).
   - Docker (`docker exec`), Kubernetes (`kubectl exec` pod/container picker), and Tailscale mesh node discovery channels.
   - Windows native GPUI/DX12 + ConPTY release + WSL2 VFS (`\\wsl$\<distro>`).
2. **`v3.0.0` (P3 — Mobile iOS/Android & Self-Hostable E2EE Team Vaults)**:
   - **`zenterm-mobile-ffi` (UniFFI)**: expose UI-free `zenterm-conn`, `zenterm-vault`, `zenterm-vt`, `zenterm-fs` directly to native SwiftUI (iOS) and Kotlin/Jetpack Compose (Android) apps with Face ID / Touch ID biometric unlock and Mosh roaming.
   - **`zenterm-sync-srv` (Self-Hostable E2EE Team Vault Server)**: zero-knowledge encrypted blob & delta relay supporting Team Vault RBAC (`owner`/`editor`/`viewer`), X25519 per-member DEK wrapping, instant access revocation via DEK rotation, audit log export, and optional OIDC/SAML SSO — while personal local-first / BYO sync remains permanently free with zero required account.
