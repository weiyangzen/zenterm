# Zenterm Technical Architecture — Performance, Security & Visual Craft Specification

> **Status**: Rev 1.1 Optimized Specification (`DEC-01..DEC-06` LOCKED) governing `blueprints/blueprint_stack.json`.
> **Repo Model**: 100% Private Clean-Room Pure-Rust (`zenkit-labs/zenterm` @ `/Users/mac/Github/zenterm`). Zero upstream Go/Electron/React code enters the repository.
> **Learning Anchor**: Read-only external reference of `wavetermdev/waveterm` (`v0.14.6-beta.1`, `2583a631`) + `zenpi` (`833c508`).

---

## 1. Clean-Room Pure-Rust Anti-Cartesian Crate Topology

Strict `b3ehive v3.0.0` isolation (`leaf ↛ leaf`, `platform ↛ leaf`) via trait & design-token inversion in `platform/crates/zenterm-view-api/`:

```mermaid
flowchart TD
    subgraph MASTER["Master Composition (app/) — owned by top"]
        APP["app/zenterm-desktop\n(Thin Pure-Rust GPUI Binary: zenterm-srv + Chrome Shell + Term & Files View Factories)"]
    end

    subgraph LEAVES["Isolated Leaves (targets/) — ZERO sibling imports or deps"]
        TRM["targets/term/\nzenterm-pty (audited unsafe FFI)\nzenterm-vt · zenterm-shell-integration\nzenterm-durable-job · zenterm-sh (zt)\nzenterm-term-view (120Hz GPUI)"]
        CHR["targets/chrome/\nzenterm-workspace-model (forbid unsafe)\nzenterm-two-layer-tabbar (34px+30px)\nzenterm-window-shell (frosted GPUI)"]
        FIL["targets/files/\nzenterm-files-model (forbid unsafe)\nzenterm-file-preview (zero-JS tree-sitter)\nzenterm-files-view · zenterm-side-widgets"]
    end

    subgraph PLATFORM["Shared Pure-Rust Platform (platform/) — single steward"]
        VAPI["zenterm-view-api\n(BlockViewFactory · ShellHostApi · HotCwdSnapshot · Shared Design Tokens)"]
        CWD["zenterm-cwd\n(Hot Terminal CWD + Connection Bus)"]
        LAY["zenterm-layout\n(Binary Split Tiling Tree + Focus Stack)"]
        CONN["zenterm-conn · zenterm-fs\n(Hardened russh + SFTP + Safe VFS)"]
        CORE["zenterm-core · zenterm-store (0600 SQLite WAL)\nzenterm-wps · zenterm-rpc (0600 UDS + PEERCRED)\nzenterm-secrets (OS Keychain) · zenterm-config · zenterm-srv"]
    end

    APP --> TRM
    APP --> CHR
    APP --> FIL
    APP --> CORE

    TRM --> VAPI
    TRM --> CWD
    TRM --> CONN
    TRM --> CORE

    CHR --> VAPI
    CHR --> CWD
    CHR --> LAY
    CHR --> CORE

    FIL --> VAPI
    FIL --> CWD
    FIL --> CONN
    FIL --> CORE

    CWD --> LAY
    CWD --> CORE
    CONN --> CORE
    VAPI --> CWD
    VAPI --> LAY
```

### WaveTerm 1:1 `learn` Behavioral Extraction Map (Zero Upstream Code Copied)

