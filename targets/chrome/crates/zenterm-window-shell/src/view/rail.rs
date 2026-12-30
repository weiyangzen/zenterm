//! The slim, collapsible, term-first widget rail on the right edge.

use super::icons::{Icon, icon};
use super::pane::TooltipView;
use super::{SETTINGS_KIND, WindowShell};
use crate::geometry::rail_width;
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Window, div, prelude::*, px,
};
use zenterm_view_api::ThemeMode;

/// Side of a rail button (on the 4 px grid, centred in the 40 px rail).
const BUTTON: f32 = 28.0;

impl WindowShell {
    pub(super) fn render_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let w = rail_width(t, self.rail_collapsed);
        let base = div()
            .id("widget-rail")
            .w(px(w))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .py(px(s.sm))
            .gap(px(s.xs))
            .bg(c.rail)
            .border_l_1()
            .border_color(c.hairline);
        if self.rail_collapsed {
            return base
                .justify_end()
                .child(self.rail_toggle(
                    Icon::ChevronLeft,
                    zenterm_view_api::platform::shortcut_hint(
                        "Show widgets  ⌘\\",
                        "Show widgets  Ctrl+Shift+\\",
                    ),
                    cx,
                ))
                .into_any_element();
        }
        let focused_kind = self
            .focus_target()
            .and_then(|b| self.core.spec(&b).map(|s| s.view.clone()));
        let mut launchers = Vec::new();
        let mut settings = None;
        for (ix, item) in self.rail_items.iter().enumerate() {
            let active = focused_kind.as_deref() == Some(item.view.as_str());
            let el = self.rail_button(ix, &item.view, item.icon, item.label.clone(), active, cx);
            if item.view == SETTINGS_KIND {
                settings = Some(el);
            } else {
                launchers.push(el);
            }
        }
        base.children(launchers)
            .child(
                div()
                    .w(px(s.md + s.sm))
                    .h(px(t.geometry.hairline))
                    .my(px(s.xxs))
                    .bg(c.hairline),
            )
            .child(self.call_grid_button(cx))
            .child(self.optimize_layout_button(cx))
            .child(div().flex_1())
            .child(self.theme_button(cx))
            .children(settings)
            .child(
                div()
                    .w(px(s.md + s.sm))
                    .h(px(t.geometry.hairline))
                    .my(px(s.xxs))
                    .bg(c.hairline),
            )
            .child(self.rail_toggle(
                Icon::ChevronRight,
                zenterm_view_api::platform::shortcut_hint("Hide widgets  ⌘\\", "Hide widgets  Ctrl+Shift+\\"),
                cx,
            ))
            .into_any_element()
    }

    fn rail_button(
        &self,
        ix: usize,
        view_kind: &str,
        glyph: Icon,
        label: SharedString,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &self.colors;
        let hover = !self.style.ignore_hover;
        let t = &self.tokens;
        let s = &t.spacing;
        let inset = (t.geometry.widget_rail_width - BUTTON) / 2.0;
        let (tip_colors, tip_tokens) = (self.colors.clone(), self.tokens.clone());
        let debug_id = format!("rail-item-{view_kind}");
        div()
            .id(("rail-item", ix))
            .debug_selector(move || debug_id.clone())
            .relative()
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(t.geometry.tab_radius))
            .cursor_pointer()
            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
            .when(active, |d| d.bg(c.selected))
            .child(icon(glyph, s.lg, if active { c.text } else { c.text_secondary }))
            .when(active, |d| {
                // Accent indicator flush with the rail's leading hairline.
                d.child(
                    div()
                        .absolute()
                        .left(px(-inset))
                        .top(px((BUTTON - s.lg) / 2.0))
                        .w(px(t.geometry.gutter_tick_width))
                        .h(px(s.lg))
                        .rounded_full()
                        .bg(c.ring),
                )
            })
            .when(hover, |d| {
                d.tooltip(move |_window, cx| {
                    TooltipView::build(label.clone(), tip_colors.clone(), tip_tokens.clone(), cx).into()
                })
            })
            .on_click(cx.listener(move |this, _, window: &mut Window, cx| {
                this.activate_rail_item(ix, window, cx);
            }))
            .into_any_element()
    }

    /// Right-sidebar `Call for Grid` (`#N`) summon button (`CHR-026`, `DEC-22`).
    fn call_grid_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = &self.colors;
        let hover = !self.style.ignore_hover;
        let t = &self.tokens;
        let s = &t.spacing;
        let active = self.call_grid.is_some();
        let inset = (t.geometry.widget_rail_width - BUTTON) / 2.0;
        let (tip_colors, tip_tokens) = (self.colors.clone(), self.tokens.clone());
        div()
            .id("rail-call-grid")
            .debug_selector(|| "rail-call-grid".into())
            .relative()
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(t.geometry.tab_radius))
            .cursor_pointer()
            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
            .when(active, |d| d.bg(c.selected))
            .child(icon(Icon::GridCall, s.lg, if active { c.ring } else { c.text_secondary }))
            .when(active, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(-inset))
                        .top(px((BUTTON - s.lg) / 2.0))
                        .w(px(t.geometry.gutter_tick_width))
                        .h(px(s.lg))
                        .rounded_full()
                        .bg(c.ring),
                )
            })
            .when(hover, |d| {
                d.tooltip(move |_window, cx| {
                    TooltipView::build(
                        "Call for Grid (#N) — move grid to this PAGE".into(),
                        tip_colors.clone(),
                        tip_tokens.clone(),
                        cx,
                    )
                    .into()
                })
            })
            .on_click(cx.listener(|this, _, window, cx| this.toggle_call_grid_drawer(window, cx)))
            .into_any_element()
    }

    /// Right-sidebar One-Click Pinned-First Optimize Grid Layout button (`CHR-026`, `DEC-21`).
    fn optimize_layout_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = &self.colors;
        let hover = !self.style.ignore_hover;
        let t = &self.tokens;
        let s = &t.spacing;
        let (tip_colors, tip_tokens) = (self.colors.clone(), self.tokens.clone());
        div()
            .id("rail-optimize-layout")
            .debug_selector(|| "rail-optimize-layout".into())
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(t.geometry.tab_radius))
            .cursor_pointer()
            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
            .child(icon(Icon::LayoutGrid, s.lg, c.text_secondary))
            .when(hover, |d| {
                d.tooltip(move |_window, cx| {
                    TooltipView::build(
                        "Optimize Grid Layout (Pinned First)".into(),
                        tip_colors.clone(),
                        tip_tokens.clone(),
                        cx,
                    )
                    .into()
                })
            })
            .on_click(cx.listener(|this, _, window, cx| this.optimize_active_page_layout(window, cx)))
            .into_any_element()
    }

    /// Moon in light mode, sun in dark mode: one click pins the other theme (V131 §2.3).
    fn theme_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = &self.colors;
        let hover = !self.style.ignore_hover;
        let t = &self.tokens;
        let (glyph, tip) = match t.mode {
            ThemeMode::Light => (Icon::Moon, "Dark theme"),
            ThemeMode::Dark => (Icon::Sun, "Light theme"),
        };
        let (tip_colors, tip_tokens) = (self.colors.clone(), self.tokens.clone());
        div()
            .id("rail-theme")
            .debug_selector(|| "rail-theme".into())
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(t.geometry.tab_radius))
            .cursor_pointer()
            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
            .child(icon(glyph, t.spacing.lg, c.text_secondary))
            .when(hover, |d| {
                d.tooltip(move |_window, cx| {
                    TooltipView::build(tip.into(), tip_colors.clone(), tip_tokens.clone(), cx).into()
                })
            })
            .on_click(cx.listener(|this, _, window, cx| this.toggle_theme(window, cx)))
            .into_any_element()
    }

    fn rail_toggle(&self, glyph: Icon, tip: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let c = &self.colors;
        let hover = !self.style.ignore_hover;
        let s = &self.tokens.spacing;
        let (tip_colors, tip_tokens) = (self.colors.clone(), self.tokens.clone());
        div()
            .id("rail-toggle")
            .size(px(s.lg + s.xs))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(s.xs))
            .cursor_pointer()
            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
            .child(icon(glyph, s.md, c.text_muted))
            .when(hover, |d| {
                d.tooltip(move |_window, cx| {
                    TooltipView::build(tip.into(), tip_colors.clone(), tip_tokens.clone(), cx).into()
                })
            })
            .on_click(cx.listener(|this, _, _window, cx| this.toggle_rail(cx)))
            .into_any_element()
    }
}
