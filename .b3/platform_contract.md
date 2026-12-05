# Platform API contract (PLT-002..PLT-007) — frozen by master

Workers implement these public APIs exactly (names, signatures, semantics). Adding more public items is fine; renaming/removing is not. Leaves (term/chrome/files) and the master's black-box acceptance tests (embedded in `verify/gates/gate_plt_*.sh`) compile against them.

General rules for every crate
- Lives at `platform/crates/<name>/`, `Cargo.toml` uses `version.workspace = true`, `edition.workspace = true`, `license.workspace = true`, `publish.workspace = true`, and ends with `[lints]\nworkspace = true`.
- Crate root starts with `#![forbid(unsafe_code)]` (only `zenterm-secrets` may be allowlisted, and should not need it).
- Use `[workspace.dependencies]` entries (`dep = { workspace = true }`) when present; otherwise add the dependency with an explicit version in your crate's Cargo.toml. Never edit the root `Cargo.toml`, `deny.toml`, `verify/`, or `blueprints/`.
- Never reference leaf root paths (`targets/term`, `targets/chrome`, `targets/files`) as text anywhere in `platform/` (the b3ehive boundary scanner greps for them). Never depend on a leaf crate.
- Errors: `thiserror` enums. No `unwrap()`/`expect()` on fallible I/O outside tests. No `println!` in libraries (use `tracing`).
- Zero TCP: no `TcpListener`, no HTTP servers, anywhere in platform.
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` must pass for your crates.
- Re-export shared ids from `zenterm_view_api` rather than redefining them.

## zenterm-core (PLT-002)
```rust
pub use zenterm_view_api::{AccentToken, BlockId, ConnectionRef, TabId, TabKind, WorkspaceId};
pub type MetaMap = std::collections::BTreeMap<String, serde_json::Value>;
pub fn new_id(prefix: &str) -> String;            // "<prefix>-<uuid v7 simple>", e.g. "ws-0191…"
pub fn now_ms() -> i64;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window { pub id: String, pub workspace_order: Vec<WorkspaceId>, pub active_workspace: Option<WorkspaceId>, pub version: u64 }
pub struct Workspace { pub id: WorkspaceId, pub root_path: String /*canonical*/, pub connection: ConnectionRef,
    pub display_alias: Option<String>, pub accent: AccentToken, pub order: i64, pub tab_order: Vec<TabId>,
    pub active_tab: Option<TabId>, pub attention: u32, pub meta: MetaMap, pub created_ms: i64, pub version: u64 }
pub struct Tab { pub id: TabId, pub workspace_id: WorkspaceId, pub kind: TabKind, pub title: String,
    pub root_path: String, pub order: i64, pub meta: MetaMap, pub version: u64 }
pub struct LayoutRecord { pub tab_id: TabId, pub tree: serde_json::Value /*owned by zenterm-layout*/, pub version: u64 }
pub struct Block { pub id: BlockId, pub tab_id: TabId, pub view: String, pub connection: ConnectionRef,
    pub cwd: Option<String>, pub meta: MetaMap, pub version: u64 }
pub enum JobStatus { Running, Detached, Exited { code: i32 } }      // serde tag
pub struct Job { pub id: String, pub block_id: Option<BlockId>, pub cmd: Vec<String>, pub cwd: String,
    pub connection: ConnectionRef, pub status: JobStatus, pub created_ms: i64, pub meta: MetaMap, pub version: u64 }