| Upstream WaveTerm Reference Area (External Read-Only) | LOC | Learn Depth | Disposition | Clean-Room Rust Target |
|---|---:|---|---|---|
| `pkg/{waveobj,wstore}`, `db/migrations-wstore` | ~2.4k | `why` | `redesign_clean` | `plt`: `zenterm-core`, `zenterm-store` (native 2-layer schema, `0600` WAL) |
| `pkg/{wps,wshrpc,wshutil,streamclient,authkey,wconfig,secretstore}` | ~16.4k | `why` | `harden_port` | `plt`: `zenterm-wps`, `zenterm-rpc` (`0600` UDS + `PEERCRED`), `zenterm-secrets`, `zenterm-config` |
| `frontend/layout/` | ~4.3k | `why` | `port_p0` | `plt`: `zenterm-layout` (pure Rust binary tiling tree) |
| `pkg/{remote,wslconn,filestore,filebackup}` | ~7.8k | `why` | `harden_port` | `plt`: `zenterm-conn`, `zenterm-fs` (`russh` strict `known_hosts` + safe VFS) |
| `pkg/{blockcontroller,shellexec,jobmanager,util/shellutil}`, `frontend/app/view/term/` | ~13.2k | `why` | `harden_port` | `term`: `zenterm-pty`, `zenterm-shell-integration`, `zenterm-durable-job`, `zenterm-vt`, `zenterm-term-view` |
| `cmd/wsh/` | ~6.8k | `how` | `clean_port` | `term`: `zenterm-sh` (`zt` CLI, static Rust `musl` `<= 6 MB`) |
| `emain/`, `frontend/app/{tab,workspace}/` + **`zenpi`** (`project_workspace.rs`, `tui.rs`) | ~11.0k | `why` | `replace_redesign` | `chrome`: `zenterm-workspace-model`, `zenterm-two-layer-tabbar`, `zenterm-window-shell` |
| `frontend/app/view/{preview,codeeditor,treeview}/` | ~5.2k | `why` | `replace_redesign` | `files`: `zenterm-files-model`, `zenterm-file-preview`, `zenterm-files-view` |
| `frontend/app/view/{sysinfo,processviewer}/` | ~2.5k | `how` | `port_p1` | `files`: `zenterm-side-widgets` |
| `tsunami/`, `pkg/vdom/`, `pkg/waveapp*`, `pkg/aiusechat/`, `aipanel/`, `telemetry/`, `wcloud/`, `onboarding/` | ~49.4k | `what` (audit only) | `drop_out_of_scope` | Permanently excluded (Mandate 3 + Security surface reduction) |

---

## 2. Security-By-Design Architecture (First-Class Pillar)

Every attack surface present in Electron/Go/browser-based terminals is systematically eliminated or mechanically gated:

| Threat Surface | WaveTerm / Electron Risk | Zenterm Security Control | Blocking Gate |
|---|---|---|---|
| **Browser / JS Runtime RCE** | Chromium/V8/Electron CVEs, massive `npm` dependency tree | **100% Pure Rust GPUI**; zero Electron, zero Chromium, zero Node.js, zero WebView | `gate_plt_workspace.sh` |
| **Memory Safety / `unsafe` Drift** | C/C++/CGO FFI memory bugs | `#![forbid(unsafe_code)]` workspace-wide default; `unsafe` permitted ONLY in explicitly allowlisted thin OS shims (`zenterm-pty`, `zenterm-secrets`) with mandatory `// SAFETY:` comments | `gate_plt_workspace.sh`, `gate_trm_pty.sh` |
| **Localhost Daemon Hijack / CSRF** | WaveTerm binds local HTTP/WS ports accessible to local processes/browsers | **Zero TCP/HTTP listeners**; local IPC exclusively over `0600` owner-only Unix Domain Socket + kernel peer UID check (`LOCAL_PEERCRED` macOS / `SO_PEERCRED` Linux) | `gate_plt_daemon_parity.sh` |
| **OSC 52 Clipboard Exfiltration** | Remote SSH output sends `OSC 52 ; c ; ?` to read local clipboard | **Hard-block `?` query unconditionally**; write cap `<= 64 KiB`; optional focus-only policy | `gate_trm_vt.sh`, `gate_trm_closure.sh` |
| **OSC 8 Phishing & CSI Info Leaks** | Hidden `file://` or `javascript:` links; `CSI 21 t` window-title readback | Strict allowlist (`https`, `http`, `mailto`; `file` requires explicit confirm), control-char stripping, hover URL tooltip; **hard-block `CSI 21 t`, `CSI 18 t`, DECRQSS readback** | `gate_trm_vt.sh`, `gate_trm_closure.sh` |
| **Bracketed-Paste Injection** | Malicious web copy embeds `\x1b[201~` + `rm -rf` to escape paste mode | Strip embedded `\x1b[200~`/`\x1b[201~` and C0 control chars; show confirmation toast on multi-line / dangerous-pattern pastes | `gate_trm_view.sh`, `gate_trm_closure.sh` |
| **SSH MITM & Credential Leakage** | Silent host-key bypass, plaintext config secrets, agent-hijack | `russh` **strict `known_hosts` SHA-256 verification** (TOFU prompt on first connect, hard fail on mismatch), SSH agent forwarding **OFF by default**, OS Keychain + `secrecy::SecretString` + zero-secret log audit | `gate_plt_conn_fs.sh`, `gate_plt_daemon_parity.sh` |
| **File Explorer Path Traversal / XSS** | `../../` escape, symlink races, Markdown HTML `<script>` XSS | Canonical path containment + `O_NOFOLLOW`/atomic temp+rename writes + trash-first delete; pure-Rust CommonMark/GFM renderer with **zero raw HTML/JS execution** | `gate_fil_hot_cwd_model.sh`, `gate_fil_preview.sh`, `gate_fil_closure.sh` |
| **Worktree Command / Path Injection** | Unsanitized worktree name passed to `git` | Strict ASCII regex `^[A-Za-z0-9._-]{1,48}$`, zero shell interpolation (`Command::args` argv array only), dirty-worktree deletion refusal | `gate_chr_workspace_model.sh`, `gate_chr_closure.sh` |
| **Supply Chain & Advisories** | Unaudited transitive dependencies | Pinned `Cargo.lock` + `cargo-deny` (`advisories`, `bans`, `licenses`, `sources`) + `cargo-audit` fail-closed on every wave gate | `gate_plt_workspace.sh`, `gate_mst_wave1_leaves.sh` |

