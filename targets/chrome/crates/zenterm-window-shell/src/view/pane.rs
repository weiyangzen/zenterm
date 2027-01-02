//! One tiled pane: 24 px header (drag handle, kind icon, title, location, status, badge,
//! zoom chip, close / pin buttons) over the mounted block view, the hairline outline, and
//! the 1.5 px focus ring.

use super::colors::Colors;
use super::icons::{Icon, icon};
use super::{DraggedPane, WindowShell};
use gpui::{
    AnyElement, App, BorderStyle, BoxShadow, Context, Entity, FontWeight, Hsla, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Window, canvas, div, point, prelude::*, px,
    quad, transparent_black,
};
use zenterm_layout::Rect;
use zenterm_view_api::{BlockHeader, BlockId, DesignTokens, view_kind};

/// Per-pane render inputs.
pub(crate) struct PaneProps {
    pub block: BlockId,
    pub rect: Rect,
    pub focused: bool,
    pub magnified: bool,
    pub overlay: bool,
    pub grid_num: Option<u32>,
    pub pinned: bool,
}

/// A focus ring painted `outset` px outside the element bounds (so it covers the 1 px
/// hairline outline exactly), `width` thick, with `radius` corners.
pub(crate) fn ring(radius: f32, width: f32, outset: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            window.paint_quad(quad(
                b.dilate(px(outset)),
                px(radius + outset),
                transparent_black(),
                px(width),
                color,
                BorderStyle::Solid,
            ));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Soft elevation shadow from tokens.
pub(crate) fn elevation(c: &Colors, y: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: c.shadow,
        offset: point(px(0.0), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
    }]
}

/// Contract `$HOME` to `~` for display.
pub(crate) fn tildify(path: &str, home: Option<&str>) -> String {
    zenterm_view_api::platform::tildify_path(path, home)
}

