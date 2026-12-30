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
use zenterm_store::Store;
use zenterm_view_api::host::{BlockView, HostRequest, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, DesignTokens, HostError, HotCwdSnapshot, TermStateUpdate};

/// State shared by the shell entity and its host handle.
pub(crate) struct Shared {
    /// Current tokens (theme + Reduce Motion applied).
    pub tokens: RefCell<DesignTokens>,
    /// Store handle used for lock-free existence checks on hibernated blocks (`CHR-018`).
    pub store: Arc<Store>,
    /// Currently mounted block views (bounded LRU pool, `CHR-018`).
    pub views: RefCell<HashMap<BlockId, Rc<dyn BlockView>>>,
    /// Host-set header badges (e.g. `zt badge`), overriding the view's own.
    pub badges: RefCell<HashMap<BlockId, String>>,
}

impl Shared {
    pub fn new(tokens: DesignTokens, store: Arc<Store>) -> Rc<Self> {
        Rc::new(Self {
            tokens: RefCell::new(tokens),
            store,
            views: RefCell::new(HashMap::new()),
            badges: RefCell::new(HashMap::new()),
        })
    }

    /// The mounted view of `block` (the borrow is released before returning).
    pub fn view(&self, block: &BlockId) -> Option<Rc<dyn BlockView>> {
        self.views.borrow().get(block).cloned()
    }

    /// `true` when `block` is currently mounted OR persisted in SQLite (hibernated).
    pub fn exists(&self, block: &BlockId) -> bool {
        if self.views.borrow().contains_key(block) {
            return true;
        }
        self.store.get_block(block).ok().flatten().is_some()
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

    /// `true` if `block` is mounted OR persisted (hibernated) in the store (`CHR-018`).
    pub fn exists(&self, block: &BlockId) -> bool {
        self.0.exists(block)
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
        if self.shared.exists(block) {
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
                // On a hibernated block, wake it on demand if it exists in SQLite (`CHR-018`).
                let view = match self.shared.view(block_id) {
                    Some(v) => v,
                    None => {
                        if !self.shared.exists(block_id) {
                            return Err(HostError::NoSuchBlock(block_id.clone()));
                        }
                        self.shell
                            .update(cx, |s, cx| s.ensure_mounted(block_id, window, cx))
                            .ok()
                            .flatten()
                            .ok_or_else(|| HostError::NoSuchBlock(block_id.clone()))?
                    }
                };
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
            | HostRequest::OpenWorkspaceTemplate { .. }
            | HostRequest::PaneOp { .. }
            | HostRequest::WorkspaceOp { .. }
            | HostRequest::CallGrid { .. } => {}
        }
        let shell = self.shell.clone();
        window.defer(cx, move |window, cx| {
            let _ = shell.update(cx, |s, cx| s.handle_request(req, window, cx));
        });
        Ok(())
    }

    fn merge_block_meta(
        &self,
        block_id: &BlockId,
        updates: &serde_json::Map<String, serde_json::Value>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if !self.shared.exists(block_id) {
            return false;
        }
        // Commit atomically to SQLite synchronously so an immediate crash or startup mount
        // before `Hub::bind` never drops `term:job` or `term:pending_input`.
        if let Err(e) = self.shared.store.merge_block_meta(block_id, updates) {
            tracing::warn!(block = %block_id, error = %e, "direct store merge_block_meta failed");
        }
        let block = block_id.clone();
        let updates = updates.clone();
        let shell = self.shell.clone();
        window.defer(cx, move |_, cx| {
            let _ = shell.update(cx, |s, _| s.sync_cached_block_meta(&block, &updates));
        });
        true
    }
}
