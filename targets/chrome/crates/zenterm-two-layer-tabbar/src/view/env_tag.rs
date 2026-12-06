//! The `ENV` indicator on TAB (Layer 1) and PAGE (Layer 2) chips whose env layer is
//! non-empty, styled like the SSH tag (hairline outline, mono 12 px, `text.muted`). Its
//! tooltip lists variable names only, never values (`ENV_SETTINGS_SPEC.md` §7).

use super::TwoLayerTabBar;
use super::text::{TextCache, TextRole};
use crate::metrics::ChromeMetrics;
use crate::palette::hsla;
use gpui::{
    AnyElement, AnyView, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString, Styled,
    Window, div, prelude::*, px,
};
use zenterm_view_api::DesignTokens;
use zenterm_view_api::tokens::Typography;

/// The indicator text.
pub(super) const ENV_TAG: &str = "ENV";

/// Width of the indicator including its outline.
pub(super) fn env_tag_width(text: &mut TextCache, window: &Window, t: &Typography, m: &ChromeMetrics) -> f32 {
    text.width(window, t, TextRole::Mono, ENV_TAG) + 2.0 * m.inner_gap_tight + 2.0
}

impl TwoLayerTabBar {
    /// The `ENV` tag with a names-only tooltip (no tooltip when hover is disabled).
    pub(super) fn env_tag(&self, id: (&'static str, usize), names: &str) -> AnyElement {
        let m = self.metrics;
        let p = &self.palette;
        let t = &self.tokens.typography;
        let tag = div()
            .id(id)
            .flex_shrink_0()
            .ml(px(m.inner_gap_tight))
            .h(px(m.badge_h))
            .px(px(m.inner_gap_tight))
            .flex()
            .items_center()
            .rounded(px(m.radius_sm))
            .border_1()
            .border_color(p.hairline_strong)
            .font_family(t.mono_family.clone())
            .text_size(px(t.ui_size_small))
            .line_height(px(m.badge_h))
            .text_color(p.text_muted)
            .child(ENV_TAG);
        if !self.hover_enabled {
            return tag.into_any_element();
        }
        let text: SharedString = format!("Environment: {names}").into();
        let tokens = self.tokens.clone();
        tag.tooltip(move |_, cx: &mut App| -> AnyView {
            let (text, tokens) = (text.clone(), tokens.clone());
            cx.new(|_| EnvTip { text, tokens }).into()
        })
        .into_any_element()
    }
}

/// Tooltip bubble for the indicator.
struct EnvTip {
    text: SharedString,
    tokens: DesignTokens,
}

impl Render for EnvTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = &self.tokens;
        let s = &t.spacing;
        div()
            .max_w(px(360.0))
            .px(px(s.sm))
            .py(px(s.xs))
            .rounded(px(s.xs))
            .bg(hsla(t.surface.elevated))
            .border_1()
            .border_color(hsla(t.hairline_strong))
            .shadow_md()
            .font_family(t.typography.ui_family.clone())
            .text_size(px(t.typography.ui_size_small))
            .text_color(hsla(t.text.primary))
            .child(self.text.clone())
    }
}
