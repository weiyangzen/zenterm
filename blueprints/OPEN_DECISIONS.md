# Zenterm Decisions Ledger (`DEC-01..DEC-08`)

> **Status**: `DEC-01..DEC-06` **LOCKED** by operator (`2026-12-05`); `DEC-07..DEC-08` frozen at their recommended defaults by `MST-001` (`blueprints/canon/frozen_decisions.md`).
> **Execution Status**: **STARTED 2026-12-05** (operator go-ahead: "沿着最新blueprint把zenterm做完"). Progress lives in the blueprints and their Gantt projections.

---

## DEC-01 — Repository Visibility & Upstream Handling — **[LOCKED: Clean-Room Private Pure-Rust Repo]**

- **Operator Ruling**: *"全部私有，我会大幅度refactor到rust，啥都不保留上游的直接做一个就好了"*
- **Locked Policy**:
  - `zenkit-labs/zenterm` is a **100% private, clean-room pure-Rust repository** at `/Users/mac/Github/zenterm`.
  - **ZERO upstream WaveTerm Go/Electron/React files or git history are retained inside `zenkit-labs/zenterm`**.
  - The 1:1 `learn` phase reads strictly from an **external read-only reference checkout** (`~/.cache/zenterm-ref/waveterm` pinned to `wavetermdev/waveterm` `v0.14.6-beta.1` `2583a631`) and `/Users/mac/_from_50.14/Github/zenpi` (`833c508`) so behavioral invariants are captured cleanly without polluting `zenterm`.

---

## DEC-02 — Rust Architecture, UI Renderer, Performance & Security — **[LOCKED: Pure Rust GPUI + Performance & Security First]**

- **Operator Ruling**: *"主打性能 和 安全，剩下你说"*
- **Locked Stack & Non-Negotiable Architecture**:
  - **UI & GPU Engine**: **100% Pure Rust `GPUI` (Metal / Vulkan / DX12) + `alacritty_terminal` core + lock-free PTY→VT ringbuffer**. Zero Electron, zero Chromium, zero Node.js, zero WebView, zero JS/TS runtime.
  - **Performance Envelope**: `<= 100 ms` cold start to prompt, `<= 45 MB` idle RSS, `<= 4 ms` key-to-photon p95 @ 120 Hz, `100 MB` flood `< 1.0 s` with zero UI freeze, `<= 100 ms` local hot-CWD sync, `<= 6 MB` stripped static `musl` `zenterm-sh`.
  - **Security-By-Design Envelope**:
    1. `#![forbid(unsafe_code)]` workspace default; `unsafe` quarantined solely inside audited thin OS-boundary shims (`pty` ioctl, `proc_pidinfo`, OS Keychain FFI).
    2. **Zero localhost TCP/HTTP listeners**: local daemon IPC strictly over `0600` owner-only Unix Domain Socket + OS `LOCAL_PEERCRED` / `SO_PEERCRED` UID verification.
    3. **Terminal Escape-Sequence Hardening**: OSC 52 clipboard cap `<= 64 KiB` + hard block on `?` readback queries; OSC 8 scheme allowlist (`https`/`http`/`mailto`/`file` w/ confirm) + control-char strip + hover URL preview; CSI `21t`/`18t` title/size leak block; bracketed-paste `\x1b[201~` spoof stripping + dangerous multi-line paste confirmation guard.
    4. **SSH & Secret Hardening**: `russh` strict `known_hosts` SHA-256 host-key check (fail-closed on MITM mismatch), SSH agent forwarding OFF by default, OS Keychain + `secrecy::SecretString` (zero plaintext secrets on disk or logs).
    5. **Zero-Script Preview & Safe VFS**: Pure-Rust `tree-sitter` + CommonMark/GFM renderer with **zero raw HTML/JS execution**; canonical path containment & symlink-escape guards on all VFS writes/deletes.
    6. **Supply-Chain CI**: `Cargo.lock` pinned + `cargo-deny` (RustSec advisories + licenses + banned crates) + `cargo-audit` blocking gates.

---

## DEC-03 — Feature Cut Line Under Mandate 3 ("主体还是term") — **[LOCKED: Strict Term-First]**

