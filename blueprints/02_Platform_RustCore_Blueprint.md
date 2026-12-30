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
| `extreme-scale-runtime` | `zenterm-config`, `zenterm-view-api`, `zenterm-store`, `zenterm-layout` | `term`, `chrome`, `files` (3) | Single `[scale]` startup config, safe `RLIMIT_NOFILE` raise, `BlockView::set_visible` lifecycle hook, batched SQLite queries, and O(N) iterative layout serve all 3 leaves without `leaf -> leaf` leakage |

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

- [x] [PLT-008] Layered environment variables in the platform (`blueprints/ENV_SETTINGS_SPEC.md` §2–§6): `zenterm-config::env` (`EnvLayer`/`EnvOp` schema + validation + protected names, deterministic GLOBAL → TAB(L1) → PAGE(L2) `resolve` with `${VAR}`/`~` expansion, unset, prepend/append, secret lookup and `InvalidLayer`/`MissingSecret` warnings, comment-preserving atomic `0600` `write_global` via `toml_edit`, `Settings.env`), `zenterm-view-api` `EnvOverride` + never-serialized `BlockSpec.env`, TAB/PAGE layers in `workspace.meta["env"]`/`tab.meta["env"]`, env secrets in `zenterm-secrets` (`dev.zenkit.zenterm.env`, deleted with their workspace/tab), and daemon RPC `env.get`/`env.set`/`env.explain` in `zenterm-srv` with secrets masked everywhere
  - layer: L1
  - depends_on: [PLT-007]
  - owned_paths: platform/crates/zenterm-config/, platform/crates/zenterm-view-api/src/block.rs, platform/crates/zenterm-srv/, verify/gates/gate_plt_env.sh
  - oracle: verify/gates/gate_plt_env.sh
  - tier: T1
  - budget: loc<3000
  - capability: [layered-env]
  - canon: [C-ZT-ENV-SPEC]

- [x] [PLT-009] Bento-box sizing engine in `zenterm-layout` (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.2): `LayoutAction::Balance { node: Option<NodeId> }` (equal cells per same-axis chain, idempotent, other chains untouched), `LayoutState::dividers(bounds, gap)` (one divider per split: node, axis, gutter rect, chain extent), `ratio_at(node, pointer, bounds, gap)` and `snap_lines(node, bounds, gap)` (`k / n` chain equalisers + own midpoint), proportional `Add { block, target, dir }` (new cell `1 / n` of its chain, others scaled) / `Close { block }` (freed extent shared proportionally, MRU then first-block focus) / `Place { block }` (WaveTerm grid fill: up to 5 columns, then split the column with fewest rows) per §2.2 item 3 of §1; `Insert` / `Remove` replay semantics unchanged so `learn#LRN-006` fixtures still produce identical trees; gap-aware split geometry (a split's ratio divides its chain's content, the extent without the gutters inside the chain, so equal shares are equal pixels at any depth and snap lines, balance and `ratio_at` agree; a two-pane split is unchanged)
  - layer: L1
  - depends_on: [PLT-008]
  - owned_paths: platform/crates/zenterm-layout/, verify/gates/gate_plt_bento.sh
  - oracle: verify/gates/gate_plt_bento.sh
  - tier: T1
  - budget: loc<1500
  - est_loc: 800
  - estimate_basis: zenterm-layout node.rs 225 + geometry.rs 230 + state.rs 324 LOC; balance / dividers / snap ~250 LOC, Add / Close / Place ~200 LOC, property tests ~350 LOC
  - capability: [tiling-layout-engine]
  - canon: [C-ZT-V13-SPEC]
