# Leaf API contract (TRM / CHR / FIL) — frozen by master

Leaves live under `targets/<leaf>/crates/<crate>/`. Each crate: workspace package fields, `[lints] workspace = true`, crate root `#![forbid(unsafe_code)]` (only `zenterm-pty` may be allowlisted and must put `// SAFETY:` on every unsafe block — prefer safe crates such as `nix`, `rustix`, `libproc`, `portable-pty` and keep zero unsafe if possible).
A leaf NEVER depends on or names another leaf (no text `targets/<other-leaf>` anywhere in its tree — the boundary scanner greps for it). Cross-leaf interaction only through `zenterm-view-api` (BlockViewFactory/BlockView/ShellHostApi/BlockCommand/HostRequest) and platform crates (`.b3/platform_contract.md`).
GPUI: `gpui = { workspace = true }`, `zenterm-view-api = { workspace = true, features = ["gpui"] }`. All colors/geometry/typography come from `DesignTokens` (never hard-code hex in views).
The APIs below are the headless, testable surfaces the master's black-box gates compile against. Add anything else you need.

## term leaf (`targets/term/crates/`)

### zenterm-pty (TRM-001)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct PtySize { pub rows: u16, pub cols: u16, pub pixel_width: u16, pub pixel_height: u16 }
pub struct SpawnSpec { pub program: String, pub args: Vec<String>, pub cwd: std::path::PathBuf, pub env: Vec<(String, String)>, pub size: PtySize }
pub struct Pty { … }   // Send
impl Pty {
    pub fn spawn(spec: &SpawnSpec) -> std::io::Result<Pty>;
    pub fn take_reader(&mut self) -> Option<Box<dyn std::io::Read + Send>>;
    pub fn take_writer(&mut self) -> Option<Box<dyn std::io::Write + Send>>;
    pub fn resize(&self, size: PtySize) -> std::io::Result<()>;
    pub fn pid(&self) -> u32;
    pub fn foreground_pid(&self) -> Option<u32>;          // tcgetpgrp on the master
    pub fn foreground_name(&self) -> Option<String>;      // e.g. "vim", "claude"
    pub fn try_wait(&mut self) -> std::io::Result<Option<i32>>;
    pub fn kill(&mut self) -> std::io::Result<()>;
}
pub fn process_cwd(pid: u32) -> Option<std::path::PathBuf>; // proc_pidinfo (macOS) / /proc/<pid>/cwd (Linux)
pub fn process_name(pid: u32) -> Option<String>;
```

### zenterm-shell-integration (TRM-001)
OSC 16162 wire format (zenterm's own, clean): `ESC ] 16162 ; <verb> [; <json>] BEL` with verbs
`ready` (prompt shown, idle), `running;{"cmd":"…"}` (preexec), `exit;{"code":N}` (command finished), `meta;{"shell":"zsh","hascurcwd":true}`.
Shells also emit `OSC 7 file://<host><percent-encoded cwd>` on every prompt and `OSC 133 ; A|B|C|D[;exit]`.
```rust
pub enum ShellKind { Zsh, Bash, Fish, Pwsh, Other }
pub fn detect_shell(program: &str) -> ShellKind;
pub struct ShellLaunch { pub args: Vec<String>, pub env: Vec<(String, String)> }
pub fn prepare(shell: ShellKind, runtime_dir: &std::path::Path) -> std::io::Result<ShellLaunch>; // writes 0600 rc files into runtime_dir (ZDOTDIR for zsh that sources the user's real rc first, --rcfile for bash, --init-command for fish, -NoExit -Command for pwsh)
pub fn quote_arg(shell: ShellKind, s: &str) -> String;   // safe single-argument quoting for that shell
pub fn cd_command(shell: ShellKind, path: &str) -> String; // e.g. "cd -- '<quoted>'\r" (posix); never interpolates unquoted
pub fn rc_file_text(shell: ShellKind) -> &'static str;
```

### zenterm-durable-job (TRM-001)
Durable, reattachable local shell jobs: a detached job holder process (`zt jobmanager` or library `JobServer::run`) owns the PTY, keeps a bounded output ring (default 2 MiB), and serves attach/detach over its own 0600 UDS (PEERCRED-checked via zenterm-rpc). Jobs are recorded in `zenterm-store` (`Job`). Required: `JobServer`, `JobClient::attach(job_id) -> (replay: Vec<u8>, stream)`, `JobClient::write`, `resize`, `list_jobs`, `kill`. Reattach after the client disconnects must replay the ring then continue live.

