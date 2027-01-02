//! Layer 2: the 30 px connected PAGE strip of the active workspace, anchored flush-left
//! (`CHR-024`, `DEC-18`) — kind icons, status dots, `⎇ branch` pills, live CWD chip,
//! `[+]` / `[▾ +wt]`.

use super::env_tag::env_tag_width;
use super::l1::{RENAME_MAX_W, TAB_OVERSCAN_PX, separators};
use super::paint::{self, Icon};
use super::text::{TextCache, TextRole};
use super::{Hover, Layer, TwoLayerTabBar};
use crate::events::{TabBarEvent, TabHit};
use crate::labels::{branch_pill_text, cwd_chip_text, middle_ellipsis};
use crate::metrics::ChromeMetrics;
use crate::snapshot::{L2Item, L2Kind, TabStatus};
use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Context, FontWeight, MouseButton, ScrollWheelEvent, Window,
    canvas, div, point, prelude::*, px, size,
};
use std::time::{Duration, Instant};
use zenterm_view_api::tokens::Typography;

/// Intrinsic width (pad · status · icon · title · [pill] · [close] · pad) and the branch
/// pill text. When the tab would exceed `max_w`, the branch is middle-ellipsized first so
/// the title stays readable (`⎇ fix/o…-parse`).
fn natural_width(
    text: &mut TextCache,
    window: &Window,
    t: &Typography,
    m: &ChromeMetrics,
    it: &L2Item,
    show_close: bool,
) -> (f32, Option<String>) {
    let gap = m.inner_gap_tight + 2.0;
    let mut w =
        m.l2.pad_x + m.status_dot + gap + m.icon + gap + text.width(window, t, TextRole::Label, &it.title);
    if it.pinned {
        w += m.icon + m.inner_gap_tight;
    }
    if it.env.is_some() {
        w += m.inner_gap_tight + env_tag_width(text, window, t, m);
    }
    w += if show_close {
        m.inner_gap_tight + m.close_hit + (m.l2.pad_x - m.inner_gap_tight)
    } else {
        m.l2.pad_x
    };
    let L2Kind::Worktree { branch, dirty } = &it.kind else {
        return (w, None);
    };
    let mut pill = branch_pill_text(branch);
    let full = m.inner_gap + pill_width(text, window, t, m, &pill, *dirty);
    let excess = w + full - m.l2.max_w;
    if excess > 0.0 {
        let cw = text.width(window, t, TextRole::Mono, "0").max(1.0);
        let chars = branch.chars().count();
        let keep = chars
            .saturating_sub((excess / cw).ceil() as usize + 1)
            .max(MIN_BRANCH_CHARS.min(chars));
        pill = branch_pill_text(&middle_ellipsis(branch, keep));
    }
    (
        w + m.inner_gap + pill_width(text, window, t, m, &pill, *dirty),
        Some(pill),
    )
}

/// Never shorten a branch below this many characters (the title truncates instead).
const MIN_BRANCH_CHARS: usize = 8;
/// Minimum width (px) of a Layer-2 tab while its inline rename field is active (`CHR-019`).
const L2_RENAME_MIN_W: f32 = 168.0;

fn pill_width(
    text: &mut TextCache,
    window: &Window,
    t: &Typography,
    m: &ChromeMetrics,
    pill: &str,
    dirty: bool,
) -> f32 {
    // Padding on both sides plus the 1 px outline.
    let mut w = 2.0 * (m.inner_gap_tight + 2.0) + 2.0 + text.width(window, t, TextRole::Mono, pill);
    if dirty {
        w += m.inner_gap_tight + m.status_dot;
    }
    w
}

