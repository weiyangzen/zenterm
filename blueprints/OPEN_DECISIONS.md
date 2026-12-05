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