- **Operator Ruling**: *"行吧"*
- **Locked Scope**:
  - **Keep (P0)**: Native GPU Terminal (local/SSH/WSL + durable shell jobs + OSC 7/52/8/133/16162 + shell integration + `zenterm-sh` CLI), Two-Layer Chrome Tab Bar (`zenpi`-style), Hot-CWD-Linked `files` Explorer & Native Preview/Quick-Edit, Binary Tiling Layout, Config/Themes/Keybindings.
  - **Keep (P1 Lightweight Optional)**: `sysinfo` (CPU/RAM sparkline) & `processviewer` (process table + signal).
  - **Permanently Dropped**: `tsunami/` VDOM app builder, Wave Cloud AI / chat sidebar (terminal natively runs `claude`/`codex`/`zenpi`/`opencode` with OSC 16162 badges), Telemetry / Onboarding, Chromium `webview` block.

---

## DEC-04 — Layer-2 Chrome Tab Semantics & Visual Craft — **[LOCKED: Unified Term + Worktree Tabs, High Visual Craft]**

- **Operator Ruling**: *"行 做漂亮点"*
- **Locked Design**:
  - Layer 1 (`34 px`, traffic-light aligned): Workspaces/Folders with macOS frosted-glass vibrancy, semantic accent dot, display alias, `tabular-nums` `!N` attention badge, drag-reorder, `[+]` folder/SSH picker, `[×]` single-workspace close + last-workspace safe quit.
  - Layer 2 (`30 px`, connected Chrome sub-strip `└`): Supports **both** lightweight **Terminal Tabs** (`[+]`/`Cmd+T`) AND first-class **`git worktree` Tabs** (`[+wt]`/`Cmd+Shift+T`, `.zenterm-worktrees/<name>`, branch pill, dirty-tree close guard).
  - Visual polish enforced mechanically via shared design tokens (`platform/crates/zenterm-view-api/`) + Dark/Light GPUI golden screenshot gates in `CHR-004`, `FIL-004`, and `MST-004`.

---

## DEC-05 — Hot-Window-Linked `files` Sync Policy — **[LOCKED: Live Follow Default + Smart Auto-Pin]**

- **Operator Ruling**: *"是啊"*
- **Locked State Machine**:
  - Initial open ALWAYS resolves via the 5-step hot-CWD chain (never defaults to `~/` when a terminal/tab/workspace exists).
  - Live `Following` ON by default across local & SSH/WSL (`<= 100 ms` local / `<= 250 ms` warm SSH, **zero focus steal**).
  - Opening a file to preview/edit triggers `AutoPinnedFile`; manual Pin toggle enters `ManualPinned`; 1-click **Follow / Re-sync** restores live sync; bidirectional `cd hot term here` gated on OSC 16162 `shell:state == "ready"`.

---

## DEC-06 — Clean-Room Data Schema & CLI Naming — **[LOCKED: Clean Break From WaveTerm Legacy]**

- **Derived from `DEC-01` Ruling** (*"啥都不保留上游的直接做一个就好了"*):
  - Clean-room `~/.config/zenterm/` and `0600` SQLite WAL store designed natively for Two-Layer Workspaces/Tabs + Layouts + Blocks + Jobs — **no legacy `waveterm.db` schema migration baggage**.
  - Primary helper CLI binary is `zenterm-sh` (with short shell alias `zt` inside Zenterm shells; clean typed protocol without legacy Go JSON quirks).

---

## DEC-07 — Cross-Platform Delivery Order — **[LOCKED DEFAULT via MST-001 freeze]**

- **Recommended Default**: macOS ARM64 primary (`Metal` + vibrancy + traffic lights + `proc_pidinfo`) + Linux `musl` (`x86_64`/`aarch64`) static `zenterm-sh` remote binaries in v1.0; Linux desktop (Wayland/X11 + Vulkan) verified in CI; Windows ConPTY/DX12 abstracted behind platform traits as Tier-2.

---

## DEC-08 — Lean 4 Formal Verifier (`b3elean`) Policy — **[LOCKED DEFAULT via MST-001 freeze]**

