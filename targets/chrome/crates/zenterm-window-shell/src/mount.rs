//! Mounting blocks: resolve a spec's view kind through the [`BlockViewRegistry`], falling
//! back to a token-styled placeholder pane for unknown kinds or failing factories (the
//! shell never names a leaf view type; it only knows kinds).

use gpui::{
    AnyView, App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    ParentElement, Render, Styled, Window, div, px,
};
use std::rc::Rc;
use zenterm_two_layer_tabbar::palette::hsla;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, DesignTokens};

/// Kind reported by placeholder panes.
pub const PLACEHOLDER_KIND: &str = "placeholder";

/// How a spec will be mounted.
#[derive(Clone)]
pub enum MountPlan {
    /// A registered factory creates the view.
    Factory(Rc<dyn BlockViewFactory>),
    /// No factory for this kind: show a placeholder pane.
    Placeholder {
        /// The unknown kind (empty when the persisted row was missing).
        kind: String,
    },
}

impl std::fmt::Debug for MountPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MountPlan::Factory(fac) => f.debug_tuple("Factory").field(&fac.kind()).finish(),
            MountPlan::Placeholder { kind } => f.debug_struct("Placeholder").field("kind", kind).finish(),
        }
    }
}

/// Resolve `kind` against the registry.
pub fn plan_mount(registry: &BlockViewRegistry, kind: &str) -> MountPlan {
    match registry.get(kind) {
        Some(f) => MountPlan::Factory(f),
        None => MountPlan::Placeholder {
            kind: kind.to_owned(),
        },
    }
}

/// Header shown on a placeholder pane.
pub fn placeholder_header(spec: &BlockSpec) -> BlockHeader {
    let title = if spec.view.is_empty() {
        "Missing block".to_owned()
    } else {
        format!("{} · unavailable", spec.view)
    };
    BlockHeader {
        title,
        location: spec.cwd.clone(),
        status: BlockStatus::Idle,
        badge: None,
    }
}

/// Create the view for `spec`: through its factory, or a placeholder when the kind is
/// unknown or the factory fails (the failure is shown in the pane and logged).
pub fn mount(
    registry: &BlockViewRegistry,
    spec: BlockSpec,
    host: Rc<dyn ShellHostApi>,
    tokens: &DesignTokens,
    window: &mut Window,
    cx: &mut App,
) -> Box<dyn BlockView> {
    match plan_mount(registry, &spec.view) {
        MountPlan::Factory(f) => match f.create(spec.clone(), host, window, cx) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(kind = %spec.view, error = %e, "block factory failed; mounting placeholder");
                placeholder(spec, tokens, Some(format!("{e:#}")), cx)
            }
        },
        MountPlan::Placeholder { .. } => placeholder(spec, tokens, None, cx),
    }
}

/// A placeholder block for `spec` (keeps the original spec so it persists unchanged).
pub fn placeholder(
    spec: BlockSpec,
    tokens: &DesignTokens,
    error: Option<String>,
    cx: &mut App,
) -> Box<dyn BlockView> {
    let view = cx.new(|cx| PlaceholderView {
        tokens: tokens.clone(),
        kind: spec.view.clone(),
        error,
        focus: cx.focus_handle(),
    });
    Box::new(PlaceholderBlock { view, spec })
}

/// The placeholder pane body.
pub struct PlaceholderView {
    tokens: DesignTokens,
    kind: String,
    error: Option<String>,
    focus: FocusHandle,
}

impl Focusable for PlaceholderView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PlaceholderView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.tokens;
        let s = &t.spacing;
        let headline = if self.kind.is_empty() {
            "This pane's view could not be restored".to_owned()
        } else {
            format!("No view is registered for “{}”", self.kind)
        };
        let detail = self
            .error
            .clone()
            .unwrap_or_else(|| "Install or enable the view that provides this block kind.".to_owned());
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(s.sm))
            .bg(hsla(t.surface.canvas))
            .font_family(t.typography.ui_family.clone())
            .child(
                div()
                    .size(px(s.xl + s.sm))
                    .rounded(px(t.geometry.tab_radius))
                    .border_1()
                    .border_dashed()
                    .border_color(hsla(t.hairline_strong.alpha(0.5)))
                    .bg(hsla(t.surface.selected)),
            )
            .child(
                div()
                    .text_size(px(t.typography.ui_size))
                    .text_color(hsla(t.text.secondary))
                    .child(headline),
            )
            .child(
                div()
                    .max_w(px(360.0))
                    .text_size(px(t.typography.ui_size_small))
                    .text_color(hsla(t.text.muted))
                    .child(detail),
            )
    }
}

/// [`BlockView`] wrapper for [`PlaceholderView`].
pub struct PlaceholderBlock {
    view: Entity<PlaceholderView>,
    spec: BlockSpec,
}

impl BlockView for PlaceholderBlock {
    fn kind(&self) -> &'static str {
        PLACEHOLDER_KIND
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus.clone()
    }
    fn header(&self, _cx: &App) -> BlockHeader {
        placeholder_header(&self.spec)
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::view_kind;

    struct NopFactory;
    impl BlockViewFactory for NopFactory {
        fn kind(&self) -> &'static str {
            view_kind::TERM
        }
        fn create(
            &self,
            _spec: BlockSpec,
            _host: Rc<dyn ShellHostApi>,
            _window: &mut Window,
            _cx: &mut App,
        ) -> anyhow::Result<Box<dyn BlockView>> {
            anyhow::bail!("not used in headless tests")
        }
    }

    #[test]
    fn unknown_view_kind_placeholder() {
        let mut reg = BlockViewRegistry::new();
        reg.register(Rc::new(NopFactory));
        assert!(matches!(plan_mount(&reg, view_kind::TERM), MountPlan::Factory(_)));
        match plan_mount(&reg, "settings") {
            MountPlan::Placeholder { kind } => assert_eq!(kind, "settings"),
            other => panic!("expected placeholder, got {other:?}"),
        }
        let spec = BlockSpec::new(BlockId::new("blk-x"), "settings").with_cwd("/w");
        let h = placeholder_header(&spec);
        assert!(h.title.contains("settings"));
        assert_eq!(h.location.as_deref(), Some("/w"));
        assert_eq!(h.status, BlockStatus::Idle);
        assert_eq!(
            placeholder_header(&BlockSpec::new(BlockId::new("b"), "")).title,
            "Missing block"
        );
    }
}
