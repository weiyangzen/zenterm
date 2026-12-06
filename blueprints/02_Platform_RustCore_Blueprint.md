```yaml
blueprint_id: plt
role: platform
same_name_gantt: blueprints/02_Platform_RustCore_Gantt.md
stable_id_pattern: "^PLT-[0-9]{3}$"
```

# Platform Blueprint 2 — Performance & Security Hardened Pure-Rust Core (`platform/crates/` & `zenterm-srv`)

> **Role**: `platform` (Single-writer steward layer owning `Cargo.toml`, `deny.toml`, `verify/lib/`, and all shared pure-Rust crates under `platform/crates/` consumed by `>= 2` leaves per Occam Rule-of-Two).
> **Boundary Rule**: `platform/` NEVER imports any crate under `targets/{term,chrome,files}/`. Cross-leaf UI contracts and shared `DesignTokens` live exclusively in `platform/crates/zenterm-view-api/`.
> **Security Baseline (`DEC-02`)**: `#![forbid(unsafe_code)]` workspace default; ZERO localhost TCP listeners (`0600` UDS + `PEERCRED` UID check only); OS Keychain + `secrecy::SecretString`; strict `russh` `known_hosts` MITM fail-closed; `cargo-deny` + `cargo-audit` blocking gates.

## Goal

Deliver the clean-room, high-performance, security-hardened pure-Rust core shared by all three leaves: Cargo workspace + supply-chain policy (`deny.toml`) + `zenterm-view-api` trait & visual design-token boundary (`PLT-001`), clean native Two-Layer SQLite `0600` WAL store (`PLT-002`), zero-TCP `0600` UDS/`PEERCRED` RPC + wildcard `WPS` + OS Keychain secrets + hot-reload config (`PLT-003`), zero-alloc-hot-path binary split tiling `LayoutTree` (`PLT-004`), the **Hot-Window CWD & Connection Resolution Bus `zenterm-cwd`** (`PLT-005`), MITM-proof `russh`/SFTP & symlink-safe unified VFS (`PLT-006`), and the headless `zenterm-srv` daemon verified against `learn#LRN-006` behavioral and adversarial security fixtures (`PLT-007`).

## Promoted Platform Capabilities (Occam Rule-of-Two Proof)

| Capability | Platform Crate(s) | Consuming Leaves (`>= 2`) | Why Promoted (`k + M + N < M * N`) |
|---|---|---|---|
| `view-api-design-tokens` | `zenterm-view-api` | `term`, `chrome`, `files` (3) | Trait inversion (`BlockViewFactory`) + shared OKLCH/vibrancy/typography `DesignTokens` guarantee visual craft with zero `leaf -> leaf` imports |
| `security-supply-chain-policy` | `Cargo.toml`, `deny.toml`, `verify/lib/` | All crates (3+) | Single enforced `#![forbid(unsafe_code)]`, `cargo-deny`, `cargo-audit`, and secret-redaction check |
| `clean-object-store` | `zenterm-core`, `zenterm-store` | `term`, `chrome`, `files` (3) | Single clean-room `0600` SQLite WAL store designed natively for Layer-1 Workspaces, Layer-2 Tabs/Worktrees, Layouts, Blocks, Jobs |
| `secure-uds-rpc-config` | `zenterm-wps`, `zenterm-rpc`, `zenterm-secrets`, `zenterm-config` | `term`, `chrome`, `files` (3) | `0600` UDS + `PEERCRED` RPC, wildcard PubSub, OS Keychain secrets, `"$HOT_CWD"` default config |
| `tiling-layout-engine` | `zenterm-layout` | `term`, `chrome`, `files` (3) | Deterministic binary split tree + `focused_node_id_stack` MRU focus history |
| `hot-cwd-bus` | `zenterm-cwd` | `term` (pub), `files` (sub), `chrome` (sub) (3) | Decouples Mandate 1 live hot-terminal CWD sync (`<= 50 ms` bus debounce) across all leaves |
| `hardened-ssh-vfs` | `zenterm-conn`, `zenterm-fs` | `term` (SSH/WSL PTY), `files` (SSH/WSL SFTP) (2) | One strict-`known_hosts` `russh` mux + path-safe VFS serves both remote terminals and remote `files` |

## Checklist

