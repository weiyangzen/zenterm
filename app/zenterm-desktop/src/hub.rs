//! The app's handle on the shell: every factory is wrapped in a [`Tap`] that records the
//! [`ShellHostApi`] handed out by the window shell and each mounted view, so `zt` requests
//! (daemon events and in-band OSC alike) and probes can reach blocks by id. The tap also
//! overlays `zt badge` / `zt meta.set` state on the wrapped view's header and spec.

use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, IntoElement, ParentElement as _};
use gpui::{Render, Styled as _, Window, canvas, div};
use serde_json::{Map, Value};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, HostError};

/// Called with the block id each time a block view finished painting (probes).
pub type PaintHook = Rc<dyn Fn(&BlockId, &mut App)>;

/// A mounted block: its view, creation spec, `zt badge` and `zt meta.set` overlays.
struct Mounted {
    view: AnyView,
    spec: BlockSpec,
    badge: Option<String>,
    meta: Map<String, Value>,
}

/// Live app-side state shared by every tapped factory.
#[derive(Default)]
pub struct Hub {
    host: RefCell<Option<Rc<dyn ShellHostApi>>>,
    blocks: RefCell<HashMap<BlockId, Mounted>>,
    paint: RefCell<Option<PaintHook>>,
}

impl Hub {
    /// Wrap `factories` into a registry whose views report back to this hub.
    pub fn registry(self: &Rc<Self>, factories: Vec<Rc<dyn BlockViewFactory>>) -> BlockViewRegistry {
        let mut reg = BlockViewRegistry::new();
        for inner in factories {
            reg.register(Rc::new(Tap(inner, self.clone())));
        }
        reg
    }

    /// Perform a host request (fails until the shell mounted its first block).
    pub fn request(&self, req: HostRequest, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        let host = self.host.borrow().clone().ok_or_else(|| HostError::Other("shell not ready".into()))?;
        host.request(req, window, cx)
    }

    /// The typed entity mounted for `block`, if it is a `T`.
    pub fn entity<T: 'static>(&self, block: &BlockId) -> Option<Entity<T>> {
        self.blocks.borrow().get(block)?.view.clone().downcast::<T>().ok()
    }

    /// Every mounted block whose view is a `T` (in no particular order).
    pub fn all<T: 'static>(&self) -> Vec<(BlockId, Entity<T>)> {
        let blocks = self.blocks.borrow();
        blocks.iter().filter_map(|(id, m)| Some((id.clone(), m.view.clone().downcast::<T>().ok()?))).collect()
    }

    /// The spec a block was created with.
    pub fn spec(&self, block: &BlockId) -> Option<BlockSpec> {
        self.blocks.borrow().get(block).map(|m| m.spec.clone())
    }

    /// Number of mounted blocks.
    pub fn len(&self) -> usize {
        self.blocks.borrow().len()
    }

    /// Whether `block` is mounted.
    pub fn contains(&self, block: &BlockId) -> bool {
        self.blocks.borrow().contains_key(block)
    }

    /// Set (`Some`) or clear the `zt badge` of `block`.
    pub fn set_badge(&self, block: &BlockId, badge: Option<String>) {
        if let Some(m) = self.blocks.borrow_mut().get_mut(block) {
            m.badge = badge;
        }
    }

    /// Merge `zt meta.set` keys into `block`'s spec meta (`null` removes a key).
    pub fn merge_meta(&self, block: &BlockId, updates: &Map<String, Value>) {
        if let Some(m) = self.blocks.borrow_mut().get_mut(block) {
            for (k, v) in updates {
                match v {
                    Value::Null => m.meta.remove(k),
                    v => m.meta.insert(k.clone(), v.clone()),
                };
            }
        }
    }

    /// Report every paint of views mounted from now on (probes measure painted frames).
    pub fn set_paint_hook(&self, hook: PaintHook) {
        self.paint.replace(Some(hook));
    }
}

/// A factory wrapper recording host + views in the [`Hub`].
struct Tap(Rc<dyn BlockViewFactory>, Rc<Hub>);

impl BlockViewFactory for Tap {
    fn kind(&self) -> &'static str {
        self.0.kind()
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        self.1.host.replace(Some(host.clone()));
        let inner = self.0.create(spec.clone(), host, window, cx)?;
        let (id, view) = (inner.block_id().clone(), inner.view());
        let shown = match self.1.paint.borrow().clone() {
            Some(hook) => cx.new(|_| PaintTap(view.clone(), id.clone(), hook)).into(),
            None => view.clone(),
        };
        self.1.blocks.borrow_mut().insert(id, Mounted { view, spec, badge: None, meta: Map::new() });
        Ok(Box::new(Tapped(inner, shown, self.1.clone())))
    }
}

/// Wraps a view with a paint probe painted right after it.
struct PaintTap(AnyView, BlockId, PaintHook);

impl Render for PaintTap {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (id, hook) = (self.1.clone(), self.2.clone());
        let probe = canvas(|_, _, _| (), move |_, _, _, cx| hook(&id, cx));
        div().size_full().relative().child(self.0.clone()).child(probe.absolute().size_full())
    }
}

/// A mounted view (inner block, view shown, hub) plus the hub's overlays.
struct Tapped(Box<dyn BlockView>, AnyView, Rc<Hub>);

impl Drop for Tapped {
    fn drop(&mut self) {
        self.2.blocks.borrow_mut().remove(self.0.block_id());
    }
}

impl BlockView for Tapped {
    fn kind(&self) -> &'static str {
        self.0.kind()
    }
    fn block_id(&self) -> &BlockId {
        self.0.block_id()
    }
    fn view(&self) -> AnyView {
        self.1.clone()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.focus_handle(cx)
    }
    fn header(&self, cx: &App) -> BlockHeader {
        let mut h = self.0.header(cx);
        if let Some(b) = self.2.blocks.borrow().get(self.0.block_id()).and_then(|m| m.badge.clone()) {
            h.badge = Some(b);
        }
        h
    }
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        self.0.handle_command(cmd, window, cx)
    }
    fn set_focused(&self, focused: bool, window: &mut Window, cx: &mut App) {
        self.0.set_focused(focused, window, cx);
    }
    fn spec(&self, cx: &App) -> BlockSpec {
        let mut s = self.0.spec(cx);
        if let Some(m) = self.2.blocks.borrow().get(self.0.block_id()) {
            s.meta.extend(m.meta.clone());
        }
        s
    }
}