---

## 3. Performance Engineering Architecture (First-Class Pillar)

| Metric | Hard Target (v1.0 Gate) | Core Engineering Mechanism | Gate |
|---|---|---|---|
| **Cold Start to Usable Shell Prompt** | **`<= 100 ms`** (p95, M1 Ultra) | Single native binary, lazy theme/icon atlas load, immediate PTY spawn on first frame before background workspace restore finishes | `gate_mst_desktop_e2e.sh` |
| **Idle Memory RSS** (1 workspace, 1 term) | **`<= 45 MB`** | Zero Chromium/JS heap; compact fixed-stride terminal cell grid (`<= 24 B/cell`), bounded scrollback arena, lazy file-preview parsers | `gate_mst_desktop_e2e.sh` |
| **Key-to-Photon Input Latency** | **`<= 4 ms`** (p95 @ 120 Hz) | Direct GPUI Metal submission, zero-copy SPSC ringbuffer between PTY reader thread and VTE/render thread, frame coalescing | `gate_trm_closure.sh` |
| **Output Flood (`100 MB` stdout)** | **`< 1.0 s` drain, `>= 60 fps`, zero freeze** | Background VTE parse thread drains PTY into dirty-line bitset; GPU renders only visible viewport rows per VSync (never blocks on intermediate scrollback) | `gate_trm_closure.sh` |
| **Hot-CWD `files` Sync (Local / SSH)** | **`<= 100 ms` local / `<= 250 ms` warm SSH** | Event-driven OSC 7 (`< 5 ms`) → debounced `zenterm-cwd` bus → incremental async `read_dir`; zero polling when `shell:hascurcwd == true` | `gate_fil_closure.sh` |
| **Large Directory Scroll (`50,000` files)** | **`>= 60 fps`** | Virtualized fixed-row-height viewport (`O(visible_rows)` layout/draw) + background incremental fuzzy filter & git-status worker | `gate_fil_closure.sh` |
| **Remote `zenterm-sh` Static Binary** | **`<= 6 MB`** stripped (`musl` `x86_64`/`aarch64`) | `opt-level = "z"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = true` | `gate_trm_wsh.sh` |

---

## 4. Visual Craft & Design Token System ("做漂亮点")

All three UI leaves consume one shared, versioned `DesignTokens` contract in `platform/crates/zenterm-view-api/` so visual harmony is guaranteed without `leaf -> leaf` coupling:

### 4.1 High-Craft Two-Layer Chrome Top Bar (`~64 px` Total)

```text
┌────────────────────────────────────────────────────────────────────────────────────────┐
│ ● ● ●  │ ╭─ ● zenterm   × ─╮ │  ● zenpi  !2  ×  │  ● prod-5090  ×  │ [+]       [drag]  │  ← Layer 1 (34px): Frosted Vibrancy Chrome Rail (Workspaces)
├────────┴─╯                 ╰─┴──────────────────┴──────────────────┴───────────────────┤
│   └  ╭─ main · ⎇ main ─╮ │  feat-pty · ⎇ feat-pty ×  │  logs (ssh) ×  │ [+] [▾ +wt]    │  ← Layer 2 (30px): Connected Active Workspace Surface (Tabs / Worktrees)
├──────┴─────────────────┴─┴───────────────────────────┴────────────────┴────────────────┤
│ ╭─ local · ~/Github/zenterm ─────────────────────╮╭─ ● Following term-1 · ~/Github/… ╮ │ [>_]
│ │ ▎ ❯ cargo test                                 ││  📁 blueprints/            14    │ │ [📁]
│ │ ▎   running 42 tests ... ok                    ││  📁 platform/               7    │ │ [📊]
│ │ ▎ ❯ cd platform/crates/zenterm-cwd             ││  📁 targets/                3    │ │ [⚙]
│ │ ▎ ❯ █                                          ││  🦀 Cargo.toml         1.2 KB  │ │
│ ╰────────────────────────────────────────────────╯╰──────────────────────────────────╯ │
└────────────────────────────────────────────────────────────────────────────────────────┘
```