impl Workspace { pub fn new(root_path: impl Into<String>, connection: ConnectionRef, accent: AccentToken) -> Self; }
impl Tab { pub fn new(workspace_id: WorkspaceId, kind: TabKind, title: impl Into<String>, root_path: impl Into<String>) -> Self; }
impl Block { pub fn new(tab_id: TabId, view: &str) -> Self; }
```

## zenterm-store (PLT-002)
`rusqlite` with `bundled` feature, prepared statements / bound parameters only (never format SQL with values).
```rust
pub struct Store { /* Mutex<rusqlite::Connection> */ }
pub enum StoreError { … }   pub type Result<T> = std::result::Result<T, StoreError>;
impl Store {
    pub fn open(path: &std::path::Path) -> Result<Store>; // mkdir -p parent with 0700, db file 0600 (also -wal/-shm 0600), WAL, foreign_keys=ON, busy_timeout, schema v1
    pub fn open_in_memory() -> Result<Store>;
    pub fn schema_version(&self) -> Result<u32>;        // 1
    pub fn get_window(&self) -> Result<Window>;          // creates default singleton if absent
    pub fn put_window(&self, w: &Window) -> Result<()>;
    pub fn put_workspace(&self, w: &Workspace) -> Result<()>;           // upsert; bumps stored version
    pub fn get_workspace(&self, id: &WorkspaceId) -> Result<Option<Workspace>>;
    pub fn find_workspace_by_root(&self, conn: &ConnectionRef, root: &str) -> Result<Option<Workspace>>;
    pub fn list_workspaces(&self) -> Result<Vec<Workspace>>;            // ORDER BY order
    pub fn delete_workspace(&self, id: &WorkspaceId) -> Result<()>;     // cascades tabs, layouts, blocks
    pub fn put_tab(&self, t: &Tab) -> Result<()>;  pub fn get_tab(&self, id: &TabId) -> Result<Option<Tab>>;
    pub fn list_tabs(&self, ws: &WorkspaceId) -> Result<Vec<Tab>>;  pub fn delete_tab(&self, id: &TabId) -> Result<()>;
    pub fn put_layout(&self, l: &LayoutRecord) -> Result<()>;  pub fn get_layout(&self, tab: &TabId) -> Result<Option<LayoutRecord>>;
    pub fn put_block(&self, b: &Block) -> Result<()>;  pub fn get_block(&self, id: &BlockId) -> Result<Option<Block>>;
    pub fn list_blocks(&self, tab: &TabId) -> Result<Vec<Block>>;  pub fn delete_block(&self, id: &BlockId) -> Result<()>;
    pub fn put_job(&self, j: &Job) -> Result<()>;  pub fn get_job(&self, id: &str) -> Result<Option<Job>>;
    pub fn list_jobs(&self) -> Result<Vec<Job>>;  pub fn delete_job(&self, id: &str) -> Result<()>;
    pub fn checkpoint(&self) -> Result<()>;      // PRAGMA wal_checkpoint(TRUNCATE)
}
```
Store is `Send + Sync`. Hostile strings (quotes, `'; DROP TABLE`, NUL-free unicode) round-trip unchanged.

## zenterm-wps (PLT-003)
Topics are `:`-separated segments (e.g. `block:blk-1:cwd`). Patterns: `*` = exactly one segment, `**` = zero or more segments.
```rust
pub struct Event { pub topic: String, pub data: serde_json::Value, pub seq: u64 }
pub fn topic_matches(pattern: &str, topic: &str) -> bool;
pub struct Broker { … }   // Send + Sync
impl Broker {
    pub fn new(history_capacity: usize) -> std::sync::Arc<Broker>;   // bounded ring buffer of recent events
    pub fn publish(&self, topic: &str, data: serde_json::Value) -> u64; // returns seq (monotonic from 1)
    pub fn subscribe(&self, pattern: &str, capacity: usize) -> Subscription; // bounded; slow subscriber drops OLDEST and counts drops
    pub fn history(&self, pattern: &str) -> Vec<Event>;
}
pub struct Subscription { … }
impl Subscription { pub fn recv_timeout(&self, d: std::time::Duration) -> Option<Event>; pub fn try_recv(&self) -> Option<Event>; pub fn dropped(&self) -> u64; }
```
Dropping a `Subscription` unsubscribes.

