//! Layer 1: the 34 px workspace rail (traffic-light inset, accent dots, `!N` badges,
//! connected active-card silhouette, overflow fade, `[+]`).

use super::env_tag::env_tag_width;
use super::paint;
use super::text::{TextCache, TextRole, with_tnum};
use super::{Hover, Layer, Rename, TwoLayerTabBar};
use crate::events::{TabBarEvent, TabHit};
use crate::labels::badge_text;
use crate::metrics::ChromeMetrics;
use crate::snapshot::L1Card;
use gpui::{
    AnyElement, Bounds, ContentMask, Context, CursorStyle, ElementInputHandler, FontWeight, MouseButton,
    ScrollWheelEvent, SharedString, TextRun, UnderlineStyle, Window, WindowControlArea, canvas, div, font,
    linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use std::time::Instant;
use zenterm_view_api::tokens::Typography;

/// What Layer 2 / parent render needs from Layer 1 this frame.
pub(super) struct L1Info {
    /// A tween is running.
    pub animating: bool,
}

/// Intrinsic width of a card: pad · dot · label · [ssh] · [badge] · close · pad.
fn natural_width(
    text: &mut TextCache,
    window: &Window,
    t: &Typography,
    m: &ChromeMetrics,
    c: &L1Card,
) -> f32 {
    let mut w = m.l1.pad_x + m.dot + m.inner_gap + text.width(window, t, TextRole::Label, &c.label);
    if c.pinned {
        w += m.icon + m.inner_gap_tight;
    }
    if !c.connection.is_local() {
        w += m.inner_gap_tight + ssh_tag_width(text, window, t, m);
    }
    if c.env.is_some() {
        w += m.inner_gap_tight + env_tag_width(text, window, t, m);
    }
    if let Some(b) = badge_text(c.attention) {
        w += m.inner_gap_tight + badge_width(text, window, t, m, &b);
    }
    w + m.inner_gap_tight + m.close_hit + (m.l1.pad_x - m.inner_gap_tight)
}

fn badge_width(text: &mut TextCache, window: &Window, t: &Typography, m: &ChromeMetrics, b: &str) -> f32 {
    (text.width(window, t, TextRole::Badge, b) + 2.0 * m.inner_gap_tight).max(m.badge_h)
}

fn ssh_tag_width(text: &mut TextCache, window: &Window, t: &Typography, m: &ChromeMetrics) -> f32 {
    text.width(window, t, TextRole::Mono, SSH_TAG) + 2.0 * m.inner_gap_tight + 2.0
}

const SSH_TAG: &str = "ssh";
const APP_MENU_W: f32 = 26.0;
const APP_MENU_H: f32 = 24.0;
const WIN_BTN_W: f32 = 36.0;
const WIN_CONTROLS_W: f32 = WIN_BTN_W * 3.0;
/// Viewport horizontal overscan (px) for virtualized L1/L2 tab strips (`CHR-017`).
pub(super) const TAB_OVERSCAN_PX: f32 = 160.0;
/// Minimum width (px) of a Layer-1 card while its inline rename field is active (`CHR-019`).
const L1_RENAME_MIN_W: f32 = 180.0;
/// Expanded maximum width (px) available to an actively renamed L1/L2 tab (`CHR-019`).
pub(super) const RENAME_MAX_W: f32 = 260.0;
/// Top-edge inset (px) applied to Windows `WindowControlArea` hitboxes while floating so
/// `WM_NCHITTEST` reaches `HTTOP` / `HTTOPLEFT` / `HTTOPRIGHT` (`CHR-020`).
pub const WIN_TOP_RESIZE_INSET_PX: f32 = 6.0;

/// Compute the top-edge inset (px) for `WindowControlArea` hit regions (`CHR-020`).
///
/// On floating Windows windows, GPUI checks `WindowControlArea::{Drag, Min, Max, Close}`
/// before `DefWindowProcW` and before its `cursor_point.y <= frame_y` (`HTTOP`) fallback.
/// Offsetting those control areas downward by `6 px` restores top-edge and top-corner
/// resizing without affecting maximized, fullscreen, macOS, or Linux windows.
#[inline]
pub const fn win_top_resize_inset(is_windows: bool, maximized: bool, fullscreen: bool) -> f32 {
    if is_windows && !maximized && !fullscreen {
        WIN_TOP_RESIZE_INSET_PX
    } else {
        0.0
    }
}

impl TwoLayerTabBar {
    pub(super) fn render_l1(
        &mut self,
        width: f32,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, L1Info) {
        let m = self.metrics;
        let sm = m.l1;
        let inset = m.l1_inset(window.is_fullscreen());
        let show_app_menu = !cfg!(target_os = "macos");
        // GPUI 0.2.2 on Windows renders a borderless DWM custom titlebar when
        // `appears_transparent` is set while still reporting `Decorations::Server`.
        let show_win_controls = cfg!(target_os = "windows")
            || (!cfg!(target_os = "macos")
                && matches!(window.window_decorations(), gpui::Decorations::Client { .. }));
        let tabs_lead = if show_app_menu {
            inset + APP_MENU_W + m.inner_gap_tight
        } else {
            inset
        };
        let trail_inset = if show_win_controls {
            m.inset_trailing + WIN_CONTROLS_W
        } else {
            m.inset_trailing
        };
        let hair = 1.0 / window.scale_factor().max(1.0);

        let renaming_idx = self.rename.as_ref().and_then(|r| match &r.target {
            TabHit::Workspace(wid) => self.snapshot.workspaces.iter().position(|c| &c.id == wid),
            TabHit::Tab(_) => None,
        });
        let rename_buf_text = self.rename.as_ref().map(|r| r.buffer.text().to_owned());
        let natural: Vec<f32> = self
            .snapshot
            .workspaces
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if renaming_idx == Some(i)
                    && let Some(ref txt) = rename_buf_text
                {
                    let tw = self
                        .text
                        .width(window, &self.tokens.typography, TextRole::Label, txt);
                    (m.l1.pad_x + m.dot + m.inner_gap + tw + 2.0 * m.inner_gap_tight + 24.0 + m.l1.pad_x)
                        .max(L1_RENAME_MIN_W)
                } else {
                    let w = natural_width(&mut self.text, window, &self.tokens.typography, &m, c);
                    if renaming_idx.is_some() {
                        w.min(sm.max_w)
                    } else {
                        w
                    }
                }
            })
            .collect();
        let keys: Vec<&str> = self.snapshot.workspaces.iter().map(|c| c.id.as_str()).collect();
        let add_gap = m.flare + m.xxs();
        let avail = (width - tabs_lead - trail_inset - m.add - add_gap).max(0.0);
        let active = self.snapshot.active_workspace;
        let dur = self.duration();
        let effective_max_w = if renaming_idx.is_some() {
            sm.max_w.max(RENAME_MAX_W)
        } else {
            sm.max_w
        };
        let drag_bounds = self.l1.press.as_ref().map_or_else(
            || (0, keys.len().saturating_sub(1)),
            |p| self.snapshot.l1_drag_range(p.index),
        );
        let frame = self.l1.frame(
            &keys,
            &natural,
            active,
            avail,
            (sm.min_w, effective_max_w, m.gap),
            m.fade,
            drag_bounds,
            dur,
            now,
        );
        self.l1_slots.clone_from(&frame.slots);
        if let Some(ri) = renaming_idx
            && let Some(g) = frame.slots.get(ri)
        {
            self.l1.scroll = crate::geometry::clamp_scroll(
                crate::geometry::reveal_scroll(self.l1.scroll, *g, avail, m.fade),
                frame.content,
                avail,
            );
        }
        let scroll = self.l1.scroll;

        let vp_left = tabs_lead - m.flare;
        let vp_w = if frame.overflow {
            avail + m.flare
        } else {
            frame.content + 2.0 * m.flare
        };
        let add_x = if frame.overflow {
            width - trail_inset - m.add
        } else {
            tabs_lead + frame.content + add_gap
        };
        let to_vp = |x: f32| m.flare + x - scroll;

        // Viewport virtualization (`CHR-017`): only materialize GPUI Div trees for L1 cards
        // intersecting `[-TAB_OVERSCAN_PX, vp_w + TAB_OVERSCAN_PX]` (plus active, dragged, or
        // actively renamed tabs). Paint order: inactive, then active silhouette, then dragged.
        let n = self.snapshot.workspaces.len();
        let vis_lo = -TAB_OVERSCAN_PX;
        let vis_hi = vp_w + TAB_OVERSCAN_PX;
        let is_renaming = |i: usize| {
            self.rename.as_ref().is_some_and(
                |r| matches!(&r.target, TabHit::Workspace(w) if *w == self.snapshot.workspaces[i].id),
            )
        };
        let mut order: Vec<usize> = (0..n)
            .filter(|&i| {
                if Some(i) == active || Some(i) == frame.dragging {
                    return false;
                }
                if is_renaming(i) {
                    return true;
                }
                let x = to_vp(frame.shown_x[i]);
                let w = frame.slots[i].w;
                x + w >= vis_lo && x <= vis_hi
            })
            .collect();
        order.extend(active.filter(|&a| Some(a) != frame.dragging));
        order.extend(frame.dragging);

        let mut tabs: Vec<AnyElement> = Vec::with_capacity(order.len() * 2 + 2);
        tabs.extend(self.l1_separators(
            &frame.shown_x,
            &frame.slots,
            active,
            frame.dragging,
            &to_vp,
            vp_w,
            hair,
        ));
        for i in order {
            let x = to_vp(frame.shown_x[i]);
            let w = frame.slots[i].w;
            tabs.push(self.l1_tab(i, x, w, Some(i) == active, hair, window, cx));
        }
        let (lead, trail) = crate::geometry::overflow_edges(scroll, frame.content, avail);
        if frame.overflow {
            if lead {
                tabs.push(self.fade(0.0, sm.row_h, true));
            }
            if trail {
                tabs.push(self.fade(vp_w - m.fade, sm.row_h, false));
            }
        }

        let info = L1Info {
            animating: frame.animating,
        };

        let content = frame.content;
        let l1_vp_bounds = std::rc::Rc::clone(&self.l1_vp_bounds);
        let viewport = div()
            .id("l1-viewport")
            .absolute()
            .left(px(vp_left))
            .top_0()
            .w(px(vp_w))
            .h(px(sm.row_h))
            .overflow_hidden()
            .occlude()
            .child(
                canvas(
                    move |b, _, _| l1_vp_bounds.set(Some(b)),
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            )
            .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _, cx| {
                let d = ev.delta.pixel_delta(px(20.0));
                let (dx, dy) = (f32::from(d.x), f32::from(d.y));
                let delta = if dx.abs() > dy.abs() { dx } else { dy };
                if this.l1.scroll_by(delta, content, avail) {
                    cx.notify();
                }
            }))
            .children(tabs);

        let top_inset = win_top_resize_inset(
            cfg!(target_os = "windows"),
            window.is_maximized(),
            window.is_fullscreen(),
        );
        let p = &self.palette;
        let row = div()
            .relative()
            .w_full()
            .h(px(sm.row_h))
            .flex_shrink_0()
            .bg(p.rail)
            // Free space is the window drag region; double-click zooms (macOS convention).
            .child(
                div()
                    .id("l1-drag-region")
                    .absolute()
                    .top(px(top_inset))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |ev, window, _| {
                        if ev.click_count >= 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .when(show_app_menu, |d| {
                        d.on_mouse_down(MouseButton::Right, |ev, window, _| {
                            window.show_window_menu(ev.position);
                        })
                    }),
            )
            // Bottom hairline; the active card's silhouette paints over it (seamless join).
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(hair))
                    .bg(p.hairline_subtle),
            )
            .when(show_app_menu, |d| {
                d.child(self.app_menu_button(inset, (sm.row_h - APP_MENU_H) / 2.0, cx))
            })
            .child(viewport)
            .child(self.add_button(
                "l1-add",
                add_x,
                sm.tab_top + (sm.tab_h - m.add) / 2.0,
                TabBarEvent::OpenFolder,
                cx,
            ))
            .when(show_win_controls, |d| {
                d.child(self.window_controls(sm.row_h, window.is_maximized(), top_inset))
            })
            .children(self.drag_listener(Layer::One, cx));
        (row.into_any_element(), info)
    }

    /// Compact 26 × 24 px `≡` app-menu trigger button at the leading edge of Row 1 (non-macOS).
    fn app_menu_button(&self, x: f32, y: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let hover_bg = p.hover;
        let hover_fg = p.text;
        div()
            .id("l1-app-menu")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(APP_MENU_W))
            .h(px(APP_MENU_H))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(self.metrics.radius))
            .occlude()
            .cursor_pointer()
            .text_color(p.text_secondary)
            .when(self.hover_enabled, |d| {
                d.hover(move |s| s.bg(hover_bg).text_color(hover_fg))
            })
            .child("≡")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    if let Some(cb) = this.on_app_menu.clone() {
                        cb(window, cx);
                    }
                }),
            )
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .into_any_element()
    }

    /// Right-aligned 36 × 34 px client window control buttons (minimize, maximize/restore, close).
    fn window_controls(&self, row_h: f32, maximized: bool, top_inset: f32) -> AnyElement {
        let p = &self.palette;
        let hover_enabled = self.hover_enabled;
        let hover_bg = p.hover;
        let hover_fg = p.text;
        let close_bg = p.error;
        let btn = |id: &'static str, area: WindowControlArea, glyph: &'static str, is_close: bool| {
            let mut d = div()
                .id(id)
                .relative()
                .w(px(WIN_BTN_W))
                .h(px(row_h))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.text_secondary)
                .when(hover_enabled, |d| {
                    d.hover(move |s| {
                        if is_close {
                            s.bg(close_bg).text_color(gpui::white())
                        } else {
                            s.bg(hover_bg).text_color(hover_fg)
                        }
                    })
                })
                .child(glyph)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            if top_inset > 0.0 {
                d = d.child(
                    div()
                        .absolute()
                        .top(px(top_inset))
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .window_control_area(area),
                );
            } else {
                d = d.window_control_area(area);
            }
            d
        };
        div()
            .id("l1-window-controls")
            .absolute()
            .right_0()
            .top_0()
            .h(px(row_h))
            .flex()
            .items_center()
            .occlude()
            .child(btn("l1-win-min", WindowControlArea::Min, "−", false).on_mouse_up(
                MouseButton::Left,
                |_, window, cx| {
                    cx.stop_propagation();
                    window.minimize_window();
                },
            ))
            .child(
                btn(
                    "l1-win-max",
                    WindowControlArea::Max,
                    if maximized { "❐" } else { "□" },
                    false,
                )
                .on_mouse_up(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.zoom_window();
                }),
            )
            .child(
                btn("l1-win-close", WindowControlArea::Close, "×", true).on_mouse_up(
                    MouseButton::Left,
                    |_, window, cx| {
                        cx.stop_propagation();
                        window.remove_window();
                    },
                ),
            )
            .into_any_element()
    }

    /// 1 px separators centred in the 2 px gaps, hidden next to the active, hovered or
    /// dragged tab (Chrome rule).
    #[allow(clippy::too_many_arguments)]
    fn l1_separators(
        &self,
        shown_x: &[f32],
        slots: &[crate::geometry::TabGeom],
        active: Option<usize>,
        dragging: Option<usize>,
        to_vp: &dyn Fn(f32) -> f32,
        vp_w: f32,
        hair: f32,
    ) -> Vec<AnyElement> {
        separators(
            &self.metrics,
            self.metrics.l1,
            shown_x,
            slots,
            |i| Some(i) == active || Some(i) == dragging || self.is_hovered(Layer::One, i),
            to_vp,
            vp_w,
            hair,
            self.palette.hairline_subtle,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn l1_tab(
        &self,
        i: usize,
        x: f32,
        w: f32,
        is_active: bool,
        hair: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = self.metrics;
        let sm = m.l1;
        let p = &self.palette;
        let card = &self.snapshot.workspaces[i];
        let hovered = self.is_hovered(Layer::One, i);
        let close_hovered = self.hover == Some(Hover::Close(Layer::One, i));
        let accent = p.accent_of(card.accent);
        let id = card.id.clone();
        let renaming = self
            .rename
            .as_ref()
            .filter(|r| matches!(&r.target, TabHit::Workspace(w) if *w == card.id));

        let mut el = div()
            .id(("l1-tab", i))
            .debug_selector(move || format!("l1-tab-{i}"))
            .absolute()
            .left(px(x))
            .top(px(sm.tab_top))
            .w(px(w))
            .h(px(sm.tab_h))
            .cursor_default();
        let is_drop_target = self.l1_drop_target.as_ref() == Some(&card.id);
        if is_drop_target {
            el = el
                .bg(p.hover)
                .border_2()
                .border_color(p.accent)
                .rounded(px(m.radius));
        } else if is_active {
            let (r, flare, fill, outline, top) = (m.radius, m.flare, p.l2, p.hairline_strong, accent);
            let body_h = sm.row_h - sm.tab_top;
            el = el.child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let body =
                            Bounds::new(point(b.origin.x + px(flare), b.origin.y), size(px(w), px(body_h)));
                        paint::silhouette(window, body, r, flare, fill);
                        paint::silhouette_outline(window, body, r, flare, hair, outline);
                        // 2 px accent stripe along the card's top edge (canon §4).
                        let stripe = Bounds::new(
                            point(body.origin.x + px(r), body.origin.y),
                            size(px((w - 2.0 * r).max(0.0)), px(2.0)),
                        );
                        window.paint_quad(gpui::fill(stripe, top));
                    },
                )
                .absolute()
                .top_0()
                .left(px(-flare))
                .w(px(w + 2.0 * flare))
                .h(px(body_h)),
            );
        } else if hovered {
            el = el.bg(p.hover).rounded(px(m.radius));
        }

        let label_color = if card.missing {
            p.text_muted
        } else if is_active {
            p.text
        } else {
            p.text_secondary
        };
        let dot = if card.missing {
            div()
                .size(px(m.dot))
                .rounded_full()
                .border_1()
                .border_color(accent)
        } else {
            div().size(px(m.dot)).rounded_full().bg(accent)
        };
        let label: AnyElement = match renaming {
            Some(r) => self.rename_field(r, sm.tab_h - 6.0, cx),
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .line_height(px(18.0))
                .text_color(label_color)
                .when(is_active, |d| {
                    d.font_weight(FontWeight(self.tokens.typography.ui_weight_active as f32))
                })
                .child(card.label.clone())
                .into_any_element(),
        };
        let t = &self.tokens.typography;
        let is_renaming_this = renaming.is_some();
        let content = div()
            .relative()
            .flex()
            .items_center()
            .h_full()
            .pl(px(sm.pad_x))
            .pr(px(if is_renaming_this {
                sm.pad_x
            } else {
                sm.pad_x - m.inner_gap_tight
            }))
            .child(dot.flex_shrink_0().mr(px(m.inner_gap)))
            .when(card.pinned && !is_renaming_this, |d| {
                let pin_color = accent;
                d.child(
                    div()
                        .id(("l1-pin", i))
                        .debug_selector(move || format!("l1-pin-{i}"))
                        .flex_shrink_0()
                        .size(px(m.icon))
                        .mr(px(m.inner_gap_tight))
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |b, _, window, _| {
                                    paint::icon(window, b, paint::Icon::Pin, 1.25, pin_color)
                                },
                            )
                            .size_full(),
                        ),
                )
            })
            .child(label)
            .when(!is_renaming_this && !card.connection.is_local(), |d| {
                d.child(
                    div()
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
                        .child(SSH_TAG),
                )
            })
            .when(!is_renaming_this, |d| {
                d.when_some(card.env.as_deref(), |d, names| {
                    d.child(self.env_tag(("l1-env", i), names))
                })
                .when_some(badge_text(card.attention), |d, b| {
                    d.child(with_tnum(
                        div()
                            .flex_shrink_0()
                            .ml(px(m.inner_gap_tight))
                            .h(px(m.badge_h))
                            .min_w(px(m.badge_h))
                            .px(px(m.inner_gap_tight))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(p.badge_bg)
                            .text_size(px(t.ui_size_small))
                            .line_height(px(m.badge_h))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.warn)
                            .child(b),
                    ))
                })
                .child(self.close_button(
                    ("l1-close", i),
                    Layer::One,
                    i,
                    is_active || hovered,
                    close_hovered,
                    if is_active { p.hover_on_l2 } else { p.hover },
                    TabBarEvent::CloseWorkspace(id.clone()),
                    cx,
                ))
            });
        let _ = window;

        let key = id.as_str().to_owned();
        let id_sel = id.clone();
        let id_mid = id.clone();
        let id_ctx = id;
        el.child(content)
            .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                if *h {
                    this.set_hover(Some(Hover::Tab(Layer::One, i)), cx);
                } else if this.hover == Some(Hover::Tab(Layer::One, i)) {
                    this.set_hover(None, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    if this
                        .rename
                        .as_ref()
                        .is_some_and(|r| matches!(&r.target, TabHit::Workspace(w) if *w == id_sel))
                    {
                        cx.stop_propagation();
                        return;
                    }
                    if ev.click_count >= 2 {
                        this.l1.press = None;
                        this.begin_rename(TabHit::Workspace(id_sel.clone()), window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if !is_active {
                        cx.emit(TabBarEvent::SelectWorkspace(id_sel.clone()));
                    }
                    this.l1
                        .arm_at(&key, i, f32::from(ev.position.x), f32::from(ev.position.y));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.on_release(Layer::One, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.on_release(Layer::One, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |_, _, _, cx| cx.emit(TabBarEvent::CloseWorkspace(id_mid.clone()))),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.emit(TabBarEvent::ContextMenu {
                        target: TabHit::Workspace(id_ctx.clone()),
                        x: f32::from(ev.position.x),
                        y: f32::from(ev.position.y),
                    })
                }),
            )
            .into_any_element()
    }

    pub(super) fn is_hovered(&self, layer: Layer, i: usize) -> bool {
        matches!(self.hover, Some(Hover::Tab(l, j) | Hover::Close(l, j)) if l == layer && j == i)
    }

    /// Edge fade over overflowing content (`chrome.overflow.fade`).
    pub(super) fn fade(&self, x: f32, h: f32, leading: bool) -> AnyElement {
        let solid = self.palette.rail;
        let clear = solid.opacity(0.0);
        let bg = if leading {
            linear_gradient(90.0, linear_color_stop(solid, 0.0), linear_color_stop(clear, 1.0))
        } else {
            linear_gradient(90.0, linear_color_stop(clear, 0.0), linear_color_stop(solid, 1.0))
        };
        div()
            .absolute()
            .left(px(x))
            .top_0()
            .w(px(self.metrics.fade))
            .h(px(h))
            .bg(bg)
            .into_any_element()
    }

    /// Inline rename editor (replaces the label while editing, `CHR-019`).
    ///
    /// Renders via a `ShapedLine` canvas with horizontal cursor-follow scrolling, native
    /// `EntityInputHandler` IME composition & preedit underline, selection highlight, crisp
    /// caret bar, pointer caret/selection interaction, and click-outside commit.
    pub(super) fn rename_field(&self, r: &Rename, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let m = self.metrics;
        let border = if r.error.is_some() { p.error } else { p.accent };
        let text = r.buffer.text().to_owned();
        let sel = r.buffer.selection();
        let cursor = r.buffer.cursor();
        let marked = r.buffer.marked();
        let scroll_cell = r.scroll_x.clone();
        let bounds_cell = r.text_bounds.clone();
        let shaped_cell = r.shaped.clone();
        let focus = self.focus.clone();
        let entity = cx.entity();
        let text_color = p.text;
        let selection_bg = crate::palette::hsla(self.tokens.terminal.selection);
        let ui_family = self.tokens.typography.ui_family.clone();
        let ui_size = self.tokens.typography.ui_size;
        let line_h = px(18.0);

        let text_canvas = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
                let view_w = f32::from(bounds.size.width).max(1.0);
                let base_font = font(ui_family.clone());
                let runs = build_rename_runs(&text, marked.as_ref(), base_font, text_color);
                let shaped = window.text_system().shape_line(
                    SharedString::from(text.clone()),
                    px(ui_size),
                    &runs,
                    None,
                );
                let caret_x = f32::from(shaped.x_for_index(cursor));
                let text_w = f32::from(shaped.width);
                let pad = 6.0_f32.min(view_w * 0.25);
                let max_scroll = (text_w + 2.0 - view_w).max(0.0);
                let mut sx = scroll_cell.get().clamp(0.0, max_scroll);
                if caret_x - sx < pad {
                    sx = (caret_x - pad).max(0.0);
                } else if caret_x - sx > view_w - pad {
                    sx = (caret_x - (view_w - pad)).min(max_scroll);
                }
                scroll_cell.set(sx);
                bounds_cell.set(Some(bounds));
                *shaped_cell.borrow_mut() = Some(shaped.clone());

                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let bh = f32::from(bounds.size.height);
                    let sel_h = f32::from(line_h).min(bh).max(1.0);
                    let sel_y = bounds.origin.y + px(((bh - sel_h) * 0.5).max(0.0));
                    if sel.start < sel.end {
                        let x0 = (f32::from(shaped.x_for_index(sel.start)) - sx).max(0.0);
                        let x1 = (f32::from(shaped.x_for_index(sel.end)) - sx).min(view_w);
                        if x1 > x0 {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(bounds.origin.x + px(x0), sel_y),
                                    size(px(x1 - x0), px(sel_h)),
                                ),
                                selection_bg,
                            ));
                        }
                    }
                    let text_y = bounds.origin.y + ((bounds.size.height - line_h) * 0.5).max(px(0.0));
                    let _ = shaped.paint(point(bounds.origin.x - px(sx), text_y), line_h, window, cx);
                    if sel.start == sel.end {
                        let caret_h = 14.0_f32.min(bh).max(2.0);
                        let caret_y = bounds.origin.y + px(((bh - caret_h) * 0.5).max(0.0));
                        let cx_pos = (caret_x - sx).clamp(0.0, (view_w - 1.5).max(0.0));
                        window.paint_quad(gpui::fill(
                            Bounds::new(
                                point(bounds.origin.x + px(cx_pos), caret_y),
                                size(px(1.5), px(caret_h)),
                            ),
                            text_color,
                        ));
                    }
                });
            },
        )
        .size_full();

        div()
            .id("rename-field")
            .flex_1()
            .min_w_0()
            .h(px(h))
            .px(px(m.inner_gap_tight))
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(px(m.radius_sm))
            .bg(p.canvas)
            .border(px(self.tokens.geometry.focus_ring_width))
            .border_color(border)
            .cursor(CursorStyle::IBeam)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.finish_rename(true, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus);
                    let idx = this.rename_index_for_point(ev.position);
                    if let Some(r) = this.rename.as_mut() {
                        if ev.click_count >= 3 {
                            r.buffer.select_all();
                            r.selecting = false;
                        } else if ev.click_count == 2 {
                            r.buffer.select_word_at(idx);
                            r.selecting = false;
                        } else {
                            r.buffer.set_cursor(idx, ev.modifiers.shift);
                            r.selecting = true;
                        }
                        cx.notify();
                    }
                }),
            )
            .child(text_canvas)
            .into_any_element()
    }

    /// `[×]` with a reserved 16 px hit area; the glyph shows on hover or active only.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn close_button(
        &self,
        id: (&'static str, usize),
        layer: Layer,
        i: usize,
        visible: bool,
        hovered: bool,
        hover_bg: gpui::Hsla,
        ev: TabBarEvent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = self.metrics;
        let color = if hovered {
            self.palette.error
        } else {
            self.palette.text_muted
        };
        let (glyph, hair) = (m.close_glyph, 1.25);
        div()
            .id(id)
            .flex_shrink_0()
            .ml(px(m.inner_gap_tight))
            .size(px(m.close_hit))
            .rounded(px(m.radius_sm))
            .when(hovered, |d| d.bg(hover_bg))
            .when(visible, |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, window, _| paint::cross(window, b, glyph, hair, color),
                    )
                    .size_full(),
                )
            })
            .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                if *h {
                    this.set_hover(Some(Hover::Close(layer, i)), cx);
                } else if this.hover == Some(Hover::Close(layer, i)) {
                    this.set_hover(Some(Hover::Tab(layer, i)), cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ev.clone());
                }),
            )
            .into_any_element()
    }

    /// 24 px square `[+]` button.
    pub(super) fn add_button(
        &self,
        id: &'static str,
        x: f32,
        y: f32,
        ev: TabBarEvent,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = self.metrics;
        let color = self.palette.text_secondary;
        let glyph = m.add_glyph - 2.0;
        div()
            .id(id)
            .absolute()
            .left(px(x))
            .top(px(y))
            .size(px(m.add))
            .rounded(px(m.radius))
            .occlude()
            .when(self.hover_enabled, |d| d.hover(|s| s.bg(self.palette.hover)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| paint::plus(window, b, glyph, 1.25, color),
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ev.clone());
                }),
            )
            .into_any_element()
    }
}

