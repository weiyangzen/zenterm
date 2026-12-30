//! GPUI-facing contract (feature `gpui`). Leaves implement [`BlockViewFactory`];
//! the window shell (the chrome leaf) implements [`ShellHostApi`]; the app wires
//! both through a [`BlockViewRegistry`]. No leaf ever names another leaf's types.
use crate::{
    BlockCommand, BlockHeader, BlockId, BlockSpec, DesignTokens, HostError, HotCwdSnapshot, LayoutControl,
    PaneOp, Placement, TabControl, TabId, TermStateUpdate, Toast, WorkspaceControl,
};
use gpui::{AnyView, App, FocusHandle, Window};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Requests a block view may make of its host.
#[derive(Clone, Debug, PartialEq)]
pub enum HostRequest {
    OpenBlock {
        spec: BlockSpec,
        placement: Placement,
    },
    CloseBlock {
        block_id: BlockId,
    },
    FocusBlock {
        block_id: BlockId,
    },
    /// Route a command to another block (e.g. files → hot terminal `CdTo`).
    SendToBlock {
        block_id: BlockId,
        cmd: BlockCommand,
    },
    /// The block's header changed (title/location/status/badge).
    HeaderChanged {
        block_id: BlockId,
    },
    /// Increment the `!N` attention badge of the block's workspace.
    Attention {
        block_id: BlockId,
    },
    Notify(Toast),
    /// Switch the theme: `Some` pins Light / Dark, `None` follows the OS appearance. The host
    /// applies it to every view and persists it at once (V131 §2.3).
    SetTheme(Option<crate::ThemeMode>),
    /// Open a block with an explicit target pane, tab, or new-tab title (`V14` §2.1).
    OpenBlockTargeted {
        spec: BlockSpec,
        placement: Placement,
        target_block: Option<BlockId>,
        tab_id: Option<TabId>,
        tab_title: Option<String>,
    },
    /// Open up to `rows * cols` blocks atomically in a balanced `rows × cols` bento grid (`V14` §2.1).
    OpenGrid {
        rows: u8,
        cols: u8,
        specs: Vec<BlockSpec>,
        new_tab: bool,
        tab_title: Option<String>,
    },
    /// Mutate the layout tree of `tab_id` (default: active tab) without restarting panes (`V14` §2.1).
    LayoutOp {
        tab_id: Option<TabId>,
        op: LayoutControl,
    },
    /// Create, switch, or close a Layer-2 tab (`V14` §2.1).
    TabOp {
        op: TabControl,
    },
    /// Persist and apply the opt-in `term.allow_pty_inject` security switch (`V141` §2.1).
    SetPtyInject(bool),
    /// Connect to a saved Vault Host by UUID (`V15` §2.1, `DEC-09`).
    ConnectHost {
        host_id: String,
        placement: Placement,
    },
    /// Open an ad-hoc connection (`ssh://user@host:port`, `telnet://...`, `serial://...`, `mosh://...`).
    QuickConnect {
        uri: String,
        placement: Placement,
    },
    /// Open Dual-Pane SFTP mode between any `Local`/`Remote` endpoints (`V15` §2.5, `DEC-10`).
    OpenDualSftp {
        left: crate::DualSftpTarget,
        right: crate::DualSftpTarget,
    },
    /// Enable/update/disable Broadcast Input across selected blocks in `tab_id` (default: active tab).
    SetBroadcast {
        tab_id: Option<TabId>,
        blocks: Vec<BlockId>,
    },
    /// Enable (all terminal panes) or disable Broadcast Input for the active tab (`PLT-017`).
    SetBroadcastActiveTab {
        enabled: bool,
    },
    /// Add or remove one terminal pane from the active tab's Broadcast Input group (`PLT-017`).
    ToggleBroadcastPane {
        block_id: BlockId,
    },
    /// Forward raw keystrokes/IME bytes from `source_block` to all other panes in its active broadcast group.
    BroadcastBytes {
        source_block: BlockId,
        bytes: Vec<u8>,
    },
    /// Snapshot the current tab's layout & pane bindings as a named Workspace Template (`V15` §3.3).
    SaveWorkspaceTemplate {
        name: String,
    },
    /// Re-open a saved Workspace Template (`V15` §3.3).
    OpenWorkspaceTemplate {
        template_id: String,
    },
    /// Pin, unpin, minimize, or restore a pane without restarting its PTY (`PLT-020`).
    PaneOp {
        op: PaneOp,
    },
    /// Pin, unpin, or push a Layer-1 workspace TAB to the back (`PLT-020`).
    WorkspaceOp {
        op: WorkspaceControl,
    },
    /// Summon grid `#grid_num` from any PAGE/TAB into the active PAGE without restarting its PTY (`PLT-020`).
    CallGrid {
        grid_num: u32,
    },
}

