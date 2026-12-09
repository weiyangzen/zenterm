# Zenterm v2.0.0–v3.0.0 Termius-Replacement Roadmap & Architecture Closure (`MST-016`)

- **Normative spec**: `blueprints/V15_TERMIUS_REPLACE_SPEC.md` §4 (`DEC-14`, `DEC-16`, GitHub Issue `#2` Phase 3 & Phase 4)
- **Prerequisite closure**: `MST-014` (`v1.5.0` Core Termius Desktop Replacement) & `MST-015` (`v1.6.0` Full Desktop Termius Parity)
- **Invariants preserved across all phases**:
  - Local-first & BYO encrypted `.ztvault` sync remain permanently free with zero mandatory cloud account (`DEC-14`).
  - Core platform crates (`zenterm-vault`, `zenterm-conn`, `zenterm-vt`, `zenterm-fs`) stay 100% UI-free (`0` GPUI/AppKit/GTK/Win32 dependencies) and `#![forbid(unsafe_code)]` (`DEC-02`, `DEC-16`).
  - Zero plaintext secrets in SQLite, TOML, logs, or sync envelopes; strict fail-closed `known_hosts` verification per hop.

---

## 1. Phase 3 — `v2.0.0` Cloud, Containers & Windows Desktop (Child Blueprint Expansion)

### 1.1 Cloud Dynamic Inventory Sync (`plt#PLT-017`, `chrome#CHR-016`)
- **Scope**: Read-only dynamic host discovery from **AWS EC2 / Lightsail** and **DigitalOcean Droplets** into dedicated managed `HostGroup`s inside `zenterm-vault`.
- **Security & Secrets**:
  - API tokens / AWS IAM access keys live strictly inside `zenterm-secrets::SecretStore` (OS Keychain); Vault stores only opaque `secret_ref` + region/tag filter metadata.
  - Default IAM policy template is strictly read-only (`ec2:DescribeInstances`, `lightsail:GetInstances`, DigitalOcean read-only token).
  - Synced hosts carry `source = "aws:ec2:<region>:<instance_id>"` / `"do:droplet:<id>"` metadata so terminated instances soft-delete via CRDT tombstones without clobbering user-created manual hosts.
- **Oracle Gate (`gate_plt_v20_cloud_sync.sh`)**: Mock HTTP/JSON provider fixtures testing pagination, tag→Vault-tag mapping, private/public IP selection, bastion jump-host inheritance, and tombstone cleanup on terminated instances.

### 1.2 Container, Kubernetes & Tailscale Mesh Channels (`plt#PLT-018`, `term#TRM-014`)
- **`ConnectionRef` additive variants**:
  - `ConnectionRef::Docker { container: String, user: Option<String>, shell: Option<String> }` (`docker exec -it` argv-only, strict container-name regex refusing leading `-` and shell metacharacters).
  - `ConnectionRef::Kube { context: Option<String>, namespace: String, pod: String, container: Option<String> }` (`kubectl exec -it` argv-only, validated namespace/pod/container identifiers).
  - `ConnectionRef::Tailscale { node: String, user: Option<String> }` (auto-discovered via local `tailscale status --json`, connects over native `russh` or Tailscale SSH without manual IP bookkeeping).
- **UI**: Filterable Container / Pod / Tailscale peer picker inside `zenterm-hosts-view` and `⇧⌘K` Command Palette; Hot-CWD + `zt` work seamlessly inside container sessions.
- **Oracle Gate (`gate_trm_v20_containers.sh`)**: Argv-injection fuzzing (leading `-`, `;`, backticks rejected fail-closed), mock `tailscale status --json` discovery, and mock container PTY attach round-trip.

### 1.3 Windows GPUI / DX12 + ConPTY + WSL2 VFS (`plt#PLT-019`, `files#FIL-007`, `top#MST-017`)
- **Rendering & PTY**: Native Windows GPUI DirectX 12 windowing, ConPTY (`portable-pty`) local terminal backend, DPAPI / Windows Credential Manager implementation of `zenterm-secrets::SecretStore`.
- **WSL2 Files & Hot-CWD**: `WslVfs` in `zenterm-fs` mapping `ConnectionRef::Wsl { distro }` to `\\wsl$\<distro>` with symlink/traversal jail enforcement and OSC 7/16162 WSL path translation.
- **Packaging**: Signed MSIX / `.exe` installer via GitHub Actions `windows-latest` runner alongside existing macOS DMG and Linux tarball.

---

## 2. Phase 4 — `v3.0.0` Mobile Native Clients & Self-Hostable E2EE Team Vaults

### 2.1 `zenterm-mobile-ffi` (UniFFI Bridge for iOS SwiftUI & Android Jetpack Compose)
- **Zero-rewrite shared Rust core (`DEC-16`)**:
  - `zenterm-vault` (UUIDv7, CRDT tombstones, Argon2id + AES-256-GCM `.ztvault` envelope, group inheritance resolver, snippet `{{var}}` renderer)
  - `zenterm-conn` (pure-Rust `russh` SSH client, multi-hop Jump Host, RFC 4256 2FA, `-L`/`-R`/`-D` tunnels, Mosh roaming support, strict `known_hosts`)
  - `zenterm-vt` (`alacritty_terminal` VT100/xterm parser + T-04/T-05 sanitizers)
  - `zenterm-fs` (streaming `SftpVfs` + `TransferEngine`)