impl WindowShell {
    pub(super) fn render_pane(&self, p: PaneProps, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let g = &t.geometry;
        let s = &t.spacing;
        let radius = if p.overlay { s.sm + s.xxs } else { g.tab_radius };
        let view = self.shared.view(&p.block);
        let kind = self
            .core
            .spec(&p.block)
            .map(|s| s.view.clone())
            .unwrap_or_default();
        let header = self.shared.header(&p.block, cx).unwrap_or_default();
        let kind_icon = Icon::for_kind(&kind);
        let id = p.block.to_string();
        let group: SharedString = format!("pane-{id}").into();

        let header_el = self.render_header(&p, &kind, &header, kind_icon, radius, &group, cx);
        let body = div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .rounded_b(px(radius - g.hairline))
            .when_some(view.as_ref(), |d, v| d.child(v.view()));

        let block = p.block.clone();
        div()
            .id(SharedString::from(format!("pane-{id}")))
            .group(group)
            .absolute()
            .left(px(p.rect.x))
            .top(px(p.rect.y))
            .w(px(p.rect.w))
            .h(px(p.rect.h))
            .flex()
            .flex_col()
            .rounded(px(radius))
            .bg(c.canvas)
            .border_1()
            .border_color(if p.pinned && !p.overlay {
                c.ring
            } else {
                c.hairline
            })
            // The overlay sits on the scrim, whose mouse-down dismisses it. GPUI delivers a
            // press to every hitbox under the pointer unless one occludes, so the overlay
            // must: otherwise any click inside it (Settings "+ Variable", a field, a scope
            // segment) also closed it, dropping the edit (CHR-007).
            .when(p.overlay, |d| d.shadow(elevation(c, s.sm, s.xl + s.sm)).occlude())
            .capture_any_mouse_down(cx.listener(move |this, _, window, cx| {
                this.focus_block(&block, window, cx);
            }))
            .child(header_el)
            .child(body)
            .when(p.focused, |d| {
                d.child(ring(radius - g.hairline, g.focus_ring_width, g.hairline, c.ring))
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_header(
        &self,
        p: &PaneProps,
        kind: &str,
        header: &BlockHeader,
        kind_icon: Icon,
        radius: f32,
        group: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let g = &t.geometry;
        let s = &t.spacing;
        let ty = &t.typography;
        let id = p.block.to_string();
        let title: SharedString = if header.title.is_empty() {
            "untitled".into()
        } else {
            header.title.clone().into()
        };
        let active = p.focused;
        let (fg, path_fg) = if active {
            (c.text, c.text_secondary)
        } else {
            (c.text_secondary, c.text_muted)
        };
        let location = header
            .location
            .as_deref()
            .map(|l| tildify(l, self.home.as_deref()));

        let grid_num_sel = format!("pane-grid-num-{id}");
        // Text and icons of inactive headers sit at the tokens' inactive opacity (60 %).
        let content = div()
            .flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .gap(px(s.xs + s.xxs))
            .when(!active && !p.pinned, |d| d.opacity(c.inactive_header_opacity))
            .when(!p.overlay, |d| {
                d.when_some(p.grid_num, |d, num| {
                    let sel = grid_num_sel.clone();
                    d.child(
                        div()
                            .id(SharedString::from(format!("grid-num-{id}")))
                            .debug_selector(move || sel.clone())
                            .flex_shrink_0()
                            .h(px(16.0))
                            .px(px(4.0))
                            .flex()
                            .items_center()
                            .rounded(px(3.0))
                            .bg(if p.pinned { c.selected } else { c.hover })
                            .border_1()
                            .border_color(if p.pinned { c.ring } else { c.hairline })
                            .font_family(ty.mono_family.clone())
                            .text_size(px((ty.ui_size_small - 1.0).max(9.0)))
                            .font_weight(if p.pinned {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if p.pinned { c.ring } else { c.text_secondary })
                            .child(SharedString::from(format!("#{num}"))),
                    )
                })
            })
            .child(div().flex_none().child(icon(kind_icon, ty.ui_size_small, fg)))
            .child(
                div()
                    .flex_shrink()
                    .min_w_0()
                    .truncate()
                    .text_color(fg)
                    .when(active, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(title.clone()),
            )
            .when_some(c.status(header.status), |d, col| {
                d.child(div().flex_shrink_0().size(px(6.0)).rounded_full().bg(col))
            })
            // The location takes the remaining width (flex basis 0) so it truncates with an
            // ellipsis instead of being clipped.
            .map(|d| match location {
                Some(loc) => d
                    .child(div().flex_shrink_0().text_color(c.text_muted).child("·"))
                    .child(div().flex_1().min_w_0().truncate().text_color(path_fg).child(loc)),
                None => d.child(div().flex_1()),
            })
            .when_some(header.badge.clone(), |d, badge| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .h(px(16.0))
                        .px(px(s.xs + s.xxs))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(c.selected)
                        .text_color(c.text_secondary)
                        .text_size(px(ty.ui_size_small - 1.0))
                        .child(badge),
                )
            })
            .when(p.magnified, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .h(px(16.0))
                        .px(px(s.xs + s.xxs))
                        .flex()
                        .items_center()
                        .gap(px(s.xs))
                        .rounded(px(s.xs))
                        .border_1()
                        .border_color(c.hairline_strong)
                        .text_color(c.text_secondary)
                        .text_size(px(ty.ui_size_small - 1.0))
                        .child("Zoomed")
                        .child(
                            div()
                                .text_color(c.text_muted)
                                .child(zenterm_view_api::platform::shortcut_hint("⌘M", "Ctrl+Shift+M")),
                        ),
                )
            });

        let mut buttons = div().flex().flex_shrink_0().items_center().gap(px(s.xxs));
        if p.overlay {
            let pin = self.header_button(
                &format!("pin-{id}"),
                Icon::Pin,
                "Pin pane to layout",
                true,
                None,
                group,
                cx,
                |this, window, cx| this.pin_overlay(window, cx),
            );
            buttons = buttons.child(pin);
        } else {
            let block_pin = p.block.clone();
            let show_ctrl = p.pinned || active || !self.style.ignore_hover;
            let pin_btn = self.header_button(
                &format!("pane-pin-{id}"),
                Icon::Thumbtack,
                if p.pinned { "Unpin pane" } else { "Pin pane" },
                show_ctrl,
                p.pinned.then_some(c.ring),
                group,
                cx,
                move |this, window, cx| this.toggle_pane_pin(&block_pin, window, cx),
            );
            let block_min = p.block.clone();
            let min_btn = self.header_button(
                &format!("pane-min-{id}"),
                Icon::Minimize,
                "Minimize pane to PAGE dock",
                show_ctrl,
                None,
                group,
                cx,
                move |this, window, cx| this.minimize_pane(&block_min, window, cx),
            );
            buttons = buttons.child(pin_btn).child(min_btn);
            if !self.core.is_active_workspace_archived() {
                let block_arch = p.block.clone();
                let arch_btn = self.header_button(
                    &format!("pane-archive-{id}"),
                    Icon::Archive,
                    "Archive pane to Archived TAB",
                    show_ctrl,
                    None,
                    group,
                    cx,
                    move |this, window, cx| this.archive_pane(&block_arch, window, cx),
                );
                buttons = buttons.child(arch_btn);
            }
        }
        // Keep `×` always visible on focused panes, overlays, and interactive right-rail
        // tool/widget panes (`files`, `hosts`, `tunnels`, `snippets`, `sysinfo`, `processes`,
        // `preview`, `settings`) while keeping `ignore_hover` golden renders unchanged.
        let close_pinned = active || p.overlay || (!self.style.ignore_hover && kind != view_kind::TERM);
        let block = p.block.clone();
        let close = self.header_button(
            &format!("close-{id}"),
            Icon::Close,
            "Close pane",
            close_pinned,
            None,
            group,
            cx,
            move |this, window, cx| this.close_block(&block, window, cx),
        );
        buttons = buttons.child(close);

        let ghost_colors = self.colors.clone();
        let ghost_font = ty.ui_family.clone();
        let ghost_size = ty.ui_size_small;
        let drag = DraggedPane {
            block: p.block.clone(),
            title,
            icon: kind_icon,
        };
        let blk_ctx = p.block.clone();
        let gnum_ctx = p.grid_num;
        div()
            .id(SharedString::from(format!("hdr-{id}")))
            .h(px(g.pane_header_height - g.hairline))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(s.sm))
            .pl(px(s.sm))
            .pr(px(s.xs))
            .bg(c.header)
            .rounded_t(px(radius - g.hairline))
            .border_b_1()
            .border_color(c.hairline_strong)
            .font_family(ty.ui_family.clone())
            .text_size(px(ty.ui_size_small))
            .when(!p.overlay, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_pane_context_menu(
                            blk_ctx.clone(),
                            gnum_ctx,
                            f32::from(ev.position.x),
                            f32::from(ev.position.y),
                            cx,
                        );
                    }),
                )
                .on_drag(drag, move |pane, offset, _window, cx| {
                    let colors = ghost_colors.clone();
                    let font = ghost_font.clone();
                    let pane = pane.clone();
                    cx.new(move |_| DragGhost {
                        pane,
                        offset,
                        colors,
                        font,
                        size: ghost_size,
                    })
                })
            })
            .child(content)
            .child(buttons)
            .into_any_element()
    }

    /// A 16 px header icon button (hover surface, always visible when `pinned`, otherwise
    /// revealed on pane hover so labels never shift).
    #[allow(clippy::too_many_arguments)]
    fn header_button(
        &self,
        id: &str,
        glyph: Icon,
        tip: &'static str,
        pinned: bool,
        tint: Option<Hsla>,
        group: &SharedString,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let c = &self.colors;
        let hover = !self.style.ignore_hover;
        let s = &self.tokens.spacing;
        let debug_id = id.to_owned();
        let (tip_colors, tip_tokens) = (self.colors.clone(), self.tokens.clone());
        let glyph_color = tint.unwrap_or(if pinned { c.text_secondary } else { c.text_muted });
        div()
            .id(SharedString::from(id.to_owned()))
            .debug_selector(move || debug_id.clone())
            .size(px(s.lg))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(s.xs))
            .cursor_pointer()
            .when(tint.is_some(), |d| d.bg(c.selected))
            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
            .when(!pinned, |d| {
                // Without pointer hover (golden renders) unpinned buttons stay hidden, as
                // they are whenever the pointer is elsewhere.
                d.invisible()
                    .when(hover, |d| d.group_hover(group.clone(), |d| d.visible()))
            })
            .child(icon(glyph, s.sm + s.xxs, glyph_color))
            .when(hover, |d| {
                d.tooltip(move |_window, cx| {
                    TooltipView::build(tip.into(), tip_colors.clone(), tip_tokens.clone(), cx).into()
                })
            })
            // Prevent the parent header's `.on_drag(...)` from hijacking clicks on `×` / `Pin`.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                on_click(this, window, cx);
            }))
            .into_any_element()
    }
}

