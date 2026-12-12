# 05_Leaf_HotCwdFiles_Widgets — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/05_Leaf_HotCwdFiles_Widgets_Blueprint.md` (`blueprint_id: files`, `sha256: 8ad01ce756ac363f`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **8** | Accepted `[x]`: **8** | Submitted `[_]`: **0** | Open `[ ]`: **0** | Total Est LOC: **3,700**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L2` | `[x]` | `FIL-001` | Build `zenterm-files-model` (`#![forbid(unsafe_code)]`): Hot-Window-Linked directory controller subscribed to `zenterm-cwd` (`HotCwdChanged`), implementing the 5-level zero-`~/` resolver, `<= 100 ms` debounced `Following` ↔ `AutoPinnedFile` ↔ `ManualPinned` state machine across local/SSH/WSL `zenterm-fs`, history back/forward, hidden-files toggle, column sorting, incremental fuzzy filter, background `git status` overlay (`M`/`A`/`?`), canonical-path-contained trash-first file mutations, and OSC-16162-`ready`-gated safe-quoted bidirectional `cd hot term here` / `open split term here` RPC actions | `loc<3500` | `[top#MST-001, top#MST-002, plt#PLT-001, plt#PLT-007]` | `verify/gates/gate_fil_hot_cwd_model.sh` |
| `L2` | `[x]` | `FIL-002` | Build `zenterm-file-preview` (`#![forbid(unsafe_code)]`): zero-script pure-Rust preview & quick-edit engine (`tree-sitter` syntax highlighting for top 25 dev languages, inline quick-edit buffer with dirty indicator / `Cmd+S` atomic temp+fsync+rename save / external-modification conflict guard / readonly check, safe CommonMark+GFM Markdown renderer with TOC and **zero raw HTML/JS execution**, `1 MiB` streaming CSV table, safe raster/SVG decoder blocking external SVG fetches, and `10 MiB` binary/oversize hex+tail guard) | `loc<4000` | `[FIL-001]` | `verify/gates/gate_fil_preview.sh` |
| `L3` | `[x]` | `FIL-003` | Build `zenterm-files-view` & `zenterm-side-widgets` (`#![forbid(unsafe_code)]`): high-craft virtualized GPUI directory table powered by `zenterm-view-api::DesignTokens` (`O(visible_rows)` rendering for `50,000+` files, crisp filetype icons, `tabular-nums` right-aligned sizes/timestamps, git status badges, clickable pill breadcrumbs, unmistakable emerald **`● Following <term>`** vs amber **`🔒 Pinned`** header pill + 1-click Re-sync, inline `/` filter bar, clean line-numbered code & Markdown preview) implementing `BlockViewFactory` (`view = "preview"` / `"files"`), plus optional P1 lightweight `sysinfo` & `processviewer` widgets | `loc<4500` | `[FIL-002]` | `verify/gates/gate_fil_view.sh` |
| `L3` | `[x]` | `FIL-004` | Hot-CWD Files, Security & Visual Craft Closure Gate: automated E2E proofs via mock `HotCwdBus` + loopback SSH/SFTP verifying (a) opening `files` NEVER starts at `~/` when a terminal/tab/workspace exists, (b) hot-term `cd` syncs in `<= 100 ms` local / `<= 250 ms` SSH with zero focus steal, (c) local ↔ SSH split-pane focus hops seamlessly switch connection + dir, (d) file preview auto-pins and survives background `cd` while 1-click Re-sync restores follow, (e) `50,000`-file dir scrolls at `>= 60 fps`, (f) **adversarial security rejection** (`../../` traversal, symlink escape, Markdown `<script>` XSS, SVG external fetch, busy-PTY `cd` injection refusal against `learn#LRN-006` fixtures), `#![forbid(unsafe_code)]` check, and Dark/Light golden UI screenshots | `loc<2500` | `[FIL-003]` | `verify/gates/gate_fil_closure.sh` |
| `L3` | `[x]` | `FIL-005` | Dual-Pane SFTP Transfer Mode, Transfer Queue & `chmod` Permissions UI (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §2.5, `DEC-10`): preserve Hot-CWD `● Following <term>` single-pane default (`⌘E`, `DEC-05`); add 1-click **Dual-Pane SFTP toggle** (`Local ↔ Remote` and `Remote ↔ Remote` across connected SSH hosts) in `zenterm-files-view` with drag-and-drop & directional copy actions, collapsible bottom **Transfer Queue** drawer (live progress, rate, pause/resume/cancel/retry, conflict policy), and right-click **`chmod` Permissions modal** (`rwx` grid + octal) | `1,950 / loc<3200` | `[FIL-004, plt#PLT-015]` | `verify/gates/gate_fil_v15_sftp.sh` |
| `L3` | `[x]` | `FIL-006` | Remote SSH Live Server Stats & Process Monitor (`blueprints/V15_TERMIUS_REPLACE_SPEC.md` §3.4): upgrade `SysinfoView` and `ProcessesView` (`zenterm-side-widgets`) to follow the active terminal's `ConnectionRef` via `HotCwdBus`, displaying remote host CPU/RAM/Disk/Network sparklines and remote process table over `zenterm-conn`'s throttled read-only SSH telemetry probe (zero remote agent required) | `850 / loc<1800` | `[FIL-005, plt#PLT-016]` | `verify/gates/gate_fil_v16_remote_stats.sh` |
| `L3` | `[x]` | `FIL-007` | Scrollable Async Dual-Pane SFTP, Lazy SSH Auto-Connect, Live Transfer Polling, Endpoint Switcher & Remote Telemetry Cards (`blueprints/V161_TERMIUS_GRILL_HARDENING_SPEC.md` §1–§3): add `ConnVfsFactory::with_auto_connect` lazy SSH opener; add `.overflow_y_scroll()` to both Dual-Pane SFTP panels, move SFTP directory refresh & transfer dispatch off the GPUI main thread, poll `TransferEngine` in `FilesView::tick` with automatic destination refresh on completion, add clickable Left/Right endpoint switcher (`Local` / connected SSH hosts for `Remote ↔ Remote`) and drag-and-drop between panes; render remote Disk/Network RX·TX/Load Avg cards in `SysinfoView` and `Host · <label>` remote badge in `ProcessesView` | `680 / loc<2200` | `[FIL-006, plt#PLT-017]` | `verify/gates/gate_fil_v161_grill.sh` |
| `L3` | `[x]` | `FIL-008` | Visibility-Gated Side-View Polling (`blueprints/V170_EXTREME_SCALE_SPEC.md` §3.3): implement `BlockView::set_visible` on `FilesBlock`/`FilesView` (gating the 40 ms `POLL_INTERVAL` loop while hidden and catching up on `set_visible(true)`) and on `WidgetBlock`/`SysinfoView`/`ProcessesView` (suspending 1 s / 2 s telemetry sampling while hidden and refreshing immediately on becoming visible) so warm background tabs consume zero idle CPU | `220 / loc<900` | `[FIL-007, plt#PLT-018]` | `verify/gates/gate_fil_v170_scale.sh` |

```mermaid
flowchart LR
    FIL_001["FIL-001 [x]"]
    FIL_002["FIL-002 [x]"]
    FIL_003["FIL-003 [x]"]
    FIL_004["FIL-004 [x]"]
    FIL_005["FIL-005 [x]"]
    FIL_006["FIL-006 [x]"]
    FIL_007["FIL-007 [x]"]
    FIL_008["FIL-008 [x]"]
    FIL_001 --> FIL_002
    FIL_002 --> FIL_003
    FIL_003 --> FIL_004
    FIL_004 --> FIL_005
    FIL_005 --> FIL_006
    FIL_006 --> FIL_007
    FIL_007 --> FIL_008
```