## zenterm-rpc (PLT-003)
Std threads + `std::os::unix::net` (no tokio needed; `zenterm-sh` links this client). Frame = 4-byte big-endian length + UTF-8 JSON. `MAX_FRAME_BYTES = 8 * 1024 * 1024`; larger frames are rejected and the connection is closed.
```rust
pub const MAX_FRAME_BYTES: usize;
#[derive(Serialize, Deserialize)] #[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame { Req { id: u64, method: String, params: serde_json::Value },
                 Resp { id: u64, result: Option<serde_json::Value>, error: Option<RpcError> },
                 Event { topic: String, data: serde_json::Value } }
pub struct RpcError { pub code: i32, pub message: String }   // Serialize/Deserialize, Display, Error
pub fn write_frame<W: std::io::Write>(w: &mut W, f: &Frame) -> std::io::Result<()>;
pub fn read_frame<R: std::io::Read>(r: &mut R) -> std::io::Result<Frame>;   // InvalidData on oversize/garbage
pub struct CallCtx { pub peer_uid: u32, pub peer_pid: Option<i32>, pub conn_id: u64 }
pub trait Handler: Send + Sync + 'static { fn call(&self, method: &str, params: serde_json::Value, ctx: &CallCtx) -> Result<serde_json::Value, RpcError>; }
impl<F> Handler for F where F: Fn(&str, serde_json::Value, &CallCtx) -> Result<serde_json::Value, RpcError> + Send + Sync + 'static
pub struct Router { … }  // Clone (Arc inside)
impl Router { pub fn new() -> Self; pub fn register(&self, method_or_prefix: &str, h: impl Handler); pub fn dispatch(&self, method: &str, params: serde_json::Value, ctx: &CallCtx) -> Result<serde_json::Value, RpcError>; }
// "prefix" registrations end with '.' (e.g. "term.") and match any method starting with it; exact wins over prefix. Unknown → code -32601.
pub struct RpcServer { … }
impl RpcServer {
    pub fn bind(path: &std::path::Path, router: Router) -> std::io::Result<RpcServer>; // parent dir 0700; refuses to replace a non-socket path; removes stale socket; socket file 0600
    pub fn bind_with_expected_uid(path: &std::path::Path, router: Router, expected_uid: u32) -> std::io::Result<RpcServer>; // test hook
    pub fn path(&self) -> &std::path::Path;
    pub fn rejected_connections(&self) -> u64;
    pub fn events(&self) -> EventSink;      // push Frame::Event to subscribed connections
    pub fn shutdown(self);                  // stops accept loop, removes socket file
}
// Every accepted connection: peer uid via getpeereid (macOS) / SO_PEERCRED (Linux) using `nix` safe APIs; uid != expected → close immediately, increment rejected counter, log (never panic).
// Built-in method "rpc.subscribe" {pattern} makes the server forward matching EventSink events to that connection.
pub struct EventSink { … }  impl EventSink { pub fn publish(&self, topic: &str, data: serde_json::Value); }
pub struct RpcClient { … }
impl RpcClient {
    pub fn connect(path: &std::path::Path) -> std::io::Result<RpcClient>;
    pub fn call(&mut self, method: &str, params: serde_json::Value) -> Result<serde_json::Value, ClientError>;
    pub fn call_timeout(&mut self, method: &str, params: serde_json::Value, timeout: std::time::Duration) -> Result<serde_json::Value, ClientError>;
    pub fn next_event(&mut self, timeout: std::time::Duration) -> Result<Option<(String, serde_json::Value)>, ClientError>;
}
```

## zenterm-secrets (PLT-003)
```rust
pub use secrecy::{ExposeSecret, SecretString};
pub trait SecretStore: Send + Sync { fn get(&self, service: &str, account: &str) -> Result<Option<SecretString>, SecretError>;
    fn set(&self, service: &str, account: &str, secret: &SecretString) -> Result<(), SecretError>;
    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError>; }
pub struct MemoryStore;         // tests
pub struct KeychainStore;       // macOS `security-framework` generic passwords (service prefix "zenterm."); other OS: returns SecretError::Unavailable
pub fn redact(text: &str, secrets: &[&SecretString]) -> String;  // replaces every occurrence with "***"
pub struct Redacted<T>(pub T);  // Display/Debug print "***"
```
Secrets never appear in `Debug` output, logs, or the store.