- **Recommended Default**: `B3_FORMAL_VERIFIER=off` on local M1 Ultra (Lean `v4.34.0` not installed); full `b3ehive v3.0.0` Python `validate stack|boundaries|export-ir` + `strict_disjoint` runs on every gate. Optional `b3elean --cert` activates automatically if Lean `v4.34.0` is provisioned.

---

## DEC-09 — Termius Replacement Main UI Architecture (`DIFF-01`) — **[LOCKED: Term-First Canvas + Hosts/Tunnels/Snippets Views + `⌘K` Quick Connect]**

- **Operator Ruling (`2026-12-09`)**: Approved keeping Zenterm's terminal-first main canvas & two-layer Chrome Tab Bar while adding dedicated **Hosts / Tunnels / Snippets** panels (Widget Rail + full/side toggle), **`⌘K` Command Palette & Quick Connect**, and upgrading Layer-1 `[+]` to open either a Local Folder or an SSH Host/Quick Connect workspace.
- **Why**: Preserves instant local-coding & git-worktree ergonomics while delivering Termius-grade multi-host discoverability for 50–500 servers.

---

## DEC-10 — SFTP Interaction Model (`DIFF-02`) — **[LOCKED: Hot-CWD Single-Pane Default + 1-Click Dual-Pane SFTP Mode]**

- **Operator Ruling (`2026-12-09`)**: Keep Zenterm's Hot-CWD live-following `files` explorer (`DEC-05`) as the default `⌘E` view, and add a **1-click Dual-Pane SFTP mode toggle** (`Local ↔ Remote` and `Remote ↔ Remote`) plus a collapsible **Transfer Queue** (progress/pause/cancel/retry) and **`chmod` Permissions modal**.

---

## DEC-11 — Cross-Device Vault Sync & Data Sovereignty (`DIFF-03`) — **[LOCKED: 100% Local-First + BYO Encrypted `.ztvault` Sync]**

- **Operator Ruling (`2026-12-09`)**: Stay 100% local-first with zero mandatory cloud account or subscription wall; provide single-file AEAD-encrypted **`.ztvault`** export/import/CRDT-merge (Argon2id + AES-256-GCM) so users can sync via iCloud Drive, private Git, Syncthing, or S3 while keeping local secrets inside OS Keychain (`zenterm-secrets`).

---

## DEC-12 — SSH Engine & `~/.ssh/config` Source of Truth (`DIFF-04`) — **[LOCKED: Pure-Rust `russh` Primary + Live `~/.ssh/config` Interop + OpenSSH Fallback]**

- **Operator Ruling (`2026-12-09`)**: Use pure-Rust `russh` as the primary multiplexed engine (enabling live SFTP, `-L`/`-R`/`-D` port forwarding, multi-hop `ProxyJump`, 2FA UI, and Hot-CWD), while continuously discovering `~/.ssh/config` (including `Include`), supporting 1-click export back into `~/.ssh/config` so CLI `git`/`rsync`/`scp` never drift, and offering a per-host **system OpenSSH fallback** toggle for exotic `ProxyCommand` workflows.

---

## DEC-13 — Autocomplete, Password Fill & AI Boundary (`DIFF-05`) — **[LOCKED: No Built-In AI Sidebar / No Silent Probing; `⌘K` Palette + Explicit Fill Only]**

- **Operator Ruling (`2026-12-09`)**: Keep `DEC-03` (zero built-in AI chat sidebar — native `claude`/`codex`/`omp` remain first-class), never silently probe remote shells for inline popups or silently auto-inject passwords on output regexes (T-05/T-07 intact); deliver **`⌘K` global palette** and **explicit user-triggered** credential/snippet insertion.

---

## DEC-14 — Multi-Protocol Channel Roadmap (`DIFF-06`) — **[LOCKED: P0 SSH+Local → P1 Serial+Mosh+Telnet → P2 Cloud/Containers/WSL2]**