/// The floating pill shown under the cursor while a pane is dragged.
pub(crate) struct DragGhost {
    pane: DraggedPane,
    offset: Point<Pixels>,
    colors: Colors,
    font: String,
    size: f32,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let c = &self.colors;
        let w = 180.0;
        // The drag root sits at `mouse - offset`; margins centre the pill on the cursor.
        div()
            .ml(self.offset.x - px(w / 2.0))
            .mt(self.offset.y - px(14.0))
            .child(
                div()
                    .w(px(w))
                    .h(px(28.0))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(6.0))
                    .bg(c.elevated)
                    .border_1()
                    .border_color(c.hairline_strong)
                    .shadow(elevation(c, 8.0, 24.0))
                    .font_family(self.font.clone())
                    .text_size(px(self.size))
                    .text_color(c.text)
                    .child(icon(self.pane.icon, self.size, c.text_secondary))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(self.pane.title.clone()),
                    ),
            )
    }
}

/// Simple token-styled tooltip.
pub(crate) struct TooltipView {
    pub text: SharedString,
    pub colors: Colors,
    pub tokens: DesignTokens,
}

impl TooltipView {
    pub fn build(text: SharedString, colors: Colors, tokens: DesignTokens, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self { text, colors, tokens })
    }
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let c = &self.colors;
        let s = &self.tokens.spacing;
        div()
            .px(px(s.sm))
            .py(px(s.xs))
            .rounded(px(s.xs))
            .bg(c.elevated)
            .border_1()
            .border_color(c.hairline_strong)
            .shadow(elevation(c, s.xs, s.md))
            .font_family(self.tokens.typography.ui_family.clone())
            .text_size(px(self.tokens.typography.ui_size_small))
            .text_color(c.text)
            .child(self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tildify_only_contracts_whole_components() {
        assert_eq!(tildify("/Users/dev/Github", Some("/Users/dev")), "~/Github");
        assert_eq!(tildify("/Users/dev", Some("/Users/dev")), "~");
        assert_eq!(tildify("/Users/devops/x", Some("/Users/dev")), "/Users/devops/x");
        assert_eq!(tildify("/tmp", None), "/tmp");
    }
}
