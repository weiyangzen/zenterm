# Termius 1:1 Learn Dossier (`LRN-007`, Depth: `what` / `how` / `why`)

> **Governance**: `learn-cron-builder` (`canon` + `understand` mode), responding to GitHub Issue [#2 (`fully replace termius.`)](https://github.com/weiyangzen/zenterm/issues/2).
> **Frozen Sources**: [`source_manifest.tsv`](source_manifest.tsv) (`T-SRC-01..T-SRC-10`, retrieved `2026-12-09`) and 1:1 traceability [`gap_diff_matrix.tsv`](gap_diff_matrix.tsv) (34 rows, 100% mapped).
> **Operator Rulings**: All 8 architectural Differences (`DIFF-01..DIFF-08`) were interactively reviewed and locked by the operator on `2026-12-09` as `DEC-09..DEC-16` in [`blueprints/OPEN_DECISIONS.md`](../../OPEN_DECISIONS.md).

---

## 1. What — Complete 1:1 Decomposition of Termius vs Zenterm `v1.4.2`

Termius is a cross-platform Electron-based SSH client and infrastructure access manager organized around six core pillars:

1. **Channels & Protocols (`T-SRC-01`)**: SSH2 (multiplexed PTY + exec + SFTP + tunnels), Mosh (roaming UDP shell), Serial (RS-232 / USB-TTL with baud rate, data bits, parity, stop bits, flow control), Telnet, Local Terminal, and Windows WSL/PowerShell.
2. **Auth, Keychain & Security (`T-SRC-02`)**: Centralized Keychain with reusable **Identities** (username + password/key shared across hosts/groups), RSA/Ed25519/ECDSA/PPK keys, SSH certificates, FIDO2/U2F hardware keys (`sk-ssh-ed25519` / SSH ID), interactive **keyboard-interactive** 2FA/OTP/PAM prompts, per-host Agent Forwarding, and an encrypted Known Hosts database with TOFU/MITM verification.
3. **Hosts, Groups, Tags & Vaults (`T-SRC-03`, `T-SRC-07`)**: Hierarchical nested **Groups** whose settings (Identity, jump host, proxy, port, keepalive, theme, startup snippet) inherit down to member Hosts; Tags, Favorites, Recents; Personal & Team Vaults; Quick Connect bar & Command Palette (`⌘K`); `~/.ssh/config` import; Workspaces with Focus/Split modes and reusable **Workspace Templates**.
4. **Networking & Tunneling (`T-SRC-04`)**: Multi-hop **Host Chains** (`ProxyJump`), HTTP/SOCKS5 proxies, `ProxyCommand`, and visual **Port Forwarding** rules (`-L` Local, `-R` Remote, `-D` Dynamic SOCKS5) with 1-click start/stop and host auto-start.
5. **SFTP & File Transfers (`T-SRC-05`)**: Graphical **Dual-Pane SFTP** (`Local ↔ Remote` and `Remote ↔ Remote`), drag-and-drop recursive directory upload/download, live **Transfer Queue** (progress, speed, pause/resume/retry), remote editing, and graphical `chmod` permission editor.
6. **Productivity, Sync, Cloud & Mobile (`T-SRC-06`, `T-SRC-08`)**: Variable-templated **Snippets** (`{{var}}`), Host startup snippets, **Multi-Host Parallel Snippet Runner**, **Broadcast Input**, session logging, live remote server stats, terminal autocomplete + password autofill + Termius AI, AWS EC2 / DigitalOcean dynamic inventory sync, E2EE Cloud Sync, Team Vault RBAC/Audit, and iOS/Android mobile apps.

### Zenterm `v1.4.2` (`a9d6e16`) Ground-Truth Codebase Audit (`T-SRC-09`)

A direct line-level audit reveals a striking asymmetry: **Zenterm already built hardened pure-Rust SSH/SFTP library foundations, yet almost none of it is wired into the production desktop UI.**

- **Built in library crates, unwired in production**:
  - `platform/crates/zenterm-conn/src/session.rs` (`SshConnection` over `russh 0.66.0`, `Auth::{Password, KeyFile, Agent}`, `open_shell`, `exec`, `sftp`) and `known_hosts.rs` (strict SHA-256 + `@revoked` + hashed hosts + TOFU append) are exercised only by `app/zenterm-desktop/src/probe/hotcwd.rs` and closure tests.
  - `targets/term/crates/zenterm-pty/src/remote.rs` (`RemoteSession`) is never instantiated by `app/zenterm-desktop/src/app.rs`.
  - `targets/files/crates/zenterm-files-model/src/vfs.rs` (`ConnVfsFactory::register_ssh`) is never called by `files_factory()` in `app/zenterm-desktop/src/app.rs:40-45`.
  - `app/zenterm-desktop/src/zt.rs:45-56` (`zt ssh`) shells out to `/usr/bin/ssh` in a local PTY instead of opening a multiplexed `SshConnection`.
  - `targets/chrome/crates/zenterm-window-shell/src/view/mod.rs:745-815` (`TabBarEvent::OpenFolder`) only opens a local OS directory picker.
- **Missing in libraries as well**:
  - `zenterm-store/src/schema.rs` has 6 tables (`app_window`, `workspaces`, `tabs`, `layouts`, `blocks`, `jobs`) and zero tables for Hosts, Groups, Identities, Snippets, Port Forwards, Workspace Templates, or Vault sync metadata.
  - `zenterm-conn` lacks `KeyboardInteractive` (2FA/OTP), SSH certs/FIDO2, `ProxyJump` multi-hop, HTTP/SOCKS5/`ProxyCommand`, Port Forwarding (`-L`/`-R`/`-D` — though `russh 0.66.0` already exposes `channel_open_direct_tcpip` and `tcpip_forward`!), auto-reconnect, and full `ssh_config` (`Include`, `ProxyJump`, `*Forward`).
  - `zenterm-fs/src/types.rs` (`Vfs`) lacks streaming upload/download, recursive transfer engine, transfer queue, and `chmod`.
  - Zero Serial, Telnet, Mosh, Snippets, Broadcast Input, Session Logging, or Remote Sysinfo/Processes sampling.

---

## 2. How — Zenterm Advantages to Protect (`ADVANTAGE`) vs Objective Gaps (`GAP-01..10`)

### Four Zenterm Moats That MUST NOT Regress
1. **Pure-Rust GPUI Native Speed (`TRM-F34`)**: `~45 MB` idle RSS, `<= 4 ms` key-to-render, 120 Hz Metal/Vulkan vs Termius Electron `300–600 MB` RAM and sluggish large-output scrolling.
2. **Agentic Coding & Local Workflow Craft (`TRM-F01`, `TRM-F34`)**: `zenterm-jobd` crash recovery, automatic `claude`/`codex`/`omp`/`opencode`/`zenpi` session resume, `git worktree` Layer-2 tabs, Bento snap-grid + `zt` agentic layout CRUD, macOS Nerd Font PUA fallback, and context-aware bracketed paste.
3. **Hot-CWD Linked Files & Zero-JS Native Preview (`TRM-F23`)**: Instant zero-focus-steal directory tracking across local & SSH plus pure-Rust `tree-sitter` / Markdown preview.
4. **Security-by-Design & Zero Forced Paywall (`TRM-F15`, `TRM-F34`)**: `#![forbid(unsafe_code)]`, zero localhost TCP (`0600` UDS + `PEERCRED`), strict VT sanitizer (T-02..T-15), local-first zero-account freedom (Apache-2.0) vs Termius's `$10–$30/mo` subscription wall.

### Ten Objective Gaps (`GAP-01..GAP-10`)
- **P0 (`v1.5.0`)**:
  - `GAP-01`: Production `ConnManager` wiring (`zenterm-conn` + `RemoteSession` + `ConnVfsFactory::register_ssh`).
  - `GAP-02`: Hosts / Nested Groups (inheritance) / Tags / Favorites / Quick Connect (`⌘K`) + full `~/.ssh/config` (`Include`/`ProxyJump`/`*Forward`) live discovery & export.
  - `GAP-03`: Identities & Keychain UI, `KeyboardInteractive` 2FA/OTP, SSH certs & FIDO2/SK agent support, interactive TOFU/MITM modal, and Known Hosts UI.
  - `GAP-04`: Multi-hop Jump Hosts (`ProxyJump` / Host Chains via `russh` `direct-tcpip`), HTTP/SOCKS5 proxies, and optional OpenSSH `ProxyCommand` fallback.
  - `GAP-05`: Visual Port Forwarding manager (`-L`, `-R`, `-D` SOCKS5) with persistence, 1-click toggle, auto-start, and live connection/byte counters.
  - `GAP-06`: Production SFTP engine (chunked streaming upload/download, recursive directories, Remote↔Remote transfers, Transfer Queue with pause/cancel/retry, `chmod` permissions UI).
  - `GAP-09 (Part 1)`: SSH auto-reconnect + opt-in session output logging.
- **P1 (`v1.6.0`)**:
  - `GAP-07`: Snippets library (`{{var}}` prompts, Host startup snippet) + Multi-Host Parallel Runner with structured output report.
  - `GAP-08`: Broadcast Input across selected panes/hosts with unmistakable anti-accident border & header pill.
  - `GAP-09 (Part 2)`: Remote Live Server Stats (`SysinfoView` + `ProcessesView` over throttled read-only SSH `exec`).
  - `GAP-10`: Multi-protocol channels — pure-Rust Serial (RS-232/USB-TTL), Telnet (explicit red cleartext badge), and Mosh (`mosh-client` wrapper).

---

## 3. Why — Eight Locked Product & Architecture Differences (`DEC-09..DEC-16`)

Each Difference records **what Termius does better**, **what Zenterm does better**, and the **operator-locked resolution (`2026-12-09`)**:

| Diff ID | Decision ID | Core Tension | Locked Resolution |
|---|---|---|---|
| **DIFF-01** | `DEC-09` | Vault Homepage vs Term-First Chrome | **Keep term-first main canvas + two-layer Chrome**; add **Hosts / Tunnels / Snippets** panel (Rail + full/side toggle), **`⌘K` Quick Connect**, and **Layer-1 `[+]` Local + SSH workspace picker**. |
| **DIFF-02** | `DEC-10` | Standalone Dual-Pane SFTP vs Hot-CWD Single Pane | **Keep Hot-CWD single pane as `⌘E` default**; add **1-click Dual-Pane SFTP toggle** (`Local↔Remote` & `Remote↔Remote`) + collapsible **Transfer Queue** + **`chmod` modal**. |
| **DIFF-03** | `DEC-11` | Proprietary Paid Cloud Sync vs Local-Only | **100% Local-First + BYO Encrypted Vault** (single-file AES-256-GCM `.ztvault` export/import/CRDT-merge syncable via iCloud / private Git / Syncthing / S3; private keys stay in OS Keychain; zero forced cloud account). |
| **DIFF-04** | `DEC-12` | Siloed Vault DB vs `~/.ssh/config` Ecosystem | **Hybrid Dual-Interop**: pure-Rust `russh` primary engine + live read-only discovery of `~/.ssh/config` (with `Include`) + 1-click export to `~/.ssh/config` include snippet + optional OpenSSH system fallback for exotic `ProxyCommand`. |
| **DIFF-05** | `DEC-13` | Inline Autocomplete / Silent Password Autofill / Built-in AI vs Native Zero-Latency Shell & Agentic Ecosystem | **No built-in AI chat sidebar** (`DEC-03` kept; `claude`/`codex`/`omp` remain first-class) and **no silent remote probing or silent password injection** (T-05/T-07); ship **`⌘K` palette** + **explicit user-triggered** credential/snippet fill. |
| **DIFF-06** | `DEC-14` | Full Protocol Zoo vs Cloud-SSH-Only | **P0**: SSH + Local; **P1**: pure-Rust Serial + Mosh (`mosh-client` wrapper) + Telnet (explicit red cleartext warning); **P2**: Windows WSL2 VFS + AWS/DigitalOcean inventory sync + Docker/K8s/Tailscale. |
| **DIFF-07** | `DEC-15` | Multi-Host Workspace Templates vs CLI `zt grid` | **Unify both**: right-click Host Group → **"Open Group in Bento Grid"**, save/restore **Workspace Templates** (GUI + `⌘K` + `zt template`), and **Broadcast Input** across panes. |
| **DIFF-08** | `DEC-16` | Desktop-Only vs Mobile + Team Vaults | **Include Mobile (iOS/Android) and Self-Hostable E2EE Team Vaults/RBAC in the long-term `v3.0.0` roadmap**: design `zenterm-vault` and `zenterm-conn` from `v1.5.0` as **UI-free, UniFFI-ready pure-Rust crates** with `vault_id`, UUIDv7 IDs, CRDT tombstones, and envelope encryption so mobile & team sharing plug in with zero schema rewrite. |
