# 02_Platform_RustCore — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/02_Platform_RustCore_Blueprint.md` (`blueprint_id: plt`, `sha256: 0ef5d57da0fcbdd7`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **8** | Accepted `[x]`: **7** | Submitted `[_]`: **0** | Open `[ ]`: **1**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L0` | `[x]` | `PLT-001` | Bootstrap pure-Rust Cargo workspace (`Cargo.toml`, `rust-toolchain.toml`, workspace `#![forbid(unsafe_code)]` lint + `clippy -D warnings` + `rustfmt`, `deny.toml` for `cargo-deny`/`cargo-audit`), shared `verify/lib/` oracle & security-audit helpers, and `platform/crates/zenterm-view-api/` defining `BlockViewFactory`, `BlockView`, `ShellHostApi`, `HotCwdSnapshot`, `TwoLayerChromeEvent`, and shared Dark/Light `DesignTokens` (surfaces, vibrancy hints, OKLCH workspace palette, hairlines, spacing, typography) | `loc<3000` | `[top#MST-001]` | `verify/gates/gate_plt_workspace.sh` |
| `L1` | `[x]` | `PLT-002` | Build clean-room `zenterm-core` & `zenterm-store` (`#![forbid(unsafe_code)]`): native Rust domain types (`EntityId`, `MetaMap`, `Window`, `Workspace` with Layer-1 canonical `root_path`/`connection`/`display_alias`/`accent`/`order`, `Tab` with Layer-2 `Main`/`TermTab`/`GitWorktree` kind + `worktree_root`/`branch`, `LayoutState`, `Block`, `Job`), backed by `0600` owner-only SQLite WAL (`rusqlite`, prepared statements only, zero legacy `waveterm.db` baggage per `DEC-06`) | `loc<3500` | `[PLT-001, top#MST-002]` | `verify/gates/gate_plt_store.sh` |
| `L1` | `[x]` | `PLT-003` | Build hardened `zenterm-wps`, `zenterm-rpc`, `zenterm-secrets`, & `zenterm-config`: wildcard-scoped PubSub (`*`/`**` + bounded ringbuffer), zero-TCP local IPC strictly via `0600` Unix Domain Socket + kernel `LOCAL_PEERCRED`/`SO_PEERCRED` UID verification, length-prefixed typed RPC framing (`postcard`/JSON) with bounded frame limits, OS Keychain (`security-framework`/`secret-service`) + `secrecy::SecretString` redaction, and `notify`-watched TOML/JSON config engine with `"file": "$HOT_CWD"` default | `loc<4500` | `[PLT-002]` | `verify/gates/gate_plt_rpc_config.sh` |
| `L1` | `[x]` | `PLT-004` | Build `zenterm-layout` (`#![forbid(unsafe_code)]`): zero-alloc-hot-path pure-Rust binary split tiling tree (`LayoutNode`, proportional flex ratios, H/V splits, swap, `Cmd+M` magnify/zoom, ephemeral block promotion, `focused_node_id_stack` MRU history, drag-split drop geometry, and deterministic action replay passing `learn#LRN-006` layout fixtures) | `loc<3500` | `[PLT-002]` | `verify/gates/gate_plt_layout.sh` |
| `L1` | `[x]` | `PLT-005` | Build `zenterm-cwd` (`#![forbid(unsafe_code)]`, **Hot-Window CWD & Connection Resolution Bus**): tracks per-window/workspace/tab focused & MRU terminal `(connection, cwd, git_branch, source_kind)` from OSC 7, OSC 16162, `zenterm-sh`, and OS process-CWD fallbacks; enforces the deterministic 5-level zero-`~/` resolution chain (`focused term -> MRU term -> L2 tab/worktree root -> L1 workspace root -> ~` only if none exist) and emits debounced (`<= 50 ms`) `HotCwdChanged` events | `loc<2500` | `[PLT-003, PLT-004]` | `verify/gates/gate_plt_hot_cwd.sh` |
| `L1` | `[x]` | `PLT-006` | Build hardened `zenterm-conn` & `zenterm-fs`: multiplexed `russh` + `russh-sftp` SSH connection manager (`~/.ssh/config`, strict `known_hosts` SHA-256 verification failing closed on MITM mismatch, TOFU callback, agent-forwarding OFF by default, keepalive/reconnect, WSL2 bridge) and canonical-path-contained async `VfsProvider` (`stat`, `read_dir`, `read_file`, atomic temp+fsync+rename `write_file`, `rename`, trash-first `remove`, `mkdir`, `watch`, `realpath`, symlink-loop & `O_NOFOLLOW` escape guards) | `loc<4500` | `[PLT-003]` | `verify/gates/gate_plt_conn_fs.sh` |
| `L1` | `[x]` | `PLT-007` | Build `zenterm-srv` headless daemon runtime and pass Platform Core Parity + Adversarial Security Gate against `learn#LRN-006` fixtures (proving ZERO listening TCP ports via `lsof`/socket audit, `0600` UDS + UID mismatch rejection, `cargo-deny`/`cargo-audit` zero findings, SSH MITM host-key rejection, `../../` & symlink VFS escape rejection, zero secret strings in logs, layout replay parity, and 5-level hot-CWD state machine) | `loc<3500` | `[PLT-002, PLT-003, PLT-004, PLT-005, PLT-006]` | `verify/gates/gate_plt_daemon_parity.sh` |
| `L1` | `[ ]` | `PLT-008` | Layered environment variables in the platform (`blueprints/ENV_SETTINGS_SPEC.md` §2–§6): `zenterm-config::env` (`EnvLayer`/`EnvOp` schema + validation + protected names, deterministic GLOBAL → TAB(L1) → PAGE(L2) `resolve` with `${VAR}`/`~` expansion, unset, prepend/append, secret lookup and `InvalidLayer`/`MissingSecret` warnings, comment-preserving atomic `0600` `write_global` via `toml_edit`, `Settings.env`), `zenterm-view-api` `EnvOverride` + never-serialized `BlockSpec.env`, TAB/PAGE layers in `workspace.meta["env"]`/`tab.meta["env"]`, env secrets in `zenterm-secrets` (`dev.zenkit.zenterm.env`, deleted with their workspace/tab), and daemon RPC `env.get`/`env.set`/`env.explain` in `zenterm-srv` with secrets masked everywhere | `loc<3000` | `[PLT-007]` | `verify/gates/gate_plt_env.sh` |

```mermaid
flowchart LR
    PLT_001["PLT-001 [x]"]
    PLT_002["PLT-002 [x]"]
    PLT_003["PLT-003 [x]"]
    PLT_004["PLT-004 [x]"]
    PLT_005["PLT-005 [x]"]
    PLT_006["PLT-006 [x]"]
    PLT_007["PLT-007 [x]"]
    PLT_008["PLT-008 [ ]"]
    PLT_001 --> PLT_002
    PLT_002 --> PLT_003
    PLT_002 --> PLT_004
    PLT_003 --> PLT_005
    PLT_004 --> PLT_005
    PLT_003 --> PLT_006
    PLT_002 --> PLT_007
    PLT_003 --> PLT_007
    PLT_004 --> PLT_007
    PLT_005 --> PLT_007
    PLT_006 --> PLT_007
    PLT_007 --> PLT_008
```