/// Separators for one strip (shared with Layer 2), culled to the visible viewport (`CHR-017`).
#[allow(clippy::too_many_arguments)]
pub(super) fn separators(
    m: &ChromeMetrics,
    sm: crate::metrics::StripMetrics,
    shown_x: &[f32],
    slots: &[crate::geometry::TabGeom],
    hidden: impl Fn(usize) -> bool,
    to_vp: &dyn Fn(f32) -> f32,
    vp_w: f32,
    hair: f32,
    color: gpui::Hsla,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let vis_lo = -TAB_OVERSCAN_PX;
    let vis_hi = vp_w + TAB_OVERSCAN_PX;
    for i in 0..slots.len().saturating_sub(1) {
        if hidden(i) || hidden(i + 1) {
            continue;
        }
        let x = to_vp(shown_x[i] + slots[i].w + m.gap / 2.0) - hair / 2.0;
        if x < vis_lo || x > vis_hi {
            continue;
        }
        out.push(
            div()
                .absolute()
                .left(px(x))
                .top(px(sm.tab_top + (sm.tab_h - m.separator_h) / 2.0))
                .w(px(hair))
                .h(px(m.separator_h))
                .bg(color)
                .into_any_element(),
        );
    }
    out
}

/// Build GPUI `TextRun`s for the inline rename line, underlining any active IME marked span.
fn build_rename_runs(
    text: &str,
    marked: Option<&std::ops::Range<usize>>,
    base_font: gpui::Font,
    color: gpui::Hsla,
) -> Vec<TextRun> {
    if text.is_empty() {
        return Vec::new();
    }
    let plain = |len: usize| TextRun {
        len,
        font: base_font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let Some(m) = marked.filter(|m| m.start < m.end && m.end <= text.len()) else {
        return vec![plain(text.len())];
    };
    let mut runs = Vec::with_capacity(3);
    if m.start > 0 {
        runs.push(plain(m.start));
    }
    runs.push(TextRun {
        len: m.end - m.start,
        font: base_font.clone(),
        color,
        background_color: None,
        underline: Some(UnderlineStyle {
            thickness: px(1.0),
            color: Some(color),
            wavy: false,
        }),
        strikethrough: None,
    });
    if m.end < text.len() {
        runs.push(plain(text.len() - m.end));
    }
    runs
}

impl ChromeMetrics {
    /// `space.xxs` (2 px) — the optical gap between a flare and the next control.
    pub(super) fn xxs(&self) -> f32 {
        self.gap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_top_resize_inset_only_when_floating_on_windows() {
        assert_eq!(win_top_resize_inset(true, false, false), WIN_TOP_RESIZE_INSET_PX);
        assert_eq!(win_top_resize_inset(true, true, false), 0.0);
        assert_eq!(win_top_resize_inset(true, false, true), 0.0);
        assert_eq!(win_top_resize_inset(false, false, false), 0.0);
    }
}