## zenterm-config (PLT-003)
```rust
pub mod paths { // all honor env ZENTERM_HOME (tests) → <ZENTERM_HOME>/{config,data,run}
    pub fn config_dir() -> PathBuf;   // ~/.config/zenterm
    pub fn data_dir() -> PathBuf;     // ~/.config/zenterm/data
    pub fn runtime_dir() -> PathBuf;  // ~/.config/zenterm/run  (0700)
    pub fn db_path() -> PathBuf;      // data_dir()/zenterm.db
    pub fn socket_path() -> PathBuf;  // env ZENTERM_SOCK else runtime_dir()/srv.sock (must stay < 100 bytes)
}
pub const HOT_CWD: &str = "$HOT_CWD";
pub struct Settings { pub theme: ThemeMode, pub font_family: Option<String>, pub font_size: f32, pub scrollback_lines: usize,
    pub osc52: Osc52Policy /*WriteOnly default; never Read*/, pub confirm_multiline_paste: bool, pub default_shell: Option<String>,
    pub ssh_agent_forwarding: bool /*false*/, pub reduce_motion: Option<bool>, pub files_show_hidden: bool }
pub enum Osc52Policy { Disabled, WriteOnly, WriteOnlyFocused }
pub struct WidgetDef { pub id: String, pub label: String, pub icon: String, pub view: String, pub file: Option<String>, pub order: i32 }
pub struct Config { pub settings: Settings, pub widgets: Vec<WidgetDef> }
impl Default for Config        // widgets: terminal, files (file = Some("$HOT_CWD") — NEVER "~"), sysinfo, processes
impl Config { pub fn load(dir: &Path) -> Result<Config, ConfigError>; // settings.toml + widgets.toml, missing files → defaults
              pub fn validate(&self) -> Result<(), ConfigError>; }
pub struct ConfigWatcher { … }
impl ConfigWatcher { pub fn start(dir: &Path) -> Result<(ConfigWatcher, crossbeam_channel::Receiver<Config>), ConfigError>; }
// notify-based; an invalid edit keeps the last good config (logs error, no emission).
```

## zenterm-layout (PLT-004)
Pure data, no gpui. Deterministic.
```rust
pub use zenterm_view_api::BlockId;
pub type NodeId = u64;
pub enum Axis { Horizontal /*children left|right*/, Vertical /*top|bottom*/ }
pub enum Direction { Left, Right, Up, Down }
pub enum LayoutNode { Leaf { id: NodeId, block: BlockId }, Split { id: NodeId, axis: Axis, ratio: f32 /*first child share, clamped 0.1..=0.9*/, first: Box<LayoutNode>, second: Box<LayoutNode> } }
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub enum DropZone { Left, Right, Top, Bottom, Center /*swap*/ }
pub enum LayoutAction {
    Insert { block: BlockId, target: Option<BlockId>, dir: Direction }, // split target (default focused) on side `dir`; first block becomes root
    Remove { block: BlockId }, Focus { block: BlockId }, FocusDirection { dir: Direction },
    Resize { node: NodeId, ratio: f32 }, Swap { a: BlockId, b: BlockId }, ToggleMagnify { block: BlockId },
    SetEphemeral { block: BlockId }, PromoteEphemeral { dir: Direction }, Move { block: BlockId, target: BlockId, zone: DropZone },
}
pub enum LayoutError { … }  // unknown block, duplicate block, unknown node …
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct LayoutState { pub root: Option<LayoutNode>, pub focus_stack: Vec<BlockId> /*MRU, [0] = focused*/, pub magnified: Option<BlockId>, pub ephemeral: Option<BlockId>, pub next_node_id: NodeId }
impl LayoutState {
    pub fn new() -> Self;
    pub fn apply(&mut self, a: &LayoutAction) -> Result<(), LayoutError>; // atomic: on Err state is unchanged
    pub fn focused(&self) -> Option<&BlockId>;
    pub fn blocks(&self) -> Vec<BlockId>;                      // in-order (left→right/top→bottom)
    pub fn compute_rects(&self, bounds: Rect, gap: f32) -> Vec<(BlockId, Rect)>; // magnified → that block fills bounds; ephemeral → centered 70% overlay appended last
    pub fn drop_target(&self, bounds: Rect, gap: f32, x: f32, y: f32) -> Option<(BlockId, DropZone)>; // edges 25% → side zones, center → Center
    pub fn to_json(&self) -> serde_json::Value;  pub fn from_json(v: &serde_json::Value) -> Result<Self, LayoutError>;
    pub fn validate(&self) -> Result<(), LayoutError>; // unique blocks, focus_stack ⊆ blocks, magnified ∈ blocks, ratios in range
}
pub fn replay(actions: &[LayoutAction]) -> Result<LayoutState, LayoutError>;
```
Removing the focused block focuses the next MRU entry. Removing the LAST tree block is `LayoutError::LastBlock` (a tab always holds ≥ 1 pane; callers close the tab instead). JSON: nodes tagged `"type"`, actions tagged `"action"`, snake_case. Rects tile `bounds` exactly (no overlap; gaps between siblings). Hot paths (`compute_rects`, `focused`) do not allocate beyond the output Vec.

