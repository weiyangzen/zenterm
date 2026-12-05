//! The app's handle on the shell: every factory is wrapped in a [`Tap`] that records the
//! [`ShellHostApi`] handed out by the window shell and each mounted view, so `zt` requests
//! (daemon events and in-band OSC alike) and probes can reach blocks by id. The tap also
//! overlays `zt badge` / `zt meta.set` state on the wrapped view's header and spec.

use gpui::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, IntoElement, ParentElement as _, Render,
    Styled as _, Window, canvas, div,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, HostError};

/// Live app-side state shared by every tapped factory.
#[derive(Default)]
pub struct Hub {
    host: RefCell<Option<Rc<dyn ShellHostApi>>>,
    views: RefCell<HashMap<BlockId, (AnyView, BlockSpec)>>,
    badges: RefCell<HashMap<BlockId, String>>,
    meta: RefCell<HashMap<BlockId, serde_json::Map<String, serde_json::Value>>>,
    paint: RefCell<Option<PaintHook>>,
}

/// Called with the block id each time a block view finished painting (probes).
pub type PaintHook = Rc<dyn Fn(&BlockId, &mut App)>;

impl Hub {
    /// Wrap `factories` into a registry whose views report back to this hub.
    pub fn registry(self: &Rc<Self>, factories: Vec<Rc<dyn BlockViewFactory>>) -> BlockViewRegistry {
        let mut reg = BlockViewRegistry::new();
        for inner in factories {
            reg.register(Rc::new(Tap {
                inner,
                hub: self.clone(),
            }));
        }
        reg
    }

    /// The shell's host handle (known once the first block was mounted).
    pub fn host(&self) -> Option<Rc<dyn ShellHostApi>> {
        self.host.borrow().clone()
    }

    /// Perform a host request; `NoSuchBlock`-style failures come back as errors.
    pub fn request(&self, req: HostRequest, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        let host = self
            .host()
            .ok_or_else(|| HostError::Other("shell not ready".into()))?;
        host.request(req, window, cx)
    }

    /// The typed entity mounted for `block`, if it is a `T`.
    pub fn entity<T: 'static>(&self, block: &BlockId) -> Option<Entity<T>> {
        let view = self.views.borrow().get(block)?.0.clone();
        view.downcast::<T>().ok()
    }

    /// Every mounted block whose view is a `T` (in no particular order).
    pub fn all<T: 'static>(&self) -> Vec<(BlockId, Entity<T>)> {
        let views = self.views.borrow();
        views
            .iter()
            .filter_map(|(id, (v, _))| v.clone().downcast::<T>().ok().map(|e| (id.clone(), e)))
            .collect()
    }

    /// The spec a block was created with.
    pub fn spec(&self, block: &BlockId) -> Option<BlockSpec> {
        self.views.borrow().get(block).map(|(_, s)| s.clone())
    }

    /// Number of mounted blocks.
    pub fn len(&self) -> usize {
        self.views.borrow().len()
    }

    /// Set (`Some`) or clear the `zt badge` of `block`.
    pub fn set_badge(&self, block: &BlockId, badge: Option<String>) {
        match badge {
            Some(b) => self.badges.borrow_mut().insert(block.clone(), b),
            None => self.badges.borrow_mut().remove(block),
        };
    }

    /// Merge `zt meta.set` keys into `block`'s spec meta (`null` removes a key).
    pub fn merge_meta(&self, block: &BlockId, updates: &serde_json::Map<String, serde_json::Value>) {
        let mut all = self.meta.borrow_mut();
        let meta = all.entry(block.clone()).or_default();
        for (k, v) in updates {
            if v.is_null() {
                meta.remove(k);
            } else {
                meta.insert(k.clone(), v.clone());
            }
        }
    }

    /// Report every paint of views mounted from now on (probes measure painted frames).
    pub fn set_paint_hook(&self, hook: PaintHook) {
        self.paint.replace(Some(hook));
    }

    /// Whether `block` is mounted.
    pub fn contains(&self, block: &BlockId) -> bool {
        self.views.borrow().contains_key(block)
    }
}

/// A factory wrapper recording host + views in the [`Hub`].
struct Tap {
    inner: Rc<dyn BlockViewFactory>,
    hub: Rc<Hub>,
}

impl BlockViewFactory for Tap {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        self.hub.host.replace(Some(host.clone()));
        let inner = self.inner.create(spec.clone(), host, window, cx)?;
        let id = inner.block_id().clone();
        let shown = match self.hub.paint.borrow().clone() {
            Some(hook) => cx
                .new(|_| PaintTap {
                    inner: inner.view(),
                    id: id.clone(),
                    hook,
                })
                .into(),
            None => inner.view(),
        };
        self.hub.views.borrow_mut().insert(id, (inner.view(), spec));
        Ok(Box::new(Tapped {
            inner,
            shown,
            hub: self.hub.clone(),
        }))
    }
}

/// A mounted view plus the hub's overlays.
struct Tapped {
    inner: Box<dyn BlockView>,
    shown: AnyView,
    hub: Rc<Hub>,
}

/// Wraps a view with a paint probe painted right after it.
struct PaintTap {
    inner: AnyView,
    id: BlockId,
    hook: PaintHook,
}

impl Render for PaintTap {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (id, hook) = (self.id.clone(), self.hook.clone());
        div().size_full().relative().child(self.inner.clone()).child(
            canvas(|_, _, _| (), move |_, _, _, cx| hook(&id, cx))
                .absolute()
                .size_full(),
        )
    }
}

impl Drop for Tapped {
    fn drop(&mut self) {
        let id = self.inner.block_id();
        self.hub.views.borrow_mut().remove(id);
        self.hub.badges.borrow_mut().remove(id);
        self.hub.meta.borrow_mut().remove(id);
    }
}

impl BlockView for Tapped {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn block_id(&self) -> &BlockId {
        self.inner.block_id()
    }
    fn view(&self) -> AnyView {
        self.shown.clone()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.inner.focus_handle(cx)
    }
    fn header(&self, cx: &App) -> BlockHeader {
        let mut h = self.inner.header(cx);
        if let Some(b) = self.hub.badges.borrow().get(self.inner.block_id()) {
            h.badge = Some(b.clone());
        }
        h
    }
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        self.inner.handle_command(cmd, window, cx)
    }
    fn set_focused(&self, focused: bool, window: &mut Window, cx: &mut App) {
        self.inner.set_focused(focused, window, cx);
    }
    fn spec(&self, cx: &App) -> BlockSpec {
        let mut s = self.inner.spec(cx);
        if let Some(m) = self.hub.meta.borrow().get(self.inner.block_id()) {
            s.meta.extend(m.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        s
    }
}