impl TwoLayerTabBar {
    pub(super) fn render_l2(
        &mut self,
        width: f32,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let m = self.metrics;
        let sm = m.l2;
        let hair = 1.0 / window.scale_factor().max(1.0);
        let dur = self.duration();

        // Trailing CWD chip of the active tab.
        let t = &self.tokens.typography;
        let chip = self
            .snapshot
            .active_item()
            .and_then(|it| it.cwd.as_deref())
            .map(|c| cwd_chip_text(c, self.snapshot.home.as_deref()));
        let chip_w = chip.as_deref().map_or(0.0, |c| {
            self.text.width(window, t, TextRole::Mono, c) + 2.0 * (m.inner_gap_tight + 2.0)
        });
        let chip_reserve = if chip.is_some() { chip_w + m.inner_gap } else { 0.0 };

        let renaming_idx = self.rename.as_ref().and_then(|r| match &r.target {
            TabHit::Tab(tid) => self.snapshot.tabs.iter().position(|t| &t.id == tid),
            TabHit::Workspace(_) => None,
        });
        let rename_buf_text = self.rename.as_ref().map(|r| r.buffer.text().to_owned());
        let effective_max_w = if renaming_idx.is_some() {
            sm.max_w.max(RENAME_MAX_W)
        } else {
            sm.max_w
        };
        let show_close = self.snapshot.tabs.len() > 1;
        let (natural, pills): (Vec<f32>, Vec<Option<String>>) = self
            .snapshot
            .tabs
            .iter()
            .enumerate()
            .map(|(i, it)| {
                if renaming_idx == Some(i)
                    && let Some(ref txt) = rename_buf_text
                {
                    let gap = m.inner_gap_tight + 2.0;
                    let tw = self
                        .text
                        .width(window, &self.tokens.typography, TextRole::Label, txt);
                    let w = (m.l2.pad_x
                        + m.status_dot
                        + gap
                        + m.icon
                        + gap
                        + tw
                        + 2.0 * m.inner_gap_tight
                        + 24.0
                        + m.l2.pad_x)
                        .max(L2_RENAME_MIN_W);
                    (w, None)
                } else {
                    let (w, pill) =
                        natural_width(&mut self.text, window, &self.tokens.typography, &m, it, show_close);
                    let w = if renaming_idx.is_some() {
                        w.min(sm.max_w)
                    } else {
                        w
                    };
                    (w, pill)
                }
            })
            .unzip();
        let buttons_w = m.add + m.inner_gap_tight + m.add_wt_w;
        let add_gap = m.flare + m.gap;

        // Layer-2 PAGE tabs sit permanently flush-left at `m.l2_tabs_leading()` (8 px,
        // leaving 2 px before x = 0 for the leading tab's 6 px left concave flare) instead of
        // indenting beneath Layer 1's active tab (`CHR-024`, `DEC-18`).
        let tabs_x = m.l2_tabs_leading();
        let keys: Vec<&str> = self.snapshot.tabs.iter().map(|t| t.id.as_str()).collect();
        let avail = (width - tabs_x - m.inset_trailing - chip_reserve - buttons_w - add_gap).max(0.0);
        let active = self.snapshot.active_tab;
        let drag_bounds = self.l2.press.as_ref().map_or_else(
            || (0, keys.len().saturating_sub(1)),
            |p| self.snapshot.l2_drag_range(p.index),
        );
        let frame = self.l2.frame(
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
        self.l2_slots.clone_from(&frame.slots);
        if let Some(ri) = renaming_idx
            && let Some(g) = frame.slots.get(ri)
        {
            self.l2.scroll = crate::geometry::clamp_scroll(
                crate::geometry::reveal_scroll(self.l2.scroll, *g, avail, m.fade),
                frame.content,
                avail,
            );
        }
        let scroll = self.l2.scroll;

        let vp_left = tabs_x - m.flare;
        let vp_w = if frame.overflow {
            avail + m.flare
        } else {
            frame.content + 2.0 * m.flare
        };
        let buttons_x = if frame.overflow {
            vp_left + vp_w + m.gap
        } else {
            tabs_x + frame.content + add_gap
        };
        let to_vp = |x: f32| m.flare + x - scroll;

        // Viewport virtualization (`CHR-017`): only build GPUI Div trees and running-dot
        // animations for L2 tabs intersecting `[-TAB_OVERSCAN_PX, vp_w + TAB_OVERSCAN_PX]`
        // (plus active, dragged, or actively renamed tabs).
        let n = self.snapshot.tabs.len();
        let vis_lo = -TAB_OVERSCAN_PX;
        let vis_hi = vp_w + TAB_OVERSCAN_PX;
        let is_renaming = |i: usize| {
            self.rename
                .as_ref()
                .is_some_and(|r| matches!(&r.target, TabHit::Tab(tid) if *tid == self.snapshot.tabs[i].id))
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
        tabs.extend(separators(
            &m,
            sm,
            &frame.shown_x,
            &frame.slots,
            |i| Some(i) == active || Some(i) == frame.dragging || self.is_hovered(Layer::Two, i),
            &to_vp,
            vp_w,
            hair,
            self.palette.hairline_subtle,
        ));
        for i in order {
            let x = to_vp(frame.shown_x[i]);
            let pill = pills[i].clone();
            tabs.push(self.l2_tab(i, x, frame.slots[i].w, Some(i) == active, hair, pill, cx));
        }
        let (lead, trail) = crate::geometry::overflow_edges(scroll, frame.content, avail);
        if frame.overflow {
            if lead {
                tabs.push(self.fade_l2(0.0, sm.row_h, true));
            }
            if trail {
                tabs.push(self.fade_l2(vp_w - m.fade, sm.row_h, false));
            }
        }

        let content = frame.content;
        let l2_vp_bounds = std::rc::Rc::clone(&self.l2_vp_bounds);
        let viewport = div()
            .id("l2-viewport")
            .absolute()
            .left(px(vp_left))
            .top_0()
            .w(px(vp_w))
            .h(px(sm.row_h))
            .overflow_hidden()
            .child(
                canvas(
                    move |b, _, _| l2_vp_bounds.set(Some(b)),
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            )
            .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _, cx| {
                let d = ev.delta.pixel_delta(px(20.0));
                let (dx, dy) = (f32::from(d.x), f32::from(d.y));
                let delta = if dx.abs() > dy.abs() { dx } else { dy };
                if this.l2.scroll_by(delta, content, avail) {
                    cx.notify();
                }
            }))
            .children(tabs);

        let p = &self.palette;
        let btn_y = sm.tab_top + (sm.tab_h - m.add) / 2.0;
        let row = div()
            .relative()
            .w_full()
            .h(px(sm.row_h))
            .flex_shrink_0()
            .bg(p.l2)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(hair))
                    .bg(p.hairline),
            )
            .child(viewport)
            .child(self.add_button("l2-add-term", buttons_x, btn_y, TabBarEvent::NewTermTab, cx))
            .child(self.add_worktree_button(buttons_x + m.add + m.inner_gap_tight, btn_y, cx))
            .when_some(chip, |d, c| {
                d.child(
                    div()
                        .absolute()
                        .right(px(m.inset_trailing))
                        .top(px(((sm.row_h - m.chip_h) / 2.0).floor()))
                        .h(px(m.chip_h))
                        .px(px(m.inner_gap_tight + 2.0))
                        .flex()
                        .items_center()
                        .rounded(px(m.radius_sm))
                        .bg(p.hover)
                        .font_family(t.mono_family.clone())
                        .text_size(px(t.ui_size_small))
                        .line_height(px(m.chip_h))
                        .text_color(p.text_secondary)
                        .whitespace_nowrap()
                        .child(c),
                )
            })
            .children(self.drag_listener(Layer::Two, cx));
        (row.into_any_element(), frame.animating)
    }

    fn fade_l2(&self, x: f32, h: f32, leading: bool) -> AnyElement {
        let solid = self.palette.l2;
        let clear = solid.opacity(0.0);
        let bg = if leading {
            gpui::linear_gradient(
                90.0,
                gpui::linear_color_stop(solid, 0.0),
                gpui::linear_color_stop(clear, 1.0),
            )
        } else {
            gpui::linear_gradient(
                90.0,
                gpui::linear_color_stop(clear, 0.0),
                gpui::linear_color_stop(solid, 1.0),
            )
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

    #[allow(clippy::too_many_arguments)]
    fn l2_tab(
        &self,
        i: usize,
        x: f32,
        w: f32,
        is_active: bool,
        hair: f32,
        pill_text: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = self.metrics;
        let sm = m.l2;
        let p = &self.palette;
        let t = &self.tokens.typography;
        let it = &self.snapshot.tabs[i];
        let hovered = self.is_hovered(Layer::Two, i);
        let close_hovered = self.hover == Some(Hover::Close(Layer::Two, i));
        let id = it.id.clone();
        let renaming = self
            .rename
            .as_ref()
            .filter(|r| matches!(&r.target, TabHit::Tab(tid) if *tid == it.id));

        let mut el = div()
            .id(("l2-tab", i))
            .debug_selector(move || format!("l2-tab-{i}"))
            .absolute()
            .left(px(x))
            .top(px(sm.tab_top))
            .w(px(w))
            .h(px(sm.tab_h));
        let is_drop_target = self.l2_drop_target.as_ref() == Some(&it.id);
        if is_drop_target {
            el = el
                .bg(p.hover)
                .border_2()
                .border_color(p.accent)
                .rounded(px(m.radius));
        } else if is_active {
            let (r, flare, fill, outline) = (m.radius, m.flare, p.canvas, p.hairline_strong);
            let body_h = sm.row_h - sm.tab_top;
            el = el.child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let body =
                            Bounds::new(point(b.origin.x + px(flare), b.origin.y), size(px(w), px(body_h)));
                        paint::silhouette(window, body, r, flare, fill);
                        paint::silhouette_outline(window, body, r, flare, hair, outline);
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

        let gap = m.inner_gap_tight + 2.0;
        let status: AnyElement = {
            let d = self.status_dot(i, it.status).mr(px(gap));
            if it.status == TabStatus::Running {
                self.pulsing(i, d)
            } else {
                d.into_any_element()
            }
        };
        let (icon, icon_color) = (
            match it.kind {
                L2Kind::Main | L2Kind::Term => Icon::Prompt,
                L2Kind::Worktree { .. } => Icon::Folder,
            },
            if is_active { p.text_secondary } else { p.text_muted },
        );
        let icon_el = canvas(
            |_, _, _| (),
            move |b, _, window, _| paint::icon(window, b, icon, 1.25, icon_color),
        )
        .flex_shrink_0()
        .size(px(m.icon))
        .mr(px(gap));
        let label: AnyElement = match renaming {
            Some(r) => self.rename_field(r, sm.tab_h - 6.0, cx),
            // `flex_auto` (basis = content) so a long branch pill and the title share any
            // shortfall instead of the title collapsing first.
            None => div()
                .flex_auto()
                .min_w_0()
                .truncate()
                .line_height(px(18.0))
                .text_color(if is_active { p.text } else { p.text_secondary })
                .when(is_active, |d| {
                    d.font_weight(FontWeight(t.ui_weight_active as f32))
                })
                .child(it.title.clone())
                .into_any_element(),
        };
        let pill = match (&it.kind, pill_text) {
            (L2Kind::Worktree { dirty, .. }, Some(text)) => Some(
                div()
                    .flex_auto()
                    .min_w_0()
                    .ml(px(m.inner_gap))
                    .h(px(m.chip_h))
                    .px(px(gap))
                    .flex()
                    .items_center()
                    .rounded(px(m.radius_sm))
                    .border_1()
                    .border_color(p.hairline_strong)
                    .font_family(t.mono_family.clone())
                    .text_size(px(t.ui_size_small))
                    .line_height(px(m.chip_h))
                    .text_color(p.text_secondary)
                    .child(div().min_w_0().truncate().child(text))
                    .when(*dirty, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .ml(px(m.inner_gap_tight))
                                .size(px(m.status_dot))
                                .rounded_full()
                                .bg(p.warn),
                        )
                    }),
            ),
            _ => None,
        };
        let is_renaming_this = renaming.is_some();
        let closable = self.snapshot.tabs.len() > 1;
        let content = div()
            .relative()
            .flex()
            .items_center()
            .h_full()
            .pl(px(sm.pad_x))
            .pr(px(if !is_renaming_this && closable {
                sm.pad_x - m.inner_gap_tight
            } else {
                sm.pad_x
            }))
            .child(status)
            .child(icon_el)
            .when(it.pinned && !is_renaming_this, |d| {
                let pin_color = p.accent;
                d.child(
                    div()
                        .id(("l2-pin", i))
                        .debug_selector(move || format!("l2-pin-{i}"))
                        .flex_shrink_0()
                        .size(px(m.icon))
                        .mr(px(m.inner_gap_tight))
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |b, _, window, _| paint::icon(window, b, Icon::Pin, 1.25, pin_color),
                            )
                            .size_full(),
                        ),
                )
            })
            .child(label)
            .when(!is_renaming_this, |d| {
                d.when_some(it.env.as_deref(), |d, names| {
                    d.child(self.env_tag(("l2-env", i), names))
                })
                .children(pill)
                .when(closable, |d| {
                    d.child(self.close_button(
                        ("l2-close", i),
                        Layer::Two,
                        i,
                        is_active || hovered,
                        close_hovered,
                        p.hover,
                        TabBarEvent::CloseTab(id.clone()),
                        cx,
                    ))
                })
            });

        let key = id.as_str().to_owned();
        let draggable = self.snapshot.tabs.len() > 1;
        let id_sel = id.clone();
        let id_mid = id.clone();
        el.child(content)
            .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                if *h {
                    this.set_hover(Some(Hover::Tab(Layer::Two, i)), cx);
                } else if this.hover == Some(Hover::Tab(Layer::Two, i)) {
                    this.set_hover(None, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    if this
                        .rename
                        .as_ref()
                        .is_some_and(|r| matches!(&r.target, TabHit::Tab(tid) if *tid == id_sel))
                    {
                        cx.stop_propagation();
                        return;
                    }
                    if ev.click_count >= 2 {
                        this.l2.press = None;
                        this.begin_rename(TabHit::Tab(id_sel.clone()), window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if !is_active {
                        cx.emit(TabBarEvent::SelectTab(id_sel.clone()));
                    }
                    if draggable {
                        this.l2
                            .arm_at(&key, i, f32::from(ev.position.x), f32::from(ev.position.y));
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.on_release(Layer::Two, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.on_release(Layer::Two, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |_, _, _, cx| {
                    if closable {
                        cx.emit(TabBarEvent::CloseTab(id_mid.clone()));
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.emit(TabBarEvent::ContextMenu {
                        target: TabHit::Tab(id.clone()),
                        x: f32::from(ev.position.x),
                        y: f32::from(ev.position.y),
                    })
                }),
            )
            .into_any_element()
    }

    /// 6 px running / error dot; idle reserves the space. Running pulses (1600 ms, 40–100 %)
    /// unless Reduce Motion is on.
    fn status_dot(&self, i: usize, status: TabStatus) -> gpui::Stateful<gpui::Div> {
        let m = self.metrics;
        let base = div()
            .id(("l2-status", i))
            .flex_shrink_0()
            .size(px(m.status_dot))
            .rounded_full();
        match status {
            TabStatus::Idle => base,
            TabStatus::Error => base.bg(self.palette.error),
            TabStatus::Running => base.bg(self.palette.accent),
        }
    }

    pub(super) fn pulse(&self) -> Option<Duration> {
        (!self.reduce_motion()).then(|| Duration::from_millis(self.tokens.motion.pulse_ms as u64))
    }

    /// `[▾ +wt]` (44 px): new git worktree tab.
    fn add_worktree_button(&self, x: f32, y: f32, cx: &mut Context<Self>) -> AnyElement {
        let m = self.metrics;
        let p = &self.palette;
        let color = p.text_secondary;
        let t = &self.tokens.typography;
        div()
            .id("l2-add-worktree")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(m.add_wt_w))
            .h(px(m.add))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.radius))
            .when(self.hover_enabled, |d| d.hover(|s| s.bg(p.hover)))
            .text_size(px(t.ui_size_small))
            .text_color(color)
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| paint::chevron_down(window, b, 6.0, 1.25, color),
                )
                .size(px(8.0))
                .mr(px(3.0)),
            )
            .child("+wt")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(TabBarEvent::NewWorktreeTab);
                }),
            )
            .into_any_element()
    }

    /// Wrap a running dot in the pulse animation.
    pub(super) fn pulsing(&self, i: usize, el: gpui::Stateful<gpui::Div>) -> AnyElement {
        match self.pulse() {
            Some(period) => el
                .with_animation(("l2-pulse", i), Animation::new(period).repeat(), |el, t| {
                    let phase = (t * std::f32::consts::TAU).cos();
                    el.opacity(0.7 + 0.3 * phase)
                })
                .into_any_element(),
            None => el.into_any_element(),
        }
    }
}