### zenterm-vt (TRM-002)
```rust
pub enum Osc52Policy { Disabled, WriteOnly, WriteOnlyFocused }   // re-export of zenterm_config::Osc52Policy is fine
pub struct SanitizerPolicy { pub osc52: Osc52Policy, pub osc52_max_bytes: usize /*65536*/, pub allow_file_links: bool }
impl Default for SanitizerPolicy   // WriteOnly, 65536, false
pub enum BlockedKind { Osc52Read, Osc52Oversize, Osc8Scheme, CsiWindowReport /*CSI 21t/20t/18t/14t/13t*/, Decrqss, TitleReport, ControlCharsInOsc }
pub enum PromptMark { PromptStart, CommandStart, OutputStart, CommandEnd { exit: Option<i32> } }
pub enum TermSignal {
    Cwd { host: Option<String>, path: String },     // OSC 7 (validated via zenterm_cwd::osc7::parse)
    Shell(zenterm_view_api::ShellState),            // OSC 16162 ready/running/exit
    ShellMeta(serde_json::Value),
    Prompt(PromptMark),                              // OSC 133
    ClipboardWrite(String),                          // OSC 52 write, decoded, <= cap
    Title(String),                                   // OSC 0/2, control chars stripped
    Bell,
    ZtRequest(serde_json::Value),                    // OSC 16162 ; zt ; {...} in-band requests from remote zt
    Blocked(BlockedKind),
}
pub struct Sanitizer { … }
impl Sanitizer {
    pub fn new(policy: SanitizerPolicy) -> Self;
    /// Streaming: sequences may be split across calls. Appends bytes that are safe for the VT core to `out`
    /// (OSC 7/133/16162/52 are consumed; OSC 8 kept only for allowed schemes; blocked CSI/DCS removed) and
    /// pushes extracted signals.
    pub fn feed(&mut self, input: &[u8], out: &mut Vec<u8>, signals: &mut Vec<TermSignal>);
}
pub enum LinkVerdict { Allow, Confirm, Deny }
pub fn link_verdict(url: &str, allow_file_links: bool) -> LinkVerdict; // https/http/mailto Allow; file Confirm (Deny if !allow_file_links? → Confirm when allowed else Deny); everything else Deny; any control char → Deny
pub struct PasteVerdict { pub text: String, pub needs_confirm: bool, pub reasons: Vec<String> }
pub fn sanitize_paste(text: &str, bracketed_mode: bool) -> PasteVerdict; // strips ESC[200~/ESC[201~ and C0 except \t \n \r; multi-line or dangerous patterns (sudo, rm -rf, curl|sh, …) → needs_confirm
pub struct Terminal { … }  // wraps alacritty_terminal::Term + Sanitizer + vte processor
impl Terminal {
    pub fn new(rows: u16, cols: u16, scrollback: usize, policy: SanitizerPolicy) -> Self;
    pub fn advance(&mut self, bytes: &[u8]) -> Vec<TermSignal>;
    pub fn resize(&mut self, rows: u16, cols: u16);
    pub fn line_text(&self, row: usize) -> String;      // visible row (0 = top of viewport), trailing spaces trimmed
    pub fn cursor(&self) -> (usize, usize);             // (row, col)
    pub fn search(&self, pattern: &str) -> Result<Vec<(i32, usize, usize)>, regex::Error>; // (line incl. scrollback as negative, start col, end col)
    pub fn prompt_marks(&self) -> Vec<(i32, PromptMark)>;
    pub fn take_dirty_rows(&mut self) -> Vec<usize>;    // dirty-line bitset drained
    pub fn mode_bracketed_paste(&self) -> bool;
    pub fn hyperlink_at(&self, row: usize, col: usize) -> Option<String>;
}
pub fn encode_key(key: &str, ctrl: bool, alt: bool, shift: bool, app_cursor: bool) -> Option<Vec<u8>>; // xterm encoding; "a"+ctrl → [0x01], "up" → ESC[A / ESC OA
pub fn detect_agent(cmdline_or_name: &str) -> Option<&'static str>; // claude | codex | zenpi | opencode
```
PTY→render pipeline: reader thread → lock-free SPSC ring (e.g. `rtrb`) → parser thread (Sanitizer + Term under a fair mutex, dirty bitset) → UI notified at most once per frame.

