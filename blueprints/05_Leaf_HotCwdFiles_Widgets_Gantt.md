# 05_Leaf_HotCwdFiles_Widgets — Read-Only Gantt Projection

> **READ-ONLY PROJECTION** generated from `blueprints/05_Leaf_HotCwdFiles_Widgets_Blueprint.md` (`blueprint_id: files`, `sha256: 7e73866e872095bb`).
> Do not edit manually or parse back as authority (b3ehive Law 1).

- Items: **4** | Accepted `[x]`: **2** | Submitted `[_]`: **1** | Open `[ ]`: **1**

| Layer | Mark | ID | Title | Est / Budget | Depends On | Oracle |
|:---:|:---:|:---:|---|:---:|---|---|
| `L2` | `[x]` | `FIL-001` | Build `zenterm-files-model` (`#![forbid(unsafe_code)]`): Hot-Window-Linked directory controller subscribed to `zenterm-cwd` (`HotCwdChanged`), implementing the 5-level zero-`~/` resolver, `<= 100 ms` debounced `Following` ↔ `AutoPinnedFile` ↔ `ManualPinned` state machine across local/SSH/WSL `zenterm-fs`, history back/forward, hidden-files toggle, column sorting, incremental fuzzy filter, background `git status` overlay (`M`/`A`/`?`), canonical-path-contained trash-first file mutations, and OSC-16162-`ready`-gated safe-quoted bidirectional `cd hot term here` / `open split term here` RPC actions | `loc<3500` | `[top#MST-001, top#MST-002, plt#PLT-001, plt#PLT-007]` | `verify/gates/gate_fil_hot_cwd_model.sh` |
| `L2` | `[x]` | `FIL-002` | Build `zenterm-file-preview` (`#![forbid(unsafe_code)]`): zero-script pure-Rust preview & quick-edit engine (`tree-sitter` syntax highlighting for top 25 dev languages, inline quick-edit buffer with dirty indicator / `Cmd+S` atomic temp+fsync+rename save / external-modification conflict guard / readonly check, safe CommonMark+GFM Markdown renderer with TOC and **zero raw HTML/JS execution**, `1 MiB` streaming CSV table, safe raster/SVG decoder blocking external SVG fetches, and `10 MiB` binary/oversize hex+tail guard) | `loc<4000` | `[FIL-001]` | `verify/gates/gate_fil_preview.sh` |
| `L3` | `[_]` | `FIL-003` | Build `zenterm-files-view` & `zenterm-side-widgets` (`#![forbid(unsafe_code)]`): high-craft virtualized GPUI directory table powered by `zenterm-view-api::DesignTokens` (`O(visible_rows)` rendering for `50,000+` files, crisp filetype icons, `tabular-nums` right-aligned sizes/timestamps, git status badges, clickable pill breadcrumbs, unmistakable emerald **`● Following <term>`** vs amber **`🔒 Pinned`** header pill + 1-click Re-sync, inline `/` filter bar, clean line-numbered code & Markdown preview) implementing `BlockViewFactory` (`view = "preview"` / `"files"`), plus optional P1 lightweight `sysinfo` & `processviewer` widgets | `loc<4500` | `[FIL-002]` | `verify/gates/gate_fil_view.sh` |
| `L3` | `[ ]` | `FIL-004` | Hot-CWD Files, Security & Visual Craft Closure Gate: automated E2E proofs via mock `HotCwdBus` + loopback SSH/SFTP verifying (a) opening `files` NEVER starts at `~/` when a terminal/tab/workspace exists, (b) hot-term `cd` syncs in `<= 100 ms` local / `<= 250 ms` SSH with zero focus steal, (c) local ↔ SSH split-pane focus hops seamlessly switch connection + dir, (d) file preview auto-pins and survives background `cd` while 1-click Re-sync restores follow, (e) `50,000`-file dir scrolls at `>= 60 fps`, (f) **adversarial security rejection** (`../../` traversal, symlink escape, Markdown `<script>` XSS, SVG external fetch, busy-PTY `cd` injection refusal against `learn#LRN-006` fixtures), `#![forbid(unsafe_code)]` check, and Dark/Light golden UI screenshots | `loc<2500` | `[FIL-003]` | `verify/gates/gate_fil_closure.sh` |

```mermaid
flowchart LR
    FIL_001["FIL-001 [x]"]
    FIL_002["FIL-002 [x]"]
    FIL_003["FIL-003 [_]"]
    FIL_004["FIL-004 [ ]"]
    FIL_001 --> FIL_002
    FIL_002 --> FIL_003
    FIL_003 --> FIL_004
```