### 4.2 Concrete Craft Specifications (Mechanically Verified via Golden Screenshots)
- **Surfaces & Depth**:
  - macOS native frosted-glass vibrancy (`NSVisualEffectView` under-window dark/light material) on Layer-1 rail (`34 px`, aligned vertically with macOS traffic lights), stepping smoothly up in surface luminance to Layer-2 (`30 px`) and the active terminal canvas (`0` jarring high-contrast boxes; `1 px` hairline dividers at `6–10%` opacity).
  - Chrome-like connected active-tab silhouette: active Layer-1 workspace blends cleanly into the Layer-2 strip underneath; active Layer-2 tab connects cleanly into the split-pane canvas (`6 px` top radius, subtle top/bottom hairline accent).
- **Curated Semantic Color Palette (Dark & Light Themes)**:
  - Balanced muted workspace accent dots (Sage, Cobalt, Amber, Orchid, Teal, Coral — perceptually uniform OKLCH lightness so no single tab screams louder than terminal output).
  - Unmistakable pane focus hierarchy: active hot terminal pane gets a crisp `1.5 px` accent hairline border + brighter header path; inactive panes dim headers to `60%` opacity so the user's eye lands immediately on the hot terminal.
  - `files` header status pill: **`● Following <term>`** (calm emerald/teal pill) vs **`🔒 Pinned`** (warm amber pill) + 1-click Re-sync icon button.
- **Typography & Micro-Details**:
  - UI Chrome: system native (`SF Pro Text` macOS / `Inter` Linux) with `tabular-nums` on `!N` badges, file sizes, and timestamps so numbers never jitter.
  - Terminal: CoreText/FreeType subpixel rendering, full ligatures, pixel-exact geometric box-drawing / Powerline / block-element shaders (zero gaps in TUI borders like `vim`/`htop`/`zenpi`), plus subtle `2 px` left-gutter OSC 16162 prompt ticks (emerald exit 0, coral exit != 0, gentle pulse while running).
  - Motion: crisp `120 ms` ease-out tab reorder & hover transitions (respecting OS "Reduce Motion").

---

## 5. Mandate 1 (`files` Hot-CWD) & Mandate 2 (`zenpi` Layer-1/2) Behavioral Contracts

### 5.1 Hot-CWD 5-Level Resolution & Follow/Pin State Machine

```mermaid
stateDiagram-v2
    [*] --> Following : Open files (widget / Cmd+E / zt view)
    Following --> Following : Hot term cd OR focus switches to another term\n[<=100ms local / <=250ms SSH, ZERO focus steal]
    Following --> AutoPinnedFile : User opens a file for preview / quick edit
    Following --> ManualPinned : User clicks Pin toggle OR navigates manually
    AutoPinnedFile --> Following : User closes file preview & clicks Follow
    AutoPinnedFile --> ManualPinned : User clicks Pin toggle
    ManualPinned --> Following : User clicks Follow / Re-sync to Hot Term
```

Resolution precedence (`zenterm-cwd::HotCwdResolver::resolve`):
1. Currently focused `term` block's `(connection, cwd)`
2. MRU `term` block in active Layer-2 tab (`LayoutState.focused_node_id_stack`)
3. Active Layer-2 tab / `git worktree` bound root
4. Active Layer-1 workspace bound folder
5. Last-resort fallback `("local", "$HOME")` only if 1–4 are absent

Multi-signal acquisition: OSC 7 (`< 5 ms`, disables polling once confirmed) → `zenterm-sh` explicit push → OS process CWD fallback (`proc_pidinfo` macOS / `/proc/<fg_pid>/cwd` Linux).

### 5.2 Non-Colliding Keyboard Shortcut Grammar (`主体还是term`)
- **Layer 1 (Workspaces)**: `Cmd+Opt+1..9` jump, `Cmd+Opt+[` / `Cmd+Opt+]` prev/next, `Cmd+Shift+O` open folder workspace, `Cmd+Opt+Shift+←/→` reorder.
- **Layer 2 (Sub-Tabs & Worktrees)**: `Cmd+1..9` jump, `Cmd+Shift+[` / `Cmd+Shift+]` prev/next, `Cmd+T` new terminal tab, `Cmd+Shift+T` new `git worktree` tab, `Cmd+W` close active pane/tab.
- **Splits, Files & Search**: `Cmd+D` / `Cmd+Shift+D` split right/down (inheriting hot CWD), `Cmd+M` magnify/zoom, `Cmd+E` open/focus Hot-CWD `files`, `Cmd+F` scrollback search, `Cmd+Up/Down` OSC 16162 prompt jump.
- **Terminal Supremacy**: All plain `Ctrl+*` chords pass unmodified straight to the active PTY.