- **Proposed UniFFI Interface (`crates/zenterm-mobile-ffi/src/zenterm.udl` / proc-macro)**:
  ```rust
  // Exposed opaque handles (Arc-backed, Send + Sync, zero GPUI types):
  // - MobileVaultHandle: open(db_path), list_hosts(), resolve_host(id), export_ztvault(), import_ztvault()
  // - MobileSecretBridge (callback interface): get/set/delete backed by iOS Keychain (Secure Enclave + Face ID / Touch ID) or Android Keystore (BiometricPrompt)
  // - MobileSshSession: connect_host(host_id, challenge_cb), open_shell(cols, rows, on_vt_frame), write_input(bytes), resize(cols, rows), start_tunnel(rule_id)
  // - MobileSftpClient: list_dir(path), download_stream(remote, local, progress_cb), upload_stream(local, remote, progress_cb), chmod(path, mode)
  ```
- **Mobile UI Clients**:
  - **iOS (`clients/ios/`)**: Native SwiftUI + Metal terminal grid renderer consuming dirty cell runs from `zenterm-vt`, custom programmer extra-key accessory bar (`Esc`, `Ctrl`, `Alt`, `Tab`, arrows, Snippets drawer), Face ID / Touch ID unlock, Background Mosh reconnect.
  - **Android (`clients/android/`)**: Native Kotlin + Jetpack Compose + Hardware Canvas/OpenGL terminal renderer consuming `zenterm-vt`, Android Keystore biometric unlock, hardware keyboard & IME support.

### 2.2 `zenterm-sync-srv` (Self-Hostable Zero-Knowledge E2EE Team Vault Server)
- **Zero-Knowledge Threat Model (`DEC-14`)**:
  - The server NEVER observes plaintext hostnames, usernames, identities, snippets, keys, or passphrases.
  - Every `Vault` (`vault_id: Uuid`, `VaultKind::Team`) carries a random 256-bit **Vault DEK**.
  - Each team member holds a device **X25519** keypair (private key locked in OS Keychain / Secure Enclave; public key signed by an org/owner trust root or verified via out-of-band SAS fingerprint).
  - **Per-member DEK wrapping**: Vault DEK is wrapped per member via `X25519 + HKDF-SHA256 + AES-256-GCM` into `team_member_keys(vault_id, member_id, role, wrapped_dek_epoch, epoch)`.
- **RBAC & Instant Revocation**:
  - Roles: `owner` (manage members, rotate DEK, audit export, CRUD), `editor` (CRUD hosts/groups/snippets/tunnels), `viewer` (connect/read-only).
  - **Revocation**: Removing a member deletes their wrapped DEK row AND immediately generates a fresh `epoch + 1` Vault DEK re-wrapped ONLY for remaining active members; subsequent CRDT deltas encrypt under `epoch + 1` so revoked devices cannot decrypt new credentials or rotations.
- **Delta Sync Wire Protocol**:
  - Authenticated HTTPS + mTLS / OIDC / SAML SSO (`POST /v1/vaults/{vault_id}/deltas`, `GET /v1/vaults/{vault_id}/deltas?since_seq=...`).
  - Each encrypted delta carries `(vault_id, entity_id, updated_ms, rev, deleted_ms, key_epoch, nonce, ciphertext, aad)` — merging cleanly into `zenterm-vault::merge_snapshots` with deterministic CRDT conflict resolution.
  - Append-only tamper-evident **Audit Log** (`member_added`, `member_revoked`, `dek_rotated`, `delta_pushed`, `vault_exported`) exportable as JSONL / SIEM webhook.
  - Distributed as a single static Rust binary + Docker image (`ghcr.io/weiyangzen/zenterm-sync-srv`) with SQLite or PostgreSQL storage backend — zero vendor lock-in.

---

## 3. Handoff Readiness Matrix (Verified by `gate_mst_v2_v3_roadmap.sh`)

| Readiness Requirement | Verified In Codebase |
|---|---|
| `zenterm-vault` zero GPUI / UI dependencies (UniFFI-ready) | `cargo tree -p zenterm-vault` contains 0 `gpui` edges |
| `zenterm-conn` zero GPUI / UI dependencies (UniFFI-ready) | `cargo tree -p zenterm-conn` contains 0 `gpui` edges |
| `zenterm-vt` zero GPUI / UI dependencies (UniFFI-ready) | `cargo tree -p zenterm-vt` contains 0 `gpui` edges |
| `zenterm-fs` zero GPUI / UI dependencies (UniFFI-ready) | `cargo tree -p zenterm-fs` contains 0 `gpui` edges |
| Multi-vault `vault_id` + `VaultKind::{Personal, SharedByo, Team}` | `platform/crates/zenterm-vault/src/models.rs` |
| CRDT `(updated_ms, rev, deleted_ms)` tombstones + deterministic merge | `platform/crates/zenterm-vault/src/merge.rs` |
| DEK/KEK Argon2id + AES-256-GCM `.ztvault` envelope | `platform/crates/zenterm-vault/src/crypto.rs` |
| `#![forbid(unsafe_code)]` across all platform core crates | `verify/lib/unsafe_audit.py` |