### zenterm-sh (TRM-003)
Binary `zenterm-sh` (alias `zt` installed by rcfiles). Subcommands: `view, edit, run, term, ssh, file, blocks, meta, notify, badge, focus, connserver, jobmanager, rcfiles, version`. Local transport: `zenterm_rpc::RpcClient` on `zenterm_config::paths::socket_path()` (or `ZENTERM_SOCK`). Remote/no-socket fallback: in-band `ESC ] 16162 ; zt ; <json> BEL` written to the controlling terminal; the JSON object always carries `"verb"` (only verbs view/edit/notify/badge/focus; never anything that reads data back). `--json` output mode. Release profile `zt-min` must produce `<= 6 MB` binaries for `aarch64-apple-darwin`, and via `cargo zigbuild` for `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`. No tokio, no gpui in zenterm-sh's dependency tree.

### zenterm-term-view (TRM-004)
`pub struct TermViewFactory; impl BlockViewFactory for TermViewFactory { kind() == "term" }` plus a `TermBlockView` GPUI entity: cell-grid renderer (shaped runs by style, Retina), geometric box-drawing/block/powerline glyphs drawn as quads/paths at exact cell bounds, cursor (block/beam/underline, blink off when unfocused), selection + copy, scrollback scroll, IME (`EntityInputHandler` with marked text + `bounds_for_range` cursor anchor), keyboard → `encode_key`, paste through `sanitize_paste` with a confirmation toast when `needs_confirm`, `Cmd+F` search pill (regex, next/prev), OSC 8 hover tooltip + Cmd-click with confirm per `link_verdict`, 2 px left-gutter prompt ticks (emerald exit 0, coral nonzero, accent pulse running, static under Reduce Motion), publishes `TermStateUpdate` via `ShellHostApi::publish_term_state` on every Cwd/Shell signal, handles `BlockCommand::CdTo` only when shell state is Ready (else `HostError::TerminalBusy`) using `cd_command`, header = `local · ~/path` + agent badge.

## chrome leaf (`targets/chrome/crates/`)

### zenterm-workspace-model (CHR-001)
```rust
pub const MAX_WORKSPACES: usize = 64;
pub const ALIAS_MAX_CHARS: usize = 32;
pub enum WorktreeNameError { Empty, TooLong, BadChars, DotDot, LeadingDash, LeadingDot, Reserved, GitRefFormat }
pub fn validate_worktree_name(name: &str) -> Result<(), WorktreeNameError>; // ^[A-Za-z0-9._-]{1,48}$ AND no "..", no leading '-' or '.', not ".lock"-suffixed, not "HEAD"
pub enum OpenOutcome { Opened(WorkspaceId), Selected(WorkspaceId), LimitReached }
pub enum CloseOutcome { Closed { next_active: Option<WorkspaceId> }, NeedsQuitConfirmation, QuitRequested }
pub enum TabCloseOutcome { Closed, RefusedDirty { changed_files: usize }, RefusedMain }
pub struct WorkspaceModel { … }
impl WorkspaceModel {
    pub fn load(store: std::sync::Arc<zenterm_store::Store>) -> anyhow::Result<Self>;
    pub fn open_folder(&mut self, path: &std::path::Path, conn: ConnectionRef) -> anyhow::Result<OpenOutcome>; // canonicalizes; duplicate → Selected; creates Main tab
    pub fn close_workspace(&mut self, id: &WorkspaceId, confirm_quit: bool) -> anyhow::Result<CloseOutcome>; // closes only that workspace's children; last one: NeedsQuitConfirmation unless confirm_quit → QuitRequested
    pub fn activate(&mut self, id: &WorkspaceId) -> anyhow::Result<()>;
    pub fn rename(&mut self, id: &WorkspaceId, alias: &str) -> anyhow::Result<()>;   // trims; > 32 chars or control chars → Err
    pub fn reorder(&mut self, order: &[WorkspaceId]) -> anyhow::Result<()>;
    pub fn workspaces(&self) -> Vec<Workspace>;  pub fn active(&self) -> Option<Workspace>;
    pub fn tabs(&self, ws: &WorkspaceId) -> Vec<Tab>;  pub fn active_tab(&self, ws: &WorkspaceId) -> Option<Tab>;
    pub fn new_term_tab(&mut self, ws: &WorkspaceId) -> anyhow::Result<TabId>;
    pub fn new_worktree_tab(&mut self, ws: &WorkspaceId, name: &str) -> anyhow::Result<TabId>; // validate, then `git -C <root> worktree add .zenterm-worktrees/<name> -b <name>` via Command::args (argv only)
    pub fn close_tab(&mut self, tab: &TabId, force: bool) -> anyhow::Result<TabCloseOutcome>;   // dirty worktree (git status --porcelain non-empty) → RefusedDirty unless force; Main → RefusedMain
    pub fn activate_tab(&mut self, tab: &TabId) -> anyhow::Result<()>;
    pub fn rename_tab(&mut self, tab: &TabId, title: &str) -> anyhow::Result<()>;
    pub fn reorder_tabs(&mut self, ws: &WorkspaceId, order: &[TabId]) -> anyhow::Result<()>;
    pub fn bump_attention(&mut self, ws: &WorkspaceId);  pub fn clear_attention(&mut self, ws: &WorkspaceId);
    pub fn drain_events(&mut self) -> Vec<TwoLayerChromeEvent>;
}
```

