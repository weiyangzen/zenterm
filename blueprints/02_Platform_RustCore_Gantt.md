# 02_Platform_RustCore — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/02_Platform_RustCore_Blueprint.md` (`blueprint_id: plt`, `sha256: b498464d3b54fe63`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **13** | Accepted `[x]`: **13** | Submitted `[_]`: **0** | Open `[ ]`: **0** | Total Est LOC: **3,480**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L0` | `[x]` | `PLT-001` | Bootstrap pure-Rust Cargo workspace (`Cargo.toml`, `rust-toolchain.toml`, workspace `#![forbid(unsafe_code)]` lint + `clippy -D warnings` + `rustfmt`, `deny.toml` for `cargo-deny`/`cargo-audit`), shared `verify/lib/` oracle & security-audit helpers, and `platform/crates/zenterm-view-api/` defining `BlockViewFactory`, `BlockView`, `ShellHostApi`, `HotCwdSnapshot`, `TwoLayerChromeEvent`, and shared Dark/Light `DesignTokens` (surfaces, vibrancy hints, OKLCH workspace palette, hairlines, spacing, typography) | `loc<3000` | `[top#MST-001]` | `verify/gates/gate_plt_workspace.sh` |
| `L1` | `[x]` | `PLT-002` | Build clean-room `zenterm-core` & `zenterm-store` (`#![forbid(unsafe_code)]`): native Rust domain types (`EntityId`, `MetaMap`, `Window`, `Workspace` with Layer-1 canonical `root_path`/`connection`/`display_alias`/`accent`/`order`, `Tab` with Layer-2 `Main`/`TermTab`/`GitWorktree` kind + `worktree_root`/`branch`, `LayoutState`, `Block`, `Job`), backed by `0600` owner-only SQLite WAL (`rusqlite`, prepared statements only, zero legacy `waveterm.db` baggage per `DEC-06`) | `loc<3500` | `[PLT-001, top#MST-002]` | `verify/gates/gate_plt_store.sh` |
| `L1` | `[x]` | `PLT-003` | Build hardened `zenterm-wps`, `zenterm-rpc`, `zenterm-secrets`, & `zenterm-config`: wildcard-scoped PubSub (`*`/`**` + bounded ringbuffer), zero-TCP local IPC strictly via `0600` Unix Domain Socket + kernel `LOCAL_PEERCRED`/`SO_PEERCRED` UID verification, length-prefixed typed RPC framing (`postcard`/JSON) with bounded frame limits, OS Keychain (`security-framework`/`secret-service`) + `secrecy::SecretString` redaction, and `notify`-watched TOML/JSON config engine with `"file": "$HOT_CWD"` default | `loc<4500` | `[PLT-002]` | `verify/gates/gate_plt_rpc_config.sh` |
| `L1` | `[x]` | `PLT-004` | Build `zenterm-layout` (`#![forbid(unsafe_code)]`): zero-alloc-hot-path pure-Rust binary split tiling tree (`LayoutNode`, proportional flex ratios, H/V splits, swap, `Cmd+M` magnify/zoom, ephemeral block promotion, `focused_node_id_stack` MRU history, drag-split drop geometry, and deterministic action replay passing `learn#LRN-006` layout fixtures) | `loc<3500` | `[PLT-002]` | `verify/gates/gate_plt_layout.sh` |
| `L1` | `[x]` | `PLT-005` | Build `zenterm-cwd` (`#![forbid(unsafe_code)]`, **Hot-Window CWD & Connection Resolution Bus**): tracks per-window/workspace/tab focused & MRU terminal `(connection, cwd, git_branch, source_kind)` from OSC 7, OSC 16162, `zenterm-sh`, and OS process-CWD fallbacks; enforces the deterministic 5-level zero-`~/` resolution chain (`focused term -> MRU term -> L2 tab/worktree root -> L1 workspace root -> ~` only if none exist) and emits debounced (`<= 50 ms`) `HotCwdChanged` events | `loc<2500` | `[PLT-003, PLT-004]` | `verify/gates/gate_plt_hot_cwd.sh` |
| `L1` | `[x]` | `PLT-006` | Build hardened `zenterm-conn` & `zenterm-fs`: multiplexed `russh` + `russh-sftp` SSH connection manager (`~/.ssh/config`, strict `known_hosts` SHA-256 verification failing closed on MITM mismatch, TOFU callback, agent-forwarding OFF by default, keepalive/reconnect, WSL2 bridge) and canonical-path-contained async `VfsProvider` (`stat`, `read_dir`, `read_file`, atomic temp+fsync+rename `write_file`, `rename`, trash-first `remove`, `mkdir`, `watch`, `realpath`, symlink-loop & `O_NOFOLLOW` escape guards) | `loc<4500` | `[PLT-003]` | `verify/gates/gate_plt_conn_fs.sh` |
| `L1` | `[x]` | `PLT-007` | Build `zenterm-srv` headless daemon runtime and pass Platform Core Parity + Adversarial Security Gate against `learn#LRN-006` fixtures (proving ZERO listening TCP ports via `lsof`/socket audit, `0600` UDS + UID mismatch rejection, `cargo-deny`/`cargo-audit` zero findings, SSH MITM host-key rejection, `../../` & symlink VFS escape rejection, zero secret strings in logs, layout replay parity, and 5-level hot-CWD state machine) | `loc<3500` | `[PLT-002, PLT-003, PLT-004, PLT-005, PLT-006]` | `verify/gates/gate_plt_daemon_parity.sh` |
| `L1` | `[x]` | `PLT-008` | Layered environment variables in the platform (`blueprints/ENV_SETTINGS_SPEC.md` §2–§6): `zenterm-config::env` (`EnvLayer`/`EnvOp` schema + validation + protected names, deterministic GLOBAL → TAB(L1) → PAGE(L2) `resolve` with `${VAR}`/`~` expansion, unset, prepend/append, secret lookup and `InvalidLayer`/`MissingSecret` warnings, comment-preserving atomic `0600` `write_global` via `toml_edit`, `Settings.env`), `zenterm-view-api` `EnvOverride` + never-serialized `BlockSpec.env`, TAB/PAGE layers in `workspace.meta["env"]`/`tab.meta["env"]`, env secrets in `zenterm-secrets` (`dev.zenkit.zenterm.env`, deleted with their workspace/tab), and daemon RPC `env.get`/`env.set`/`env.explain` in `zenterm-srv` with secrets masked everywhere | `loc<3000` | `[PLT-007]` | `verify/gates/gate_plt_env.sh` |
| `L1` | `[x]` | `PLT-009` | Bento-box sizing engine in `zenterm-layout` (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.2): `LayoutAction::Balance { node: Option<NodeId> }` (equal cells per same-axis chain, idempotent, other chains untouched), `LayoutState::dividers(bounds, gap)` (one divider per split: node, axis, gutter rect, chain extent), `ratio_at(node, pointer, bounds, gap)` and `snap_lines(node, bounds, gap)` (`k / n` chain equalisers + own midpoint), proportional `Add { block, target, dir }` (new cell `1 / n` of its chain, others scaled) / `Close { block }` (freed extent shared proportionally, MRU then first-block focus) / `Place { block }` (WaveTerm grid fill: up to 5 columns, then split the column with fewest rows) per §2.2 item 3 of §1; `Insert` / `Remove` replay semantics unchanged so `learn#LRN-006` fixtures still produce identical trees; gap-aware split geometry (a split's ratio divides its chain's content, the extent without the gutters inside the chain, so equal shares are equal pixels at any depth and snap lines, balance and `ratio_at` agree; a two-pane split is unchanged) | `800 / loc<1500` | `[PLT-008]` | `verify/gates/gate_plt_bento.sh` |
| `L1` | `[x]` | `PLT-010` | Bash paste import for env layers (`blueprints/V131_ENV_PASTE_SPEC.md` §2.1): `zenterm_config::env::import` — `parse_bash(src) -> Import { vars, diagnostics }` (no process started): `export` / `declare -x` / `NAME=` / `NAME+=` / `unset` / `export -n`, quoting (single, double, `$'…'`, backslash, `\`-newline), `;`, trailing comments, `# @global|@tab|@page` layer markers; translation to the layer schema (`$X` → `${X}`, literal `$` → `$$`, `~`, self reference → prepend / append, repeats composed like bash, same-layer references substituted); `is_secret_like` auto-secret; line-level lint codes (Error drops only its statement, Warning skips non-env commands); `Import::for_layer`, `EnvLayer::to_bash` with `parse_bash(to_bash(l)) == l` | `1,100 / loc<2500` | `[PLT-008]` | `verify/gates/gate_plt_env_import.sh` |
| `L1` | `[x]` | `PLT-011` | Theme preference in the platform (`blueprints/V131_ENV_PASTE_SPEC.md` §2.3): `zenterm_config::write_theme(dir, Option<ThemeMode>)` (rewrites only the top-level `theme` key of `settings.toml` with `toml_edit`, removes it for System, comments and other keys kept, temp file + rename, 0600) and `read_theme_pin(dir) -> Option<ThemeMode>` (None when the key is absent or the file unreadable); `HostRequest::SetTheme(Option<ThemeMode>)` in `zenterm-view-api` so block views (Settings) can ask the shell to switch | `250 / loc<800` | `[PLT-010, top#MST-008]` | `verify/gates/gate_plt_theme.sh` |
| `L1` | `[x]` | `PLT-012` | Agentic layout CRUD, root-split, atomic grid, optimal geometry solver & sync UDS ack (`blueprints/V14_ZT_AGENTIC_LAYOUT_SPEC.md` §2.1): `zenterm-view-api` adds `Placement::{SplitRootDown, SplitRootRight}`, optional `target_block`/`tab_id`/`tab_title` on block open, `HostRequest::{OpenGrid, LayoutOp(Move|Swap|Resize|Balance|Optimize), TabOp(New|Focus|Close)}`; `zenterm-layout` adds `LayoutAction::AddRoot { block, dir }`, `LayoutAction::TileGrid { blocks, rows, cols }` (strictly equal `1/r` and `1/c` bento shares), pure deterministic `optimize_grid_dims(n, viewport_px, cell_px, opts) -> GridPlan` (maximizing readable area + aspect fit while penalizing `cols < min_cols` / `rows < min_rows`), and serializable `LayoutSnapshot` (nodes, axes, shares, pixel rects); `zenterm-srv` extends UDS `zt` responses to return structured `block_id(s)` / `tab_id` / `layout` payloads | `950 / loc<2200` | `[PLT-009, PLT-011]` | `verify/gates/gate_plt_agentic_layout.sh` |
| `L1` | `[x]` | `PLT-013` | Font fallback config & fail-closed PTY injection security switch contract (`blueprints/V141_FIXES_AND_INJECT_SPEC.md` §2.1): `zenterm-config` adds `Settings.font_fallbacks: Vec<String>` (validated) and `TermSettings.allow_pty_inject: bool` (default `false`) plus atomic `0600` TOML-preserving `write_pty_inject` / `read_pty_inject`; `zenterm-view-api` adds `Typography.mono_fallbacks`, `BlockCommand::InjectInput { text, enter }`, and `HostRequest::SetPtyInject(bool)`; `zenterm-srv` enforces fail-closed gating on synchronous UDS `zt.send` (refusing when `read_pty_inject(&config_dir) == false`) | `380 / loc<1200` | `[PLT-012]` | `verify/gates/gate_plt_v141.sh` |

```mermaid
flowchart LR
    PLT_001["PLT-001 [x]"]
    PLT_002["PLT-002 [x]"]
    PLT_003["PLT-003 [x]"]
    PLT_004["PLT-004 [x]"]
    PLT_005["PLT-005 [x]"]
    PLT_006["PLT-006 [x]"]
    PLT_007["PLT-007 [x]"]
    PLT_008["PLT-008 [x]"]
    PLT_009["PLT-009 [x]"]
    PLT_010["PLT-010 [x]"]
    PLT_011["PLT-011 [x]"]
    PLT_012["PLT-012 [x]"]
    PLT_013["PLT-013 [x]"]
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
    PLT_008 --> PLT_009
    PLT_008 --> PLT_010
    PLT_010 --> PLT_011
    PLT_009 --> PLT_012
    PLT_011 --> PLT_012
    PLT_012 --> PLT_013
```
