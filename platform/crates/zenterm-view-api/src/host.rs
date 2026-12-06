//! GPUI-facing contract (feature `gpui`). Leaves implement [`BlockViewFactory`];
//! the window shell (the chrome leaf) implements [`ShellHostApi`]; the app wires
//! both through a [`BlockViewRegistry`]. No leaf ever names another leaf's types.
use crate::{
    BlockCommand, BlockHeader, BlockId, BlockSpec, DesignTokens, HostError, HotCwdSnapshot, Placement,
    TermStateUpdate, Toast,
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
    /// Persistable spec (for workspace restore).
    fn spec(&self, cx: &App) -> BlockSpec;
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