/// Services the host offers to every block view.
pub trait ShellHostApi: 'static {
    /// Current theme tokens.
    fn tokens(&self, cx: &App) -> DesignTokens;
    /// Current resolved hot location (5-level chain).
    fn hot_cwd(&self, cx: &App) -> HotCwdSnapshot;
    /// Terminals publish cwd / shell-state changes here.
    fn publish_term_state(&self, update: TermStateUpdate, cx: &mut App);
    /// Perform a host request.
    fn request(&self, req: HostRequest, window: &mut Window, cx: &mut App) -> Result<(), HostError>;
    /// Merge `updates` into `block_id`'s persisted spec meta (`null` removes a key).
    /// Returns `true` when the host handled persistence directly.
    fn merge_block_meta(
        &self,
        _block_id: &BlockId,
        _updates: &serde_json::Map<String, serde_json::Value>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> bool {
        false
    }
}

/// One mounted block.
pub trait BlockView: 'static {
    /// The view kind (see [`crate::view_kind`]).
    fn kind(&self) -> &'static str;
    fn block_id(&self) -> &BlockId;
    /// The GPUI view to mount in the layout slot.
    fn view(&self) -> AnyView;
    fn focus_handle(&self, cx: &App) -> FocusHandle;
    fn header(&self, cx: &App) -> BlockHeader;
    /// Handle a routed command; default: unsupported.
    fn handle_command(
        &self,
        _cmd: BlockCommand,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Result<(), HostError> {
        Err(HostError::Unsupported)
    }
    /// Focus notifications from the window shell.
    fn set_focused(&self, _focused: bool, _window: &mut Window, _cx: &mut App) {}
    /// Visibility notifications from the window shell (`PLT-018` / `V170_EXTREME_SCALE_SPEC.md` §3.1):
    /// views pause timers, polling, and GPU row caches when `visible == false`.
    fn set_visible(&self, _visible: bool, _cx: &mut App) {}
    /// Persistable spec (for workspace restore).
    fn spec(&self, cx: &App) -> BlockSpec;
    /// Live terminal cell grid dimensions `(cols, rows)`, when applicable.
    fn grid_size(&self, _cx: &App) -> Option<(u16, u16)> {
        None
    }
    /// Durable job identifier backing this block, when applicable.
    fn job_id(&self, _cx: &App) -> Option<String> {
        None
    }
    /// Whether the underlying process/view is still alive (`false` once a terminal exits).
    fn is_alive(&self, _cx: &App) -> bool {
        true
    }
}

/// Creates block views of one kind.
pub trait BlockViewFactory: 'static {
    fn kind(&self) -> &'static str;
    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>>;
}

/// Registry of factories keyed by view kind.
#[derive(Default, Clone)]
pub struct BlockViewRegistry {
    factories: BTreeMap<&'static str, Rc<dyn BlockViewFactory>>,
}

impl BlockViewRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    /// Register (or replace) a factory for its kind.
    pub fn register(&mut self, f: Rc<dyn BlockViewFactory>) {
        self.factories.insert(f.kind(), f);
    }
    pub fn kinds(&self) -> Vec<&'static str> {
        self.factories.keys().copied().collect()
    }
    pub fn get(&self, kind: &str) -> Option<Rc<dyn BlockViewFactory>> {
        self.factories.get(kind).cloned()
    }
    /// Create a view for `spec`, failing with [`HostError::UnknownViewKind`] if unregistered.
    pub fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Box<dyn BlockView>, HostError> {
        let f = self
            .get(&spec.view)
            .ok_or_else(|| HostError::UnknownViewKind(spec.view.clone()))?;
        f.create(spec, host, window, cx)
            .map_err(|e| HostError::Other(e.to_string()))
    }
}

impl std::fmt::Debug for BlockViewRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlockViewRegistry")
            .field("kinds", &self.kinds())
            .finish()
    }
}

/// GPUI color conversion for tokens.
impl From<crate::Rgba> for gpui::Rgba {
    fn from(c: crate::Rgba) -> Self {
        gpui::Rgba {
            r: c.r as f32 / 255.0,
            g: c.g as f32 / 255.0,
            b: c.b as f32 / 255.0,
            a: c.a as f32 / 255.0,
        }
    }
}
impl From<crate::Rgba> for gpui::Hsla {
    fn from(c: crate::Rgba) -> Self {
        gpui::Rgba::from(c).into()
    }
}