### zenterm-two-layer-tabbar (CHR-002)
```rust
#[derive(Clone, Debug, PartialEq, Eq, Hash)] pub struct KeyChord { pub cmd: bool, pub opt: bool, pub ctrl: bool, pub shift: bool, pub key: String /* lowercase: "1", "t", "[", "left", … */ }
pub enum L1Action { Jump(usize), Prev, Next, OpenFolder, MoveLeft, MoveRight }
pub enum L2Action { Jump(usize), Prev, Next, NewTermTab, NewWorktreeTab, CloseActive }
pub enum PaneAction { SplitRight, SplitDown, Magnify, OpenFiles, Search, PromptPrev, PromptNext }
pub enum ChromeRoute { L1(L1Action), L2(L2Action), Pane(PaneAction), Terminal }
pub fn route_keystroke(k: &KeyChord) -> ChromeRoute;          // plain Ctrl+* (no cmd) → Terminal, always
pub fn bindings() -> Vec<(KeyChord, ChromeRoute)>;            // every chrome binding (for the zero-collision test)
pub struct TabGeom { pub x: f32, pub w: f32 }
pub fn layout_tabs(label_widths: &[f32], available: f32, min_w: f32, max_w: f32, gap: f32) -> (Vec<TabGeom>, bool /*overflow*/);
```
Grammar (ARCHITECTURE_SPEC §5.2): L1 `Cmd+Opt+1..9`, `Cmd+Opt+[`/`]`, `Cmd+Shift+O`, `Cmd+Opt+Shift+Left/Right`; L2 `Cmd+1..9`, `Cmd+Shift+[`/`]`, `Cmd+T`, `Cmd+Shift+T`, `Cmd+W`; panes `Cmd+D`, `Cmd+Shift+D`, `Cmd+M`, `Cmd+E`, `Cmd+F`, `Cmd+Up/Down`.
GPUI `TwoLayerTabBar` entity renders both rows from `WorkspaceModel` + `DesignTokens` exactly per `blueprints/learn/canon/zenterm_visual_craft_tokens.md`.

### zenterm-window-shell (CHR-003)
GPUI desktop window (`WindowOptions` with transparent titlebar, traffic lights at canon position, `WindowBackgroundAppearance::Blurred` for vibrancy), the tabbar, a tiling canvas driven by `zenterm_layout::LayoutState::compute_rects` mounting `BlockView`s from a `BlockViewRegistry`, pane headers (active 100%, inactive 60%), 1.5 px focus ring, drag-to-split overlay via `drop_target`, `Cmd+M` zoom, right widget rail (terminal, files, sysinfo, processes, settings), implements `ShellHostApi` (wires focus → `HotCwdBus::set_focus`, active tab/workspace → `set_context`), persistence of layouts via `zenterm-store`. Public: `pub struct WindowShell`, `pub fn open_main_window(cx: &mut gpui::App, deps: ShellDeps) -> anyhow::Result<gpui::WindowHandle<WindowShell>>` where `ShellDeps { store, cwd_bus, registry: BlockViewRegistry, tokens/theme, config }`. A `golden` example binary renders deterministic scenes with stub factories for screenshot gates.

