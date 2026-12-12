```yaml
blueprint_id: files
role: leaf
same_name_gantt: blueprints/05_Leaf_HotCwdFiles_Widgets_Gantt.md
stable_id_pattern: "^FIL-[0-9]{3}$"
```

# Leaf Blueprint 3 — Hot-Window-Linked `files` Explorer, Zero-JS Native Preview & Side Widgets (`targets/files/`)

> **Role**: `leaf` (Isolated target under `targets/files/`. ZERO dependencies on or imports from sibling leaves `targets/term/` or `targets/chrome/`).
> **Mandate 1 (`DEC-05` Locked: "files应该联动当前热窗口的文件夹路径而不是次次从~/ 开始")**: Permanently eliminates WaveTerm's hardcoded `"file": "~"` defect by subscribing to `platform/crates/zenterm-cwd/` (`HotCwdChanged`) and reading local/SSH/WSL paths through `platform/crates/zenterm-fs/`.
> **Security & Craft (`DEC-02`, `DEC-04`)**: `#![forbid(unsafe_code)]` across all crates; canonical path containment & symlink-escape refusal; **zero raw HTML/JS execution** in Markdown/code preview; Zed/JetBrains-grade virtualized explorer with unmistakable `● Following <term>` vs `🔒 Pinned` header pill and Dark/Light golden screenshot gates.

## Goal

Deliver a blazing-fast, `#![forbid(unsafe_code)]` pure-Rust `files` explorer & preview leaf that ALWAYS resolves through the 5-level hot-CWD chain and live-follows the active terminal across local, SSH, and WSL sessions (`FIL-001`), previews/quick-edits code, Markdown, CSV, and images safely with zero Chromium/Monaco/JS (`FIL-002`), renders `50,000+`-file directories smoothly at `>= 60 fps` alongside lightweight optional `sysinfo`/`processviewer` side widgets (`FIL-003`), and passes exhaustive hot-CWD, path-traversal/XSS security, performance, and Dark/Light visual craft gates (`FIL-004`).

## Hot-Window `files` Behavioral & Security Invariants

1. **Zero-`~/` Open Rule**: Clicking `files`, pressing `Cmd+E`, or running `zt view` resolves strictly via `zenterm-cwd`'s 5-level chain (`focused term -> MRU term -> L2 tab/worktree root -> L1 workspace root -> ~` only if none exist).
2. **Live Follow ON by Default (`DEC-05`)**: `cd` in the hot terminal OR focusing another split terminal pane (including local ↔ SSH transitions!) updates `files` within `<= 100 ms` (local) / `<= 250 ms` (warm SSH) with **zero keyboard focus steal**.
3. **Smart Auto-Pin + Manual Pin + Bidirectional Actions**: Opening a file for preview/edit transitions to `AutoPinnedFile`; manual Pin enters `ManualPinned`; 1-click **Follow / Re-sync** snaps back immediately; **"cd hot terminal here"** uses shell-safe quoting and executes ONLY when hot term OSC 16162 `shell:state == "ready"`.
4. **Zero-Script Preview & Safe Mutations**: Pure-Rust `tree-sitter` + CommonMark/GFM renderer drops all raw HTML/script tags (zero XSS); all edits write via atomic `temp + fsync + rename` with symlink-escape & readonly checks; deletes route to OS trash by default.

## Checklist