- **Operator Ruling (`2026-12-09`)**:
  - **P0 (`v1.5.0`)**: Full SSH (multi-hop, proxies, tunnels, 2FA, certs/FIDO2, SFTP) + Local.
  - **P1 (`v1.6.0`)**: Pure-Rust **Serial** (RS-232/USB-TTL baud/parity/flow), **Mosh** (`mosh-client` wrapper), and **Telnet** (mandatory red cleartext security badge).
  - **P2 (`v2.0.0`)**: Windows WSL2 VFS, read-only AWS EC2/DigitalOcean dynamic host sync, Docker/Kubernetes exec, and Tailscale discovery.

---

## DEC-15 — Multi-Host Operations & Workspace Templates (`DIFF-07`) — **[LOCKED: Host Group → Bento Grid + Reusable Templates + Broadcast Input]**

- **Operator Ruling (`2026-12-09`)**: Unify Termius multi-host workflows with Zenterm's Bento grid: support **"Open Group in Bento Grid"**, saving/relaunching **Workspace Templates** via GUI, `⌘K`, and `zt template`, and **Broadcast Input** across selected panes with high-contrast anti-accident borders.

---

## DEC-16 — Long-Term Mobile & Team Vault Roadmap (`DIFF-08`) — **[LOCKED: Desktop P0/P1 First, Mobile iOS/Android & E2EE Team Vaults On Roadmap (`v3.0.0`)]**

- **Operator Ruling (`2026-12-09`)**: Both **iOS/Android mobile apps** and **Team Vaults (RBAC / E2EE sharing)** are explicitly included in the long-term roadmap (`v3.0.0`).
- **Day-1 Architectural Constraint (`v1.5.0`)**: `zenterm-vault` and `zenterm-conn` MUST be pure-Rust, UI-free, UniFFI-ready crates from `PLT-014`/`PLT-015`, using `vault_id`, UUIDv7 IDs, CRDT `(updated_ms, rev, deleted_ms)` tombstones, and per-vault envelope encryption (DEK wrapped by KEK) so mobile apps and self-hostable E2EE Team Vault sync plug in later with zero schema rewrite.

---

## DEC-17 — `Freeform / Preset / Dashboard` Page Mode Redesign (`b3ehive v3.3`) — **[OPEN FOR DISCUSSION]**

- **Status (`2026-12-22`, `v1.8.2`)**: The top-right floating `Freeform | Preset | Dashboard` switcher pill has been hidden in `v1.8.2` because (1) it directly overlapped the top-right pane's `×` close button (blocking closing panes opened from the right widget rail), and (2) the three-mode interaction model has unresolved scope, slot-binding, overlay, and state-authority conflicts.
- **Discussion Blueprint**: See [`blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md`](V182_B3EHIVE_V33_MODES_DISCUSSION.md) for the full 5-flaw forensic audit and structured **Q1–Q4** options (`Dashboard` scope, `Preset` as one-shot `LayoutState` templates vs persistent slots, non-overlapping chrome placement, and `zenpi` synergy continuity).
- **Guardrail Active Until Locked**: Persisted tabs loaded from `zenterm.db` default cleanly to `PageViewMode::Freeform` so no user is trapped in a hidden mode; underlying `zenterm-layout` preset math and `zt agents` / `zt dag` CLI contracts remain intact.

---

## DEC-18 — Layer-2 PAGE Strip Permanently Flush-Left (`v1.8.3`, `CHR-024`) — **[LOCKED: Flush Left, Zero L1-Tab Indentation]**

- **Operator Ruling (`2026-12-30`)**: *"zenterm 的page层左侧应该贴着左边而不是 对齐上方tab"*
- **Locked Policy**:
  - Layer 2 (the `30 px` PAGE strip) permanently starts flush-left at `m.l2_tabs_leading()` (`8 px`, symmetrical with `inset_trailing = 8 px`, leaving `2 px` leading room for the `6 px` concave flare of active `Main` with zero clipping).
  - The Layer-1 dot-tracking indentation and `└` connector are retired; the connected active Layer-1 card silhouette (`p.l2` fill with concave flares) parents the Layer-2 strip without shifting PAGE tabs horizontally when switching Layer-1 TABs.
  - Supersedes the L2-indent clause in `DEC-04` while preserving `34 px + 30 px` dual-row height, `Main` pin, worktree tabs, inline rename (`CHR-019`), and click-drag safety (`CHR-021`).

