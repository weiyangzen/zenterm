//! The shell's [`ShellHostApi`] implementation handed to every block view.
//!
//! Block views call the host from their own entity updates — and factories call it while
//! the shell itself is being updated — so the host never leases the shell entity
//! synchronously. Shared state ([`Shared`]: tokens and the mounted views) lives outside
//! the entity; mutations of the layout are deferred to the shell with `Window::defer`.

use crate::view::WindowShell;
use gpui::{App, WeakEntity, Window};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use zenterm_cwd::HotCwdBus;
use zenterm_view_api::host::{BlockView, HostRequest, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, DesignTokens, HostError, HotCwdSnapshot, TermStateUpdate};

/// State shared by the shell entity and its host handle.
pub(crate) struct Shared {
    /// Current tokens (theme + Reduce Motion applied).
    pub tokens: RefCell<DesignTokens>,
    /// Every mounted block view, across all restored tabs.
    pub views: RefCell<HashMap<BlockId, Rc<dyn BlockView>>>,
    /// Host-set header badges (e.g. `zt badge`), overriding the view's own.
    pub badges: RefCell<HashMap<BlockId, String>>,
}

impl Shared {
    pub fn new(tokens: DesignTokens) -> Rc<Self> {
        Rc::new(Self {
            tokens: RefCell::new(tokens),
            views: RefCell::new(HashMap::new()),
            badges: RefCell::new(HashMap::new()),
        })
    }

    /// The mounted view of `block` (the borrow is released before returning).
    pub fn view(&self, block: &BlockId) -> Option<Rc<dyn BlockView>> {
        self.views.borrow().get(block).cloned()
    }

    /// The header shown for `block`: the view's, with the host badge applied.
    pub fn header(&self, block: &BlockId, cx: &App) -> Option<BlockHeader> {
        let mut h = self.view(block)?.header(cx);
        if let Some(b) = self.badges.borrow().get(block) {
            h.badge = Some(b.clone());
        }
        Some(h)
    }
}

/// A cheap, clonable read handle on the shell's mounted blocks. It never leases the
/// [`WindowShell`] entity, so it is safe to use from inside block views (e.g. to label a
/// terminal by its header) and from app code.
#[derive(Clone)]
pub struct MountedBlocks(pub(crate) Rc<Shared>);

impl MountedBlocks {
    /// The view mounted for `block`.
    pub fn view(&self, block: &BlockId) -> Option<Rc<dyn BlockView>> {
        self.0.view(block)
    }

    /// Every mounted view (in no particular order).
    pub fn all(&self) -> Vec<(BlockId, Rc<dyn BlockView>)> {
        let views = self.0.views.borrow();
        views.iter().map(|(b, v)| (b.clone(), v.clone())).collect()
    }

    /// The header the shell shows for `block` (view header + host badge).
    pub fn header(&self, block: &BlockId, cx: &App) -> Option<BlockHeader> {
        self.0.header(block, cx)
    }
}

impl std::fmt::Debug for MountedBlocks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountedBlocks")
            .field("count", &self.0.views.borrow().len())
            .finish()
    }
}

/// Host handle given to block factories.
pub(crate) struct ShellHost {
    pub shell: WeakEntity<WindowShell>,
    pub shared: Rc<Shared>,
    pub bus: Arc<HotCwdBus>,
}

impl ShellHost {
    fn require(&self, block: &BlockId) -> Result<(), HostError> {
        if self.shared.views.borrow().contains_key(block) {
            Ok(())
        } else {
            Err(HostError::NoSuchBlock(block.clone()))
        }
    }
}

impl ShellHostApi for ShellHost {
    fn tokens(&self, _cx: &App) -> DesignTokens {
        self.shared.tokens.borrow().clone()
    }

    fn hot_cwd(&self, _cx: &App) -> HotCwdSnapshot {
        self.bus.resolve()
    }

    fn publish_term_state(&self, update: TermStateUpdate, cx: &mut App) {
        let block = update.block_id.clone();
        let cwd = update.cwd.clone();
        self.bus.publish(update);
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |s, cx| s.on_term_state(&block, cwd.as_deref(), cx));
        });
    }

    fn request(&self, req: HostRequest, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        match &req {
            HostRequest::SendToBlock { block_id, cmd } => {
                // Synchronous so the caller learns e.g. `TerminalBusy` (DEC-05).
                let view = self
                    .shared
                    .view(block_id)
                    .ok_or_else(|| HostError::NoSuchBlock(block_id.clone()))?;
                return view.handle_command(cmd.clone(), window, cx);
            }
            HostRequest::CloseBlock { block_id }
            | HostRequest::FocusBlock { block_id }
            | HostRequest::HeaderChanged { block_id }
            | HostRequest::Attention { block_id }
            | HostRequest::ToggleBroadcastPane { block_id } => self.require(block_id)?,
            HostRequest::OpenBlock { .. }
            | HostRequest::OpenBlockTargeted { .. }
            | HostRequest::OpenGrid { .. }
            | HostRequest::LayoutOp { .. }
            | HostRequest::TabOp { .. }
            | HostRequest::Notify(_)
            | HostRequest::SetTheme(_)
            | HostRequest::SetPtyInject(_)
            | HostRequest::ConnectHost { .. }
            | HostRequest::QuickConnect { .. }
            | HostRequest::OpenDualSftp { .. }
            | HostRequest::SetBroadcast { .. }
            | HostRequest::SetBroadcastActiveTab { .. }
            | HostRequest::BroadcastBytes { .. }
            | HostRequest::SaveWorkspaceTemplate { .. }
            | HostRequest::OpenWorkspaceTemplate { .. } => {}
        }
        let shell = self.shell.clone();
        window.defer(cx, move |window, cx| {
            let _ = shell.update(cx, |s, cx| s.handle_request(req, window, cx));
        });
        Ok(())
    }
}