- [x] [FIL-001] Build `zenterm-files-model` (`#![forbid(unsafe_code)]`): Hot-Window-Linked directory controller subscribed to `zenterm-cwd` (`HotCwdChanged`), implementing the 5-level zero-`~/` resolver, `<= 100 ms` debounced `Following` ↔ `AutoPinnedFile` ↔ `ManualPinned` state machine across local/SSH/WSL `zenterm-fs`, history back/forward, hidden-files toggle, column sorting, incremental fuzzy filter, background `git status` overlay (`M`/`A`/`?`), canonical-path-contained trash-first file mutations, and OSC-16162-`ready`-gated safe-quoted bidirectional `cd hot term here` / `open split term here` RPC actions
  - layer: L2
  - depends_on: [top#MST-001, top#MST-002, plt#PLT-001, plt#PLT-007]
  - owned_paths: targets/files/crates/zenterm-files-model/, verify/gates/gate_fil_hot_cwd_model.sh
  - oracle: verify/gates/gate_fil_hot_cwd_model.sh
  - tier: T1
  - budget: loc<3500
  - capability: [hot-cwd-bus, hardened-ssh-vfs, secure-uds-rpc-config, hot-cwd-files-model]
  - canon: [C-WAVE-WIDGETS, C-WAVE-PREVIEW]

- [x] [FIL-002] Build `zenterm-file-preview` (`#![forbid(unsafe_code)]`): zero-script pure-Rust preview & quick-edit engine (`tree-sitter` syntax highlighting for top 25 dev languages, inline quick-edit buffer with dirty indicator / `Cmd+S` atomic temp+fsync+rename save / external-modification conflict guard / readonly check, safe CommonMark+GFM Markdown renderer with TOC and **zero raw HTML/JS execution**, `1 MiB` streaming CSV table, safe raster/SVG decoder blocking external SVG fetches, and `10 MiB` binary/oversize hex+tail guard)
  - layer: L2
  - depends_on: [FIL-001]
  - owned_paths: targets/files/crates/zenterm-file-preview/, verify/gates/gate_fil_preview.sh
  - oracle: verify/gates/gate_fil_preview.sh
  - tier: T1
  - budget: loc<4000
  - capability: [hardened-ssh-vfs, native-file-preview]
  - canon: [C-WAVE-PREVIEW]

- [x] [FIL-003] Build `zenterm-files-view` & `zenterm-side-widgets` (`#![forbid(unsafe_code)]`): high-craft virtualized GPUI directory table powered by `zenterm-view-api::DesignTokens` (`O(visible_rows)` rendering for `50,000+` files, crisp filetype icons, `tabular-nums` right-aligned sizes/timestamps, git status badges, clickable pill breadcrumbs, unmistakable emerald **`● Following <term>`** vs amber **`🔒 Pinned`** header pill + 1-click Re-sync, inline `/` filter bar, clean line-numbered code & Markdown preview) implementing `BlockViewFactory` (`view = "preview"` / `"files"`), plus optional P1 lightweight `sysinfo` & `processviewer` widgets
  - layer: L3
  - depends_on: [FIL-002]
  - owned_paths: targets/files/crates/zenterm-files-view/, targets/files/crates/zenterm-side-widgets/, verify/gates/gate_fil_view.sh
  - oracle: verify/gates/gate_fil_view.sh
  - tier: T2
  - budget: loc<4500
  - capability: [view-api-design-tokens, tiling-layout-engine, virtualized-files-view]
  - canon: [C-WAVE-PREVIEW, C-WAVE-WIDGETS]

- [x] [FIL-004] Hot-CWD Files, Security & Visual Craft Closure Gate: automated E2E proofs via mock `HotCwdBus` + loopback SSH/SFTP verifying (a) opening `files` NEVER starts at `~/` when a terminal/tab/workspace exists, (b) hot-term `cd` syncs in `<= 100 ms` local / `<= 250 ms` SSH with zero focus steal, (c) local ↔ SSH split-pane focus hops seamlessly switch connection + dir, (d) file preview auto-pins and survives background `cd` while 1-click Re-sync restores follow, (e) `50,000`-file dir scrolls at `>= 60 fps`, (f) **adversarial security rejection** (`../../` traversal, symlink escape, Markdown `<script>` XSS, SVG external fetch, busy-PTY `cd` injection refusal against `learn#LRN-006` fixtures), `#![forbid(unsafe_code)]` check, and Dark/Light golden UI screenshots
  - layer: L3
  - depends_on: [FIL-003]
  - owned_paths: targets/files/tests/, verify/gates/gate_fil_closure.sh
  - oracle: verify/gates/gate_fil_closure.sh
  - tier: T2
  - budget: loc<2500
  - capability: [waveterm-security-fixtures, b3-gate-lib, files-leaf-closure]
  - canon: [C-WAVE-WIDGETS, C-WAVE-PREVIEW]
- [x] [FIL-005] Dual-Pane SFTP Transfer Mode, Transfer Queue & `chmod` Permissions UI (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §2.5, `DEC-10`): preserve Hot-CWD `● Following <term>` single-pane default (`⌘E`, `DEC-05`); add 1-click **Dual-Pane SFTP toggle** (`Local ↔ Remote` and `Remote ↔ Remote` across connected SSH hosts) in `zenterm-files-view` with drag-and-drop & directional copy actions, collapsible bottom **Transfer Queue** drawer (live progress, rate, pause/resume/cancel/retry, conflict policy), and right-click **`chmod` Permissions modal** (`rwx` grid + octal)
  - layer: L3
  - depends_on: [FIL-004, plt#PLT-015]
  - owned_paths: targets/files/crates/zenterm-files-model/src/, targets/files/crates/zenterm-files-view/src/, verify/gates/gate_fil_v15_sftp.sh
  - oracle: verify/gates/gate_fil_v15_sftp.sh
  - tier: T2
  - budget: loc<3200
  - est_loc: 1950
  - estimate_basis: files-model dual-pane controller + transfer queue state (~700) + files-view dual-pane layout + queue drawer + chmod modal (~950) + headless GPUI/SFTP tests (~300)
  - capability: [virtualized-files-view, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [FIL-006] Remote SSH Live Server Stats & Process Monitor (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §3.4): upgrade `SysinfoView` and `ProcessesView` (`zenterm-side-widgets`) to follow the active terminal's `ConnectionRef` via `HotCwdBus`, displaying remote host CPU/RAM/Disk/Network sparklines and remote process table over `zenterm-conn`'s throttled read-only SSH telemetry probe (zero remote agent required)
  - layer: L3
  - depends_on: [FIL-005, plt#PLT-016]
  - owned_paths: targets/files/crates/zenterm-side-widgets/src/, verify/gates/gate_fil_v16_remote_stats.sh
  - oracle: verify/gates/gate_fil_v16_remote_stats.sh
  - tier: T1
  - budget: loc<1800
  - est_loc: 850
  - estimate_basis: remote SysSource & ProcessProbe adapters (~350) + HotCwd connection switch & remote badge UI (~300) + tests & gate (~200)
  - capability: [virtualized-files-view, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-TERMIUS-SPEC]
- [x] [FIL-007] Scrollable Async Dual-Pane SFTP, Lazy SSH Auto-Connect, Live Transfer Polling, Endpoint Switcher & Remote Telemetry Cards (`blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md` §1–§3): add `ConnVfsFactory::with_auto_connect` lazy SSH opener; add `.overflow_y_scroll()` to both Dual-Pane SFTP panels, move SFTP directory refresh & transfer dispatch off the GPUI main thread, poll `TransferEngine` in `FilesView::tick` with automatic destination refresh on completion, add clickable Left/Right endpoint switcher (`Local` / connected SSH hosts for `Remote ↔ Remote`) and drag-and-drop between panes; render remote Disk/Network RX·TX/Load Avg cards in `SysinfoView` and `Host · <label>` remote badge in `ProcessesView`
  - layer: L3
  - depends_on: [FIL-006, plt#PLT-017]
  - owned_paths: targets/files/crates/zenterm-files-model/src/, targets/files/crates/zenterm-files-view/src/, targets/files/crates/zenterm-side-widgets/src/, verify/gates/gate_fil_v161_grill.sh
  - oracle: verify/gates/gate_fil_v161_grill.sh
  - tier: T2
  - budget: loc<2200
  - est_loc: 680
  - estimate_basis: ConnVfsFactory auto-connect (~80) + async dual-pane refresh/scroll/polling/switcher/DnD (~380) + Sysinfo Disk/Net/Load + Processes badge (~120) + tests & gate (~100)
  - capability: [virtualized-files-view, ssh-tunnels-sftp-engine]
  - canon: [C-ZT-V161-GRILL-SPEC]
- [x] [FIL-008] Visibility-Gated Side-View Polling (`blueprints/V170_EXTREME_SCALE_SPEC.md` §3.3): implement `BlockView::set_visible` on `FilesBlock`/`FilesView` (gating the 40 ms `POLL_INTERVAL` loop while hidden and catching up on `set_visible(true)`) and on `WidgetBlock`/`SysinfoView`/`ProcessesView` (suspending 1 s / 2 s telemetry sampling while hidden and refreshing immediately on becoming visible) so warm background tabs consume zero idle CPU
  - layer: L3
  - depends_on: [FIL-007, plt#PLT-018]
  - owned_paths: targets/files/crates/zenterm-files-view/src/, targets/files/crates/zenterm-side-widgets/src/, verify/gates/gate_fil_v170_scale.sh
  - oracle: verify/gates/gate_fil_v170_scale.sh
  - tier: T1
  - budget: loc<900
  - est_loc: 220
  - estimate_basis: FilesView/FilesBlock visible flag (~60) + SysinfoView/ProcessesView/WidgetBlock visible gate (~80) + unit tests & gate (~80)
  - capability: [virtualized-files-view, extreme-scale-runtime]
  - canon: [C-ZT-V170-SCALE-SPEC]

## Decisions

- DECIDE auto_pin_on_file_open=true because `DEC-05` locks live Follow by default for directory browsing while preventing a background `cd` from interrupting active file reading/editing; else users lose scroll position mid-edit.
- DECIDE zero_html_js_preview_engine=tree_sitter_plus_safe_cmark because rendering untrusted repository Markdown or SVG inside a WebView/Chromium engine opens XSS and SSRF vectors (`DEC-02`) and adds `> 200 MB` RAM; else pure-Rust GPUI text/vector layout renders code and docs in `< 5 MB` with zero script attack surface.
- DECIDE safe_cd_hot_term_requires_ready_prompt=true because injecting `cd` bytes into a busy PTY running `vim`/`python`/`claude` corrupts the running program; gating on OSC 16162 `shell:state == "ready"` plus shell-specific quoting keeps bidirectional navigation safe; else offer "Open split terminal here" when busy.
- DECIDE side_view_visibility_polling_gate=true (2026-12-12, `V170_EXTREME_SCALE_SPEC.md` §3.3) because `FilesView` (`40 ms`), `SysinfoView` (`1 s`), and `ProcessesView` (`2 s`) otherwise keep waking the UI/background executors even while mounted in warm background tabs; gating their loops on `BlockView::set_visible` yields zero idle overhead while immediately refreshing on tab switch.