## zenterm-cwd (PLT-005)
```rust
pub struct ActiveContext { pub workspace: Option<RootRef>, pub tab: Option<RootRef>, pub tab_term_blocks: Vec<BlockId> /*terms in active tab*/ }
pub struct RootRef { pub id: String, pub connection: ConnectionRef, pub root: String, pub git_branch: Option<String> }
pub struct HotCwdBus { … }  // Send + Sync, cheap to share via Arc
impl HotCwdBus {
    pub fn new(home: impl Into<String>) -> std::sync::Arc<HotCwdBus>;   // debounce 50 ms
    pub fn with_debounce(home: impl Into<String>, debounce: std::time::Duration) -> std::sync::Arc<HotCwdBus>;
    pub fn publish(&self, u: TermStateUpdate);              // from terminals
    pub fn set_context(&self, ctx: ActiveContext);         // from chrome (workspace/tab switch)
    pub fn set_focus(&self, block: Option<BlockId>);       // focused block (term or not); terms enter MRU
    pub fn remove_block(&self, block: &BlockId);
    pub fn resolve(&self) -> HotCwdSnapshot;               // pure 5-level chain, immediate
    pub fn block_state(&self, block: &BlockId) -> Option<HotCwdSnapshot>;
    pub fn subscribe(&self) -> crossbeam_channel::Receiver<HotCwdSnapshot>; // debounced; emits only when (block, connection, cwd, level, shell_state) changes; first value = current resolution
}
pub mod osc7 { pub fn parse(payload: &str) -> Option<(Option<String> /*host*/, String /*decoded abs path*/)>; } // file://host/path, percent-decoding, rejects control chars / relative paths
```
Resolution: (1) focused block if it is a terminal with a known cwd → `FocusedTerm`; (2) most recent MRU terminal in `tab_term_blocks` with known cwd → `MruTerm`; (3) `tab.root` → `TabRoot`; (4) `workspace.root` → `WorkspaceRoot`; (5) home → `Home`. A focused non-terminal block (e.g. files itself) does NOT change the hot terminal (zero focus steal).

## zenterm-conn (PLT-006)
```rust
pub struct SshTarget { pub host: String, pub hostname: String, pub user: String, pub port: u16, pub identity_files: Vec<PathBuf> }
pub fn parse_ssh_config(text: &str, host: &str) -> SshTarget;    // Host / HostName / User / Port / IdentityFile (+ * patterns)
pub enum HostKeyVerdict { Trusted, Unknown, Mismatch { expected_fingerprint: String, presented_fingerprint: String }, Revoked }
pub struct KnownHosts { … }
impl KnownHosts {
    pub fn load(path: &Path) -> std::io::Result<KnownHosts>; pub fn parse(text: &str) -> KnownHosts; // plain + hashed |1|salt|hash, [host]:port, @revoked
    pub fn verify(&self, host: &str, port: u16, key: &russh::keys::PublicKey) -> HostKeyVerdict;
    pub fn append(path: &Path, host: &str, port: u16, key: &russh::keys::PublicKey) -> std::io::Result<()>;
}
pub fn fingerprint_sha256(key: &russh::keys::PublicKey) -> String;   // "SHA256:<base64-nopad>"
pub trait HostKeyPrompt: Send + Sync { fn confirm_unknown(&self, host: &str, port: u16, fingerprint: &str) -> bool; }
pub struct ConnOptions { pub known_hosts: PathBuf, pub agent_forwarding: bool /*false*/, pub keepalive: Duration, pub connect_timeout: Duration }
pub struct SshConnection { … }
impl SshConnection {
    pub async fn connect(target: &SshTarget, auth: Auth, opts: &ConnOptions, prompt: Arc<dyn HostKeyPrompt>) -> Result<SshConnection, ConnError>; // Mismatch/Revoked → ConnError::HostKeyMismatch BEFORE auth; Unknown → prompt, append on accept, else HostKeyRejected
    pub async fn exec(&self, cmd: &str) -> Result<ExecOutput, ConnError>;
    pub async fn open_shell(&self, cols: u16, rows: u16, env: &[(String, String)]) -> Result<RemotePty, ConnError>;
    pub async fn sftp(&self) -> Result<russh_sftp::client::SftpSession, ConnError>;
}
pub enum Auth { Password(SecretString), KeyFile { path: PathBuf, passphrase: Option<SecretString> }, Agent }
```
Agent forwarding is never requested unless `opts.agent_forwarding`.