## files leaf (`targets/files/crates/`)

### zenterm-files-model (FIL-001)
```rust
pub enum FollowState { Following, AutoPinnedFile { file: String }, ManualPinned }
pub trait VfsFactory: Send + Sync { fn vfs_for(&self, conn: &ConnectionRef) -> Result<std::sync::Arc<dyn zenterm_fs::Vfs>, zenterm_fs::FsError>; }
pub enum SortKey { Name, Size, Modified, Kind }
pub struct FilesModel { … }
impl FilesModel {
    pub fn new(bus: std::sync::Arc<zenterm_cwd::HotCwdBus>, vfs: std::sync::Arc<dyn VfsFactory>) -> Self; // initial location = bus.resolve() (never "~" unless level Home)
    pub fn state(&self) -> &FollowState;
    pub fn location(&self) -> (ConnectionRef, String);
    pub fn hot(&self) -> &HotCwdSnapshot;                      // last snapshot seen
    pub fn on_hot_cwd(&mut self, snap: HotCwdSnapshot) -> bool; // returns true if location changed (only when Following)
    pub fn refresh(&mut self) -> Result<(), FsError>;
    pub fn entries(&self) -> Vec<zenterm_fs::DirEntry>;         // filtered + sorted (dirs first)
    pub fn open_file(&mut self, path: &str);                    // → AutoPinnedFile
    pub fn close_file(&mut self);                               // stays pinned until follow()
    pub fn pin(&mut self);  pub fn follow(&mut self);           // follow = 1-click re-sync to bus.resolve()
    pub fn navigate(&mut self, path: &str) -> Result<(), FsError>; // manual → ManualPinned
    pub fn back(&mut self) -> bool;  pub fn forward(&mut self) -> bool;
    pub fn set_filter(&mut self, q: &str);  pub fn toggle_hidden(&mut self);  pub fn sort_by(&mut self, k: SortKey, descending: bool);
    pub fn cd_hot_term_here(&self) -> Result<(BlockId, zenterm_view_api::BlockCommand), HostError>; // only if hot is terminal-backed AND shell_state Ready AND same connection; else TerminalBusy/Unsupported
    pub fn git_status(&self) -> std::collections::BTreeMap<String, char>; // 'M','A','?' for entries (background refresh)
}
```
### zenterm-file-preview (FIL-002)
```rust
pub enum PreviewKind { Code { lang: String }, Markdown, Csv, Image, Svg, Binary, TooLarge, Empty }
pub fn classify(path: &str, head: &[u8], size: u64) -> PreviewKind;   // TooLarge > 10 MiB (Csv > 1 MiB streams first 1 MiB)
pub enum MdBlock { Heading { level: u8, text: Vec<MdSpan> }, Paragraph(Vec<MdSpan>), Code { lang: Option<String>, text: String }, List { ordered: bool, items: Vec<Vec<MdBlock>> }, Quote(Vec<MdBlock>), Table { head: Vec<Vec<MdSpan>>, rows: Vec<Vec<Vec<MdSpan>>> }, Rule }
pub enum MdSpan { Text(String), Code(String), Emph(Vec<MdSpan>), Strong(Vec<MdSpan>), Link { url: String, allowed: bool, text: Vec<MdSpan> }, Image { alt: String, url: String } }
pub struct MdDoc { pub blocks: Vec<MdBlock>, pub toc: Vec<(u8, String)> }
pub fn render_markdown(src: &str) -> MdDoc;   // raw HTML is NEVER an element: it is dropped or kept as literal text; javascript:/data: links allowed=false
pub fn highlight(lang: &str, src: &str) -> Vec<(std::ops::Range<usize>, HighlightKind)>; // tree-sitter; ≥ 25 languages
pub fn supported_languages() -> Vec<&'static str>;
pub struct CsvTable { pub headers: Vec<String>, pub rows: Vec<Vec<String>>, pub truncated: bool }
pub fn parse_csv(bytes: &[u8], max_bytes: usize) -> CsvTable;
pub struct RasterImage { pub width: u32, pub height: u32, pub rgba: Vec<u8> }
pub fn decode_image(bytes: &[u8]) -> Result<RasterImage, PreviewError>;
pub fn render_svg(bytes: &[u8], max_px: u32) -> Result<RasterImage, PreviewError>; // external hrefs/fonts/images never fetched
pub fn hex_dump(bytes: &[u8], max_lines: usize) -> Vec<String>;
pub struct EditBuffer { … }
impl EditBuffer {
    pub fn open(vfs: std::sync::Arc<dyn zenterm_fs::Vfs>, path: &str) -> Result<Self, FsError>;
    pub fn text(&self) -> &str; pub fn is_dirty(&self) -> bool; pub fn is_readonly(&self) -> bool;
    pub fn replace(&mut self, range: std::ops::Range<usize>, text: &str);
    pub fn save(&mut self) -> Result<(), FsError>;   // atomic via Vfs::write_file_atomic with expected mtime → Conflict on external change; ReadOnly refused
}
```
### zenterm-files-view & zenterm-side-widgets (FIL-003)
`FilesViewFactory` (kind "files") and `PreviewViewFactory` (kind "preview"): virtualized table (`uniform_list`), header pill `● Following <term>` (emerald) vs `🔒 Pinned` (amber) + `↻` re-sync, breadcrumbs, `/` filter, git badges, tabular-nums sizes/timestamps, preview pane (code with line numbers + highlight, markdown blocks, CSV table, images), quick-edit with dirty dot and `Cmd+S`, "cd hot terminal here" (disabled with tooltip when busy → offers "Open split terminal here"). Never steals keyboard focus on hot-CWD updates. `zenterm-side-widgets`: `SysinfoFactory` ("sysinfo", CPU/RAM sparkline via `sysinfo`), `ProcessesFactory` ("processes", table + signal with confirmation and pid-reuse check).