---

## DEC-19 — First-Class `zenterm` Verification of `zenpi` on `192.168.50.168` DeepSeek & GPT Models (`v1.8.3`, `TRM-017`, `MST-021`) — **[LOCKED: Dual Hermetic + Live Probe]**

- **Operator Ruling (`2026-12-30`)**: *"zenterm 需要 能够测试 zenpi 里面跑 50.168的 deepseek 和 gpt 系列模型的正常表现"*
- **Locked Policy**:
  - Upgrade `HeadlessAgentHandle` (`TRM-017`) to natively parse real `zenpi` v2 nested `{"type":"event","event":{...}}` streams and terminal `{"type":"response",...}` replies, auto-assign request IDs, and scrub any API keys / bearer tokens from retained rings.
  - Ship `zenterm-desktop --probe zenpi-models` (`MST-021`) testing real `zenpi` inside BOTH `ZenpiBridge` (headless JSONL) AND a real Zenterm PTY/VT `TermBlockView` across both **DeepSeek** (`chat_completions`: `deepseek-flash`, `deepseek-v4-pro`) and **GPT/Codex** (`responses`: `gpt-6.3-astra`, `gpt-6.2-sol`) families — deterministic loopback by default in CI, and live `192.168.50.168:18080` verification under `ZT_ZENPI_50168_LIVE=1` with zero credentials written to disk or logs.

## DEC-20 — Tiered Pin, Push-to-Back & Same-Tier Mouse Reorder (`TAB`, `PAGE`, `Grid`) (`LOCKED 2026-12-30`)
- **Decision**: Support AGY-GUI-style pinning at all three levels (`TAB` / Layer-1 Workspace, `PAGE` / Layer-2 Tab, and `Grid` / Pane), plus non-destructive **Push-to-Back** (`推到最后`, moving a TAB or non-Main PAGE to the very end without archiving or killing panes) while preserving full **same-tier mouse drag reordering** (`同级别之间依然是可以鼠标调整位置`): pinned items drag freely among pinned peers, normal items drag freely among normal peers, and `Main` stays locked at PAGE index `0`.
- **Persistence**: Stored in existing JSON `meta` maps (`pinned` on `Workspace`/`Tab`, `grid:pinned` on `Block`) with zero SQLite schema version bump and full downgrade compatibility.

## DEC-21 — Per-PAGE Pane Minimize/Restore Dock & Pinned-First One-Click Optimize (`LOCKED 2026-12-30`)
- **Decision**: Persist per-tab `minimized: Vec<BlockId>` inside `LayoutState` (disjoint from `root` and `ephemeral`). Minimizing hides a pane from the split tree with zero PTY restart and reveals a compact `30 px` bottom **Minimized Panes Dock** with `#N · title` 1-click Restore pills (keeping the PAGE alive even if all panes are minimized). One-click **Optimize Grid Layout** (right widget rail, Command Palette, `zt layout optimize`) tiles all **visible (non-minimized)** panes stably ordered as **`[pinned panes] ++ [normal panes]`** without disturbing minimized panes or restarting PTYs.

## DEC-22 — Self-Maintained `#N` Grid IDs, Right-Sidebar Call-for-Grid & Multi-OS `v1.8.4` Release (`LOCKED 2026-12-30`)
- **Decision**: Assign every pane a globally unique, monotonic positive integer grid number (`grid:num` persisted in `blocks.meta`, displayed as `#N` in pane headers and minimized pills, backfilled lazily for existing rows). Add a right-sidebar **Call for Grid** drawer (`#` icon) to search or enter `#N` and move that grid from any other PAGE/TAB into the current PAGE with zero PTY restart (`Store::move_block_to_tab` + `LayoutAction::RemoveFromTab`). Ship `v1.8.4` across all three OSes: macOS Apple Silicon (`build_release.sh`), Linux `x86_64` (`release-linux.yml`), and Windows `x86_64` (`release-windows.yml`).