## zenterm-fs (PLT-006)
Synchronous API (callers run it on background threads).
```rust
pub struct DirEntry { pub name: String, pub path: String, pub is_dir: bool, pub is_symlink: bool, pub size: u64, pub modified_ms: Option<i64>, pub mode: u32, pub hidden: bool }
pub struct FileStat { pub path: String, pub is_dir: bool, pub is_symlink: bool, pub size: u64, pub modified_ms: Option<i64>, pub readonly: bool }
pub enum FsError { NotFound, PermissionDenied, Escape /*path leaves root*/, SymlinkEscape, Conflict /*external modification*/, TooLarge, ReadOnly, Io(String), Unsupported }
pub trait Vfs: Send + Sync {
    fn connection(&self) -> ConnectionRef;
    fn stat(&self, path: &str) -> Result<FileStat, FsError>;
    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError>;
    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FsError>;     // TooLarge if exceeded
    fn write_file_atomic(&self, path: &str, data: &[u8], expected_modified_ms: Option<i64>) -> Result<FileStat, FsError>; // temp+fsync+rename; Conflict if mtime changed; O_NOFOLLOW on final component
    fn rename(&self, from: &str, to: &str) -> Result<(), FsError>;
    fn remove(&self, path: &str, to_trash: bool) -> Result<(), FsError>;           // trash-first default in callers
    fn mkdir(&self, path: &str) -> Result<(), FsError>;
    fn realpath(&self, path: &str) -> Result<String, FsError>;
}
pub struct LocalVfs { … }
impl LocalVfs { pub fn new() -> Self; /* unrestricted, still refuses symlink-following writes */ pub fn contained(root: &Path) -> Result<Self, FsError>; /* every op must stay inside canonical root */ }
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, FsError>;  // rejects absolute, `..` escapes, NUL, and symlinks resolving outside root
pub struct SftpVfs { … }  // implements Vfs over an SshConnection (blocking via an internal tokio runtime handle)
```

## zenterm-srv (PLT-007)
```rust
pub struct ServerConfig { pub socket_path: PathBuf, pub db_path: PathBuf, pub config_dir: PathBuf, pub home: String }
impl ServerConfig { pub fn from_env() -> Self; } // zenterm_config::paths
pub struct Server { pub store: Arc<Store>, pub broker: Arc<Broker>, pub cwd: Arc<HotCwdBus>, pub router: Router, … }
impl Server {
    pub fn start(cfg: ServerConfig) -> anyhow::Result<Server>;   // opens store, binds RPC (0600 UDS), wires cwd bus → broker topic "cwd:hot", config watcher
    pub fn socket_path(&self) -> &Path;
    pub fn shutdown(self);
}
// Core RPC methods: "srv.ping" → {"pong":true}, "srv.version", "workspace.list", "block.list" {tab}, "cwd.hot" → HotCwdSnapshot,
// "cwd.publish" {TermStateUpdate}, "cwd.focus" {"block": "<id>"|null}, "cwd.context" {ActiveContext}, "event.publish" {topic,data};
// every HotCwdChanged is forwarded to RPC subscribers as topic "cwd:hot"; leaves register more via server.router.register("term.", …).
// Test hook: env ZENTERM_TEST_EXPECT_UID=<uid> makes the daemon bind with bind_with_expected_uid (used by the gate to prove UID rejection).
// Log file: data_dir()/srv.log created 0600; never log secrets.
```
Binary `zenterm-srv` (headless): starts the server from env, logs to `data_dir()/srv.log` with secrets redacted, exits cleanly on SIGINT/SIGTERM.