- [x] [PLT-010] Bash paste import for env layers (`blueprints/V131_ENV_PASTE_SPEC.md` §2.1): `zenterm_config::env::import` — `parse_bash(src) -> Import { vars, diagnostics }` (no process started): `export` / `declare -x` / `NAME=` / `NAME+=` / `unset` / `export -n`, quoting (single, double, `$'…'`, backslash, `\`-newline), `;`, trailing comments, `# @global|@tab|@page` layer markers; translation to the layer schema (`$X` → `${X}`, literal `$` → `$$`, `~`, self reference → prepend / append, repeats composed like bash, same-layer references substituted); `is_secret_like` auto-secret; line-level lint codes (Error drops only its statement, Warning skips non-env commands); `Import::for_layer`, `EnvLayer::to_bash` with `parse_bash(to_bash(l)) == l`
  - layer: L1
  - depends_on: [PLT-008]
  - owned_paths: platform/crates/zenterm-config/src/env/, verify/gates/gate_plt_env_import.sh
  - oracle: verify/gates/gate_plt_env_import.sh
  - tier: T1
  - budget: loc<2500
  - est_loc: 1100
  - estimate_basis: zenterm-config env/schema.rs 300 + resolve.rs 400 LOC; tokenizer + translator ~550 LOC, to_bash ~60 LOC, unit tests ~400 LOC; black-box gate with bash-oracle fixtures ~200 LOC
  - capability: [layered-env]
  - canon: [C-ZT-V131-SPEC, C-ZT-ENV-SPEC]
- [x] [PLT-011] Theme preference in the platform (`blueprints/V131_ENV_PASTE_SPEC.md` §2.3): `zenterm_config::write_theme(dir, Option<ThemeMode>)` (rewrites only the top-level `theme` key of `settings.toml` with `toml_edit`, removes it for System, comments and other keys kept, temp file + rename, 0600) and `read_theme_pin(dir) -> Option<ThemeMode>` (None when the key is absent or the file unreadable); `HostRequest::SetTheme(Option<ThemeMode>)` in `zenterm-view-api` so block views (Settings) can ask the shell to switch
  - layer: L1
  - depends_on: [PLT-010, top#MST-008]
  - owned_paths: platform/crates/zenterm-config/src/theme.rs, platform/crates/zenterm-config/src/lib.rs, platform/crates/zenterm-config/src/env/write.rs, platform/crates/zenterm-view-api/src/host.rs, verify/gates/gate_plt_theme.sh
  - oracle: verify/gates/gate_plt_theme.sh
  - tier: T1
  - budget: loc<800
  - est_loc: 250
  - estimate_basis: zenterm-config env/write.rs 90 LOC (same toml_edit + atomic write pattern); view-api host.rs one enum variant; tests ~120 LOC
  - capability: [layered-env]
  - canon: [C-ZT-V131-SPEC]
- [x] [PLT-012] Agentic layout CRUD, root-split, atomic grid, optimal geometry solver & sync UDS ack (`blueprints/V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.1): `zenterm-view-api` adds `Placement::{SplitRootDown, SplitRootRight}`, optional `target_block`/`tab_id`/`tab_title` on block open, `HostRequest::{OpenGrid, LayoutOp(Move|Swap|Resize|Balance|Optimize), TabOp(New|Focus|Close)}`; `zenterm-layout` adds `LayoutAction::AddRoot { block, dir }`, `LayoutAction::TileGrid { blocks, rows, cols }` (strictly equal `1/r` and `1/c` bento shares), pure deterministic `optimize_grid_dims(n, viewport_px, cell_px, opts) -> GridPlan` (maximizing readable area + aspect fit while penalizing `cols < min_cols` / `rows < min_rows`), and serializable `LayoutSnapshot` (nodes, axes, shares, pixel rects); `zenterm-srv` extends UDS `zt` responses to return structured `block_id(s)` / `tab_id` / `layout` payloads
  - layer: L1
  - depends_on: [PLT-009, PLT-011]
  - owned_paths: platform/crates/zenterm-layout/, platform/crates/zenterm-view-api/, platform/crates/zenterm-srv/, verify/gates/gate_plt_agentic_layout.sh
  - oracle: verify/gates/gate_plt_agentic_layout.sh
  - tier: T1
  - budget: loc<2200
  - est_loc: 950
  - estimate_basis: zenterm-layout AddRoot + TileGrid + optimize_grid_dims + LayoutSnapshot (~450 LOC + property tests ~250 LOC); view-api enum extensions (~100 LOC); zenterm-srv sync reply framing (~150 LOC)
  - capability: [tiling-layout-engine]
  - canon: [C-ZT-V14-SPEC]
- [x] [PLT-013] Font fallback config & fail-closed PTY injection security switch contract (`blueprints/V141_FIXES_AND_INJECT_SPEC.md` §2.1): `zenterm-config` adds `Settings.font_fallbacks: Vec<String>` (validated) and `TermSettings.allow_pty_inject: bool` (default `false`) plus atomic `0600` TOML-preserving `write_pty_inject` / `read_pty_inject`; `zenterm-view-api` adds `Typography.mono_fallbacks`, `BlockCommand::InjectInput { text, enter }`, and `HostRequest::SetPtyInject(bool)`; `zenterm-srv` enforces fail-closed gating on synchronous UDS `zt.send` (refusing when `read_pty_inject(&config_dir) == false`)
  - layer: L1
  - depends_on: [PLT-012]
  - owned_paths: platform/crates/zenterm-config/, platform/crates/zenterm-view-api/, platform/crates/zenterm-srv/, verify/gates/gate_plt_v141.sh
  - oracle: verify/gates/gate_plt_v141.sh
  - tier: T1
  - budget: loc<1200
  - est_loc: 380
  - estimate_basis: zenterm-config security.rs (~100 LOC, mirrors theme.rs) + settings.rs fields (~40 LOC); view-api additions (~40 LOC); zenterm-srv zt.send gate (~80 LOC); unit + gate tests (~120 LOC)
  - capability: [secure-uds-rpc-config, view-api-design-tokens]
  - canon: [C-ZT-V141-SPEC]
- [x] [PLT-014] Mobile/Team-Ready `zenterm-vault` & Termius-Replacement View Contracts (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §2.1, `DEC-11`, `DEC-16`): create UI-free, UniFFI-ready pure-Rust `platform/crates/zenterm-vault/` (`#![forbid(unsafe_code)]`) + additive `zenterm-store` SQLite v2 migration (`vaults`, `host_groups`, `hosts`, `identities`, `port_forwards`, `snippets`, `workspace_templates` with `vault_id`, UUIDv7 IDs, and CRDT `(updated_ms, rev, deleted_ms)` tombstones); implement cycle-safe group inheritance resolver (`resolve_host`) and BYO single-file AEAD encrypted `.ztvault` export/import/CRDT-merge (Argon2id + AES-256-GCM envelope encryption, secrets exclusively via `zenterm-secrets`); extend `zenterm-view-api` with `ConnectionRef::{Serial, Telnet, Mosh}`, `view_kind::{HOSTS, TUNNELS, SNIPPETS}`, `InteractiveChallenge`, and `HostRequest` connection/SFTP/broadcast/template variants
  - layer: L2
  - depends_on: [PLT-013, learn#LRN-007]
  - owned_paths: platform/crates/zenterm-vault/, platform/crates/zenterm-store/, platform/crates/zenterm-view-api/, verify/gates/gate_plt_v15_vault.sh
  - oracle: verify/gates/gate_plt_v15_vault.sh
  - tier: T1
  - budget: loc<3500
  - est_loc: 2100
  - estimate_basis: zenterm-vault schema/models/inheritance (~750 LOC) + Argon2id/AES-GCM .ztvault CRDT merge (~550 LOC) + zenterm-store v2 additive migration (~400 LOC) + view-api contracts (~180 LOC) + tests & gate (~220 LOC)
  - capability: [encrypted-vault-core, view-api-design-tokens]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [PLT-015] Full `zenterm-conn` SSH Engine (Jump Hosts, Proxies, 2FA, Certs/FIDO2, Port Forwarding `-L`/`-R`/`-D`, Full `~/.ssh/config`) & `zenterm-fs` Streaming SFTP + `chmod` (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §2.2, `DEC-10`, `DEC-12`): upgrade `zenterm-conn` with recursive `Include`-safe `~/.ssh/config` discovery + Zenterm config export, `KeyboardInteractive` 2FA/OTP + SSH certs + FIDO2/SK agent auth chain, multi-hop `ProxyJump` over `russh` `direct-tcpip` (per-hop `known_hosts` verification), HTTP/SOCKS5 proxies + optional system-OpenSSH `ProxyCommand` fallback, visual-ready `TunnelManager` (`-L`/`-R`/`-D` SOCKS5 with live metrics), and backoff reconnect controller; extend `zenterm-fs::Vfs` with `chmod` and chunked `TransferEngine`/`TransferQueue` supporting `Local↔Sftp` & `Sftp↔Sftp` recursive streaming with pause/cancel/retry/conflict policy; expose Vault/Conn/Tunnel RPC in `zenterm-srv`
  - layer: L2
  - depends_on: [PLT-014]
  - owned_paths: platform/crates/zenterm-conn/, platform/crates/zenterm-fs/, platform/crates/zenterm-srv/, verify/gates/gate_plt_v15_ssh_sftp.sh
  - oracle: verify/gates/gate_plt_v15_ssh_sftp.sh
  - tier: T2
  - budget: loc<4500
  - est_loc: 2900
  - estimate_basis: ssh_config Include+export (~350) + AuthChain/2FA/cert (~350) + Jump/Proxy (~450) + TunnelManager -L/-R/-D (~650) + zenterm-fs chmod+TransferEngine/Queue (~650) + zenterm-srv RPC (~250) + loopback tests (~200)
  - capability: [ssh-tunnels-sftp-engine, hardened-ssh-vfs, headless-daemon-runtime]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [PLT-016] Multi-Protocol Transports (Serial / Telnet / Mosh), Multi-Host Parallel Runner & Remote SSH Telemetry (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §3.1, `DEC-14`): add pure-Rust `serialport` Serial adapter (auto-enumerate ports, baud/data-bits/parity/stop-bits/flow-control/DTR-RTS/local-echo), RFC 854 Telnet client (`cleartext = true`), argv-safe `mosh-client` launcher, bounded-concurrency Multi-Host `SshConnection::exec` batch runner (`batch.rs`), and throttled read-only remote `/proc` + `df` + `ps` telemetry probe (`stats.rs`) in `zenterm-conn`
  - layer: L2
  - depends_on: [PLT-015]
  - owned_paths: platform/crates/zenterm-conn/src/serial.rs, platform/crates/zenterm-conn/src/telnet.rs, platform/crates/zenterm-conn/src/mosh.rs, platform/crates/zenterm-conn/src/batch.rs, platform/crates/zenterm-conn/src/stats.rs, platform/crates/zenterm-conn/src/lib.rs, verify/gates/gate_plt_v16_channels.sh
  - oracle: verify/gates/gate_plt_v16_channels.sh
  - tier: T1
  - budget: loc<2800
  - est_loc: 1550
  - estimate_basis: serial.rs (~300) + telnet.rs RFC 854 (~350) + mosh.rs (~150) + batch.rs (~250) + stats.rs (~300) + tests & gate (~200)
  - capability: [ssh-tunnels-sftp-engine]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [PLT-017] Pure-Rust Ed25519 Keygen, Interactive Password/Passphrase Auth Hooks & Broadcast Control Contracts (`blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md` §3): add zero-new-dependency `#![forbid(unsafe_code)]` Ed25519 SSH keypair generator (`keygen.rs`: OpenSSH private PEM in `SecretString` + `ssh-ed25519` public key + SHA-256 fingerprint) and interactive `PasswordPrompt`/`PassphrasePrompt` auth hooks in `zenterm-conn`; extend `zenterm-view-api::HostRequest` with `SetBroadcastActiveTab { enabled: bool }` and `ToggleBroadcastPane { block_id: BlockId }`
  - layer: L2
  - depends_on: [PLT-016]
  - owned_paths: platform/crates/zenterm-conn/src/keygen.rs, platform/crates/zenterm-conn/src/handler.rs, platform/crates/zenterm-conn/src/session.rs, platform/crates/zenterm-conn/src/lib.rs, platform/crates/zenterm-view-api/src/host.rs, verify/gates/gate_plt_v161_grill.sh
  - oracle: verify/gates/gate_plt_v161_grill.sh
  - tier: T1
  - budget: loc<1200
  - est_loc: 420
  - estimate_basis: keygen.rs (~140) + interactive password/passphrase hooks (~160) + view-api HostRequest variants (~20) + tests & gate (~100)
  - capability: [ssh-tunnels-sftp-engine, view-api-design-tokens]
  - canon: [C-ZT-V161-GRILL-SPEC]
- [x] [PLT-018] Extreme-Scale Platform Core (`blueprints/V170_EXTREME_SCALE_SPEC.md` §3.1): add `[scale]` `ScaleSettings` (`max_workspaces = 512`, `max_tabs_per_workspace = 512`, `max_blocks_per_tab = 256`, `max_mounted_panes = 48`, `max_visible_tiles = 36`, `vt_ring_bytes = 524_288`, `job_ring_bytes = 524_288`, `nofile_limit = 65_536`, `min_tile_width = 240.0`, `min_tile_height = 160.0`) and safe `#![forbid(unsafe_code)]` `raise_nofile_limit` via `rustix::process` in `zenterm-config`; add default no-op `BlockView::set_visible(&self, _visible: bool, _cx: &mut App)` in `zenterm-view-api`; add SQLite performance PRAGMAs (`cache_size = -16384`, `temp_store = MEMORY`, `mmap_size = 67108864` on file DBs) and single-transaction batch helpers (`batch_update_workspace_orders`, `batch_update_tab_orders`, `existing_block_ids`, `count_tabs_by_workspace`) in `zenterm-store`; replace all recursive tree traversals and O(N²) `cells()` recomputations in `zenterm-layout` (`node.rs`, `geometry.rs`, `bento.rs`, `state.rs`) with iterative O(N) stack traversals + bottom-up cell counts (stack-safe on 1,000-deep split chains in `< 5 ms`) and raise `MAX_GRID_BLOCKS` from `32` to `256`
  - layer: L2
  - depends_on: [PLT-017]
  - owned_paths: platform/crates/zenterm-config/, platform/crates/zenterm-view-api/, platform/crates/zenterm-store/, platform/crates/zenterm-layout/, verify/gates/gate_plt_v170_scale.sh
  - oracle: verify/gates/gate_plt_v170_scale.sh
  - tier: T1
  - budget: loc<2200
  - est_loc: 860
  - estimate_basis: zenterm-config ScaleSettings + limits.rs (~180) + view-api set_visible (~15) + zenterm-store pragmas + batch queries (~165) + zenterm-layout iterative O(N) refactor + MAX_GRID_BLOCKS=256 (~320) + unit tests & gate (~180)
  - capability: [secure-uds-rpc-config, view-api-design-tokens, clean-object-store, tiling-layout-engine, extreme-scale-runtime]
  - canon: [C-ZT-V170-SCALE-SPEC]
- [x] [PLT-019] Dual-Mode Preset BentoBox Solver & Agent-Relation DAG Core (`blueprints/V180_ZENPI_SYNERGY_SPEC.md` §3): add `#![forbid(unsafe_code)]` `zenterm-layout/src/preset.rs` implementing `zenpi`-compatible 3-column responsive `PresetKind` (`Project`, `Goal`, `Learn`, `Review`, `Session`), `PageViewMode` (`Freeform | Preset | Dashboard`), `BentoLayoutSpec` v1 JSON codec, and deterministic slot-binding (`map_blocks_to_preset`) with zero restarts on mode switch; add `zenterm-layout/src/agent_graph.rs` implementing `AgentGraphSnapshot` v1 (`agents`, typed edges `spawn | depends_on | handoff | worktree_of | shared_goal`), connected-component partitioning (isolated `deg == 0` agents → Independent Cards vs `|V| >= 2` components → deterministic Sugiyama layered rank + barycenter crossing reduction + orthogonal/Bezier waypoints), and bounded read-only ingest of `<project>/.zenpi/dag.json` + `blueprints/stack_ir.json` + `zenterm-jobd`/`HotCwdBus` metadata; expose `PageModeOp` / `AgentGraphQuery` in `zenterm-view-api` and `zenterm-srv`
  - layer: L2
  - depends_on: [PLT-018]
  - owned_paths: platform/crates/zenterm-layout/src/preset.rs, platform/crates/zenterm-layout/src/agent_graph.rs, platform/crates/zenterm-layout/src/lib.rs, platform/crates/zenterm-view-api/src/synergy.rs, platform/crates/zenterm-view-api/src/lib.rs, platform/crates/zenterm-srv/src/synergy.rs, verify/gates/gate_plt_v180_synergy.sh
  - oracle: verify/gates/gate_plt_v180_synergy.sh
  - tier: T1
  - budget: loc<2400
  - est_loc: 1450
  - estimate_basis: zenterm-layout preset.rs mirroring zenpi/src/layout.rs (1617 LOC baseline -> ~480 pure preset+codec) + agent_graph.rs Sugiyama solver & DagStore ingest (~520) + view-api/srv synergy RPC types (~210) + property/unit tests & gate (~240)
  - capability: [tiling-layout-engine, view-api-design-tokens, headless-daemon-runtime, zenpi-synergy-bento-dag]
  - canon: [C-ZT-V180-ZENPI-SYNERGY-SPEC]
- [x] [PLT-020] Persistent Pin, Minimize/Restore, Self-Maintained `#N` Grid IDs & Cross-Page Block Move Primitives (`blueprints/V184_GRID_PIN_MINIMIZE_CALL_SPEC.md` §2.1, `DEC-20..DEC-22`): add zero-migration `meta` helpers in `zenterm-core` (`PINNED_META_KEY`, `GRID_NUM_META_KEY`, `GRID_PINNED_META_KEY`; `Workspace::is_pinned`/`set_pinned`, `Tab::is_pinned`/`set_pinned`, `Block::grid_num`/`set_grid_num`/`is_pinned`/`set_pinned`); add `PaneOp` (`TogglePin | SetPinned | Minimize | Restore`), `HostRequest::PaneOp`, `HostRequest::CallGrid { grid_num }`, and `TabControl` pin/send-to-back variants in `zenterm-view-api`; add `Store::list_all_blocks`, `Store::max_grid_num`, and atomic `Store::move_block_to_tab` in `zenterm-store`; extend `zenterm-layout::LayoutState` with persisted `minimized: Vec<BlockId>` (validated disjoint from `root` and `ephemeral`), `all_blocks()`, and atomic `LayoutAction::{Minimize, Restore, RemoveFromTab}`
  - layer: L2
  - depends_on: [PLT-019]
  - owned_paths: platform/crates/zenterm-core/src/, platform/crates/zenterm-view-api/src/, platform/crates/zenterm-store/src/blocks.rs, platform/crates/zenterm-layout/src/action.rs, platform/crates/zenterm-layout/src/state.rs, platform/crates/zenterm-layout/src/bento.rs, verify/gates/gate_plt_v184_grid_primitives.sh
  - oracle: verify/gates/gate_plt_v184_grid_primitives.sh
  - tier: T1
  - budget: loc<1200
  - est_loc: 460
  - estimate_basis: zenterm-core meta accessors (~60) + zenterm-view-api PaneOp/HostRequest/TabControl (~65) + zenterm-store list_all_blocks/max_grid_num/move_block_to_tab (~85) + zenterm-layout minimized & Minimize/Restore/RemoveFromTab + unit tests & gate (~250)
  - capability: [clean-object-store, tiling-layout-engine, view-api-design-tokens]
  - canon: [C-ZT-V184-SPEC]

## Decisions

- DECIDE local_ipc_transport=uds_0600_plus_peercred_zero_tcp because WaveTerm's localhost HTTP/WS port introduces CSRF, DNS-rebinding, and cross-process sniffing risks, whereas a `0600` Unix Domain Socket validated by kernel `LOCAL_PEERCRED`/`SO_PEERCRED` eliminates network exposure with sub-millisecond latency; else add Windows Named Pipe DACL (owner-only SID) on Tier-2 Windows.
- DECIDE clean_room_schema_no_waveterm_db=true because `DEC-01` & `DEC-06` drop all upstream baggage, letting `zenterm-store` model Layer-1 Workspaces and Layer-2 Tabs/Worktrees natively in a clean `0600` SQLite WAL schema without carrying 11 legacy WaveTerm migration tables; else legacy compatibility complicates every workspace query.
- DECIDE strict_known_hosts_mitm_fail_closed=true because security is a co-equal pillar (`DEC-02`), so `zenterm-conn` verifies SHA-256 SSH host keys against `~/.ssh/known_hosts` and fails closed on mismatch with SSH agent forwarding OFF by default; else silent host-key acceptance exposes remote credentials.
- DECIDE layered_env_resolution=platform_pure_function because GLOBAL/TAB/PAGE precedence, expansion and protected names must be identical for terminals, `zt run` jobs, `env.explain` and the Settings preview; one pure, black-box-tested `resolve` in `zenterm-config` gives every caller the same answer; else each leaf re-implements precedence and they drift.
- DECIDE env_secrets=keychain_only_masked_everywhere because developers put API keys in env; values live only in `zenterm-secrets`, and settings.toml, SQLite, logs, RPC, `zt env`, `BlockSpec` serialization and goldens only ever see `{ secret = true }` or `••••`; else a convenience feature becomes the largest plaintext-secret surface in the app.
- DECIDE balance_is_explicit_action=true because changing `Insert` / `Remove` to rebalance would change the replay of every stored layout log and the `learn#LRN-006` fixtures; the shell issues `Balance { node }` after a structural change instead; else old layouts would reopen with different sizes.
- DECIDE ratio_divides_chain_content=true because with `(extent − gap) · ratio` a balanced row of 4 came out 307 / 306 / 304 / 304 px and the pixel snap lines missed the balanced position by 1.3 px (found by `chrome#CHR-009` closure tests); stored trees and ratios are unchanged, only nested same-axis chains move by at most `(cells − 2) · gap` px; else "equal" is never pixel-equal.
- DECIDE env_import_in_platform=true because the importer must reproduce the resolver's own expansion rules (`${NAME}` only, `$$`, `~` in path items, a layer never sees its own entries); keeping it next to `resolve` and `EnvLayer::validate` gives one source of truth that `zt` and the daemon can reuse; else the Settings leaf would fork the schema rules.
- DECIDE env_import_never_executes=true because pasted text comes from READMEs and dotfiles and may hold `$(curl …)`; the importer tokenizes and translates only, and reports command substitution as an Error (bash runs only in the gate, on fixed fixtures, as the oracle); else a paste could run arbitrary code.
- DECIDE env_import_auto_secret=is_secret_like because the v1.2 env capture already treats `*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*API_KEY*` … as secrets; pasted keys go to the keychain by default and the user can clear the flag per row; else API keys pasted from a README would land in `settings.toml` in plain text.
- DECIDE theme_pin_in_settings_toml=true because `settings.toml` already holds `theme` (v1.0 `Settings.theme`) and the daemon reloads it on change; the switch writes that key instead of a second preference store; else a hand edit and the UI would disagree.
- DECIDE agentic_layout_pure_solver=true because computing optimal `(rows, cols)` grids and root splits as pure functions inside `zenterm-layout` lets both `zt layout optimize` and `zt grid auto` stay 100% deterministic, GPUI-free, and property-tested against squished-pane regressions (`4x33`); else layout heuristics drift in UI event handlers.
- DECIDE pty_inject_policy_default_off=true (updated v1.4.1, `V141_FIXES_AND_INJECT_SPEC.md` §1) because `term.allow_pty_inject` defaults to `false` (fail-closed) in `settings.toml`, requires explicit double-confirmation in Settings to enable, and is checked live on every UDS `zt.send` call (never reachable over in-band OSC); else either local agents cannot submit prompts when explicitly authorized or interactive shells are exposed by default.
- DECIDE nofile_auto_raise_via_rustix=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §2–§3.1) because macOS LaunchServices launches `.app` bundles with soft `RLIMIT_NOFILE = 256` (hitting `EMFILE` at ~35 panes) while `zenterm-config` already depends on safe `rustix::process` (`#![forbid(unsafe_code)]`); a graceful descending clamp (`target -> 16384 -> 10240 -> 4096`) raises soft FDs cleanly at startup with zero `unsafe` code; else extreme-scale sessions crash with `Too many open files`.
- DECIDE layout_iterative_on_linear=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.1) because recursive `LayoutNode` traversals risk stack overflow on deep unbalanced split chains and recomputing `cells()` per split made `compute_rects`/`dividers` O(N²) every frame; bottom-up iterative cell counts deliver O(N) stack-safe geometry with 100% bit-identical rects on every existing fixture.
- DECIDE block_view_visibility_hook_in_view_api=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.1) because `term`, `files`, `side-widgets`, and `hosts` all need `WindowShell` to suspend timers and drop render caches when panes leave the visible viewport without introducing `leaf -> leaf` imports; a default no-op `BlockView::set_visible` keeps every existing mock/implementor backward compatible.
- DECIDE synergy_schemas_versioned_json_zero_crate_coupling=true (2026-12-19, `V180_ZENPI_SYNERGY_SPEC.md` §3) because `zenterm` (GPUI desktop) and `zenpi` (zero-GPU TUI + headless agent) serve distinct audiences and live in separate repositories; exchanging `BentoLayoutSpec` v1, `AgentGraphSnapshot` v1, and `HeadlessAgentBridge` v1 as strictly bounded JSON/JSONL keeps both repos independently buildable while guaranteeing 1:1 layout and DAG parity.
- DECIDE agent_graph_partition_isolated_vs_dag=true (2026-12-19, `V180_ZENPI_SYNERGY_SPEC.md` §3.2) because forcing unrelated standalone agents into a sparse graph wastes screen space and confuses hierarchy; partitioning connected components strictly into `deg == 0` Independent Bento Cards and `|V| >= 2` Sugiyama Layered DAGs inside `zenterm-layout` ensures identical visual topology across `zenterm` GPUI, `zt dag` CLI, and `zenpi` TUI.