- [x] [PLT-001] Bootstrap pure-Rust Cargo workspace (`Cargo.toml`, `rust-toolchain.toml`, workspace `#![forbid(unsafe_code)]` lint + `clippy -D warnings` + `rustfmt`, `deny.toml` for `cargo-deny`/`cargo-audit`), shared `verify/lib/` oracle & security-audit helpers, and `platform/crates/zenterm-view-api/` defining `BlockViewFactory`, `BlockView`, `ShellHostApi`, `HotCwdSnapshot`, `TwoLayerChromeEvent`, and shared Dark/Light `DesignTokens` (surfaces, vibrancy hints, OKLCH workspace palette, hairlines, spacing, typography)
  - layer: L0
  - depends_on: [top#MST-001]
  - owned_paths: Cargo.toml, rust-toolchain.toml, deny.toml, platform/crates/zenterm-view-api/, verify/lib/, verify/gates/gate_plt_workspace.sh
  - oracle: verify/gates/gate_plt_workspace.sh
  - tier: T0
  - budget: loc<3000
  - capability: [b3-gate-lib, view-api-design-tokens, security-supply-chain-policy]
  - canon: [C-B3EHIVE-V3, C-B3EHIVE-CORE, C-HOST-M1ULTRA]

- [x] [PLT-002] Build clean-room `zenterm-core` & `zenterm-store` (`#![forbid(unsafe_code)]`): native Rust domain types (`EntityId`, `MetaMap`, `Window`, `Workspace` with Layer-1 canonical `root_path`/`connection`/`display_alias`/`accent`/`order`, `Tab` with Layer-2 `Main`/`TermTab`/`GitWorktree` kind + `worktree_root`/`branch`, `LayoutState`, `Block`, `Job`), backed by `0600` owner-only SQLite WAL (`rusqlite`, prepared statements only, zero legacy `waveterm.db` baggage per `DEC-06`)
  - layer: L1
  - depends_on: [PLT-001, top#MST-002]
  - owned_paths: platform/crates/zenterm-core/, platform/crates/zenterm-store/, verify/gates/gate_plt_store.sh
  - oracle: verify/gates/gate_plt_store.sh
  - tier: T1
  - budget: loc<3500
  - capability: [clean-object-store]
  - canon: [C-WAVE-OBJ]

- [x] [PLT-003] Build hardened `zenterm-wps`, `zenterm-rpc`, `zenterm-secrets`, & `zenterm-config`: wildcard-scoped PubSub (`*`/`**` + bounded ringbuffer), zero-TCP local IPC strictly via `0600` Unix Domain Socket + kernel `LOCAL_PEERCRED`/`SO_PEERCRED` UID verification, length-prefixed typed RPC framing (`postcard`/JSON) with bounded frame limits, OS Keychain (`security-framework`/`secret-service`) + `secrecy::SecretString` redaction, and `notify`-watched TOML/JSON config engine with `"file": "$HOT_CWD"` default
  - layer: L1
  - depends_on: [PLT-002]
  - owned_paths: platform/crates/zenterm-wps/, platform/crates/zenterm-rpc/, platform/crates/zenterm-secrets/, platform/crates/zenterm-config/, verify/gates/gate_plt_rpc_config.sh
  - oracle: verify/gates/gate_plt_rpc_config.sh
  - tier: T1
  - budget: loc<4500
  - capability: [secure-uds-rpc-config]
  - canon: [C-WAVE-WIDGETS]

- [x] [PLT-004] Build `zenterm-layout` (`#![forbid(unsafe_code)]`): zero-alloc-hot-path pure-Rust binary split tiling tree (`LayoutNode`, proportional flex ratios, H/V splits, swap, `Cmd+M` magnify/zoom, ephemeral block promotion, `focused_node_id_stack` MRU history, drag-split drop geometry, and deterministic action replay passing `learn#LRN-006` layout fixtures)
  - layer: L1
  - depends_on: [PLT-002]
  - owned_paths: platform/crates/zenterm-layout/, verify/gates/gate_plt_layout.sh
  - oracle: verify/gates/gate_plt_layout.sh
  - tier: T1
  - budget: loc<3500
  - capability: [tiling-layout-engine]
  - canon: [C-WAVE-OBJ]

- [x] [PLT-005] Build `zenterm-cwd` (`#![forbid(unsafe_code)]`, **Hot-Window CWD & Connection Resolution Bus**): tracks per-window/workspace/tab focused & MRU terminal `(connection, cwd, git_branch, source_kind)` from OSC 7, OSC 16162, `zenterm-sh`, and OS process-CWD fallbacks; enforces the deterministic 5-level zero-`~/` resolution chain (`focused term -> MRU term -> L2 tab/worktree root -> L1 workspace root -> ~` only if none exist) and emits debounced (`<= 50 ms`) `HotCwdChanged` events
  - layer: L1
  - depends_on: [PLT-003, PLT-004]
  - owned_paths: platform/crates/zenterm-cwd/, verify/gates/gate_plt_hot_cwd.sh
  - oracle: verify/gates/gate_plt_hot_cwd.sh
  - tier: T1
  - budget: loc<2500
  - capability: [hot-cwd-bus]
  - canon: [C-WAVE-WIDGETS, C-WAVE-OSC]

- [x] [PLT-006] Build hardened `zenterm-conn` & `zenterm-fs`: multiplexed `russh` + `russh-sftp` SSH connection manager (`~/.ssh/config`, strict `known_hosts` SHA-256 verification failing closed on MITM mismatch, TOFU callback, agent-forwarding OFF by default, keepalive/reconnect, WSL2 bridge) and canonical-path-contained async `VfsProvider` (`stat`, `read_dir`, `read_file`, atomic temp+fsync+rename `write_file`, `rename`, trash-first `remove`, `mkdir`, `watch`, `realpath`, symlink-loop & `O_NOFOLLOW` escape guards)
  - layer: L1
  - depends_on: [PLT-003]
  - owned_paths: platform/crates/zenterm-conn/, platform/crates/zenterm-fs/, verify/gates/gate_plt_conn_fs.sh
  - oracle: verify/gates/gate_plt_conn_fs.sh
  - tier: T1
  - budget: loc<4500
  - capability: [hardened-ssh-vfs]
  - canon: [C-WAVETERM-UPSTREAM]

- [x] [PLT-007] Build `zenterm-srv` headless daemon runtime and pass Platform Core Parity + Adversarial Security Gate against `learn#LRN-006` fixtures (proving ZERO listening TCP ports via `lsof`/socket audit, `0600` UDS + UID mismatch rejection, `cargo-deny`/`cargo-audit` zero findings, SSH MITM host-key rejection, `../../` & symlink VFS escape rejection, zero secret strings in logs, layout replay parity, and 5-level hot-CWD state machine)
  - layer: L1
  - depends_on: [PLT-002, PLT-003, PLT-004, PLT-005, PLT-006]
  - owned_paths: platform/crates/zenterm-srv/, verify/gates/gate_plt_daemon_parity.sh
  - oracle: verify/gates/gate_plt_daemon_parity.sh
  - tier: T1
  - budget: loc<3500
  - capability: [headless-daemon-runtime]
  - canon: [C-WAVETERM-UPSTREAM]

- [_] [PLT-008] Layered environment variables in the platform (`blueprints/ENV_SETTINGS_SPEC.md` §2–§6): `zenterm-config::env` (`EnvLayer`/`EnvOp` schema + validation + protected names, deterministic GLOBAL → TAB(L1) → PAGE(L2) `resolve` with `${VAR}`/`~` expansion, unset, prepend/append, secret lookup and `InvalidLayer`/`MissingSecret` warnings, comment-preserving atomic `0600` `write_global` via `toml_edit`, `Settings.env`), `zenterm-view-api` `EnvOverride` + never-serialized `BlockSpec.env`, TAB/PAGE layers in `workspace.meta["env"]`/`tab.meta["env"]`, env secrets in `zenterm-secrets` (`dev.zenkit.zenterm.env`, deleted with their workspace/tab), and daemon RPC `env.get`/`env.set`/`env.explain` in `zenterm-srv` with secrets masked everywhere
  - layer: L1
  - depends_on: [PLT-007]
  - owned_paths: platform/crates/zenterm-config/, platform/crates/zenterm-view-api/src/block.rs, platform/crates/zenterm-srv/, verify/gates/gate_plt_env.sh
  - oracle: verify/gates/gate_plt_env.sh
  - tier: T1
  - budget: loc<3000
  - capability: [layered-env]
  - canon: [C-ZT-ENV-SPEC]

## Decisions

- DECIDE local_ipc_transport=uds_0600_plus_peercred_zero_tcp because WaveTerm's localhost HTTP/WS port introduces CSRF, DNS-rebinding, and cross-process sniffing risks, whereas a `0600` Unix Domain Socket validated by kernel `LOCAL_PEERCRED`/`SO_PEERCRED` eliminates network exposure with sub-millisecond latency; else add Windows Named Pipe DACL (owner-only SID) on Tier-2 Windows.
- DECIDE clean_room_schema_no_waveterm_db=true because `DEC-01` & `DEC-06` drop all upstream baggage, letting `zenterm-store` model Layer-1 Workspaces and Layer-2 Tabs/Worktrees natively in a clean `0600` SQLite WAL schema without carrying 11 legacy WaveTerm migration tables; else legacy compatibility complicates every workspace query.
- DECIDE strict_known_hosts_mitm_fail_closed=true because security is a co-equal pillar (`DEC-02`), so `zenterm-conn` verifies SHA-256 SSH host keys against `~/.ssh/known_hosts` and fails closed on mismatch with SSH agent forwarding OFF by default; else silent host-key acceptance exposes remote credentials.
- DECIDE layered_env_resolution=platform_pure_function because GLOBAL/TAB/PAGE precedence, expansion and protected names must be identical for terminals, `zt run` jobs, `env.explain` and the Settings preview; one pure, black-box-tested `resolve` in `zenterm-config` gives every caller the same answer; else each leaf re-implements precedence and they drift.
- DECIDE env_secrets=keychain_only_masked_everywhere because developers put API keys in env; values live only in `zenterm-secrets`, and settings.toml, SQLite, logs, RPC, `zt env`, `BlockSpec` serialization and goldens only ever see `{ secret = true }` or `••••`; else a convenience feature becomes the largest plaintext-secret surface in the app.