## Golden scenes (all GPUI view crates: TRM-004, CHR-003, FIL-003; closure gates TRM-005, CHR-004, FIL-004)
Each GPUI view crate ships `examples/golden.rs`, run as `cargo run -p <crate> --example golden -- --scene <S> --theme dark|light`:
- opens exactly ONE window, `WindowBackgroundAppearance::Opaque`, 1280x800 logical, centered, titled `zenterm golden <S>`;
- deterministic content: fixed fixture data, no blinking cursor, no clocks/timestamps from the wall clock (fixed epoch), no animation (Reduce Motion path), no network, no user-home data (use a temp dir or embedded fixture tree);
- prints `ZT_GOLDEN_READY` on stdout (flushed) after the first frame has painted (e.g. from `cx.on_next_frame` / a `window.on_next_frame` callback), then stays open until killed;
- unknown `--scene` exits non-zero.
Required scenes:
- zenterm-term-view: `prompt` (colored prompt + `ls --color` style output + box-drawing frame + powerline glyphs + CJK line + 3 prompt ticks: ok/err/running static), `search` (Cmd+F pill open with a match highlighted), `paste-confirm` (dangerous multi-line paste toast visible), `ime` (CJK preedit text with underline at the cursor).
- zenterm-window-shell: `ws1`, `ws4`, `ws12` (L1 overflow), `worktree` (L2 with Main + TermTab + two GitWorktree pills, one busy dot), `split` (4 panes, one focused with 1.5 px ring, others 60% headers, widget rail visible), `zoom` (Cmd+M magnified pane). Stub factories only (solid tinted panes with a label) — no sibling leaf crates.
- zenterm-files-view: `following` (`● Following <term>` emerald pill, breadcrumbs, git badges M/A/?), `pinned` (`🔒 Pinned` amber pill + ↻ re-sync), `preview-md` (markdown preview incl. a heading, list, code block, table), `preview-code` (line-numbered highlighted Rust), `big` (50,000 rows, scrolled to the middle).
Master approves baselines by visual review: closure items store them under `targets/<leaf>/tests/golden/<scene>-<theme>.png`; their sha256 are recorded by master in `verify/golden_approved/<leaf>.sha256`. Closure gates re-render and compare (`zt-golden compare`, tolerance 3% of pixels).
All view factories (`TermViewFactory`, `FilesViewFactory`, `PreviewViewFactory`, `SysinfoFactory`, `ProcessesFactory`) implement `Default` (gates construct them with `::default()`).
