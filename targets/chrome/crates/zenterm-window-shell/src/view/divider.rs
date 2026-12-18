//! Bento-box dividers (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.2): one draggable bar over
//! every gutter. Dragging sets the split's ratio live (snapping to equal rows / columns
//! unless `⌥` is held) and persists the layout once on release; a double-click balances the
//! divider's row / column.
use super::WindowShell;
use crate::geometry::pane_area;
use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Styled, Window, canvas, div,
    prelude::FluentBuilder, px,
};
use zenterm_layout::{Axis, NodeId, Rect, snap};
use zenterm_view_api::TabId;

/// Width of the pointer target centred on the 4 px gutter.
pub const DIVIDER_HIT: f32 = 8.0;
/// Snap distance to an equal division or the split's midpoint.
pub const DIVIDER_SNAP: f32 = 8.0;
/// No pane is dragged smaller than this (w, h).
pub const PANE_MIN: (f32, f32) = (120.0, 64.0);

/// A divider drag in progress.
#[derive(Clone, Debug)]
pub(crate) struct DividerDrag {
    tab: TabId,
    node: NodeId,
    axis: Axis,
    /// Pointer coordinate along the axis at press (window coords).
    start_pointer: f32,
    /// Gutter centre along the axis at press (canvas coords).
    start_centre: f32,
    /// Pane area at press (canvas coords).
    area: Rect,
    moved: bool,
}

fn along(axis: Axis, x: f32, y: f32) -> f32 {
    match axis {
        Axis::Horizontal => x,
        Axis::Vertical => y,
    }
}

impl WindowShell {
    /// Divider bars for the active PAGE inside a canvas of `w × h` (none while a pane is
    /// magnified or an overlay is open).
    pub(super) fn render_dividers(&self, w: f32, h: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((_, p)) = self.core.active_panes() else {
            return Vec::new();
        };
        if p.layout.ephemeral.is_some() {
            return Vec::new();
        }
        let area = pane_area(w, h, &self.tokens);
        let gap = self.tokens.geometry.pane_gap;
        let active = self.divider_drag.as_ref().map(|d| d.node);
        let ring = self.colors.ring;
        p.layout
            .dividers(area, gap)
            .into_iter()
            .map(|d| {
                let (x, y, bw, bh) = match d.axis {
                    Axis::Horizontal => (
                        d.gutter.x + d.gutter.w / 2.0 - DIVIDER_HIT / 2.0,
                        d.gutter.y,
                        DIVIDER_HIT,
                        d.gutter.h,
                    ),
                    Axis::Vertical => (
                        d.gutter.x,
                        d.gutter.y + d.gutter.h / 2.0 - DIVIDER_HIT / 2.0,
                        d.gutter.w,
                        DIVIDER_HIT,
                    ),
                };
                let cursor = match d.axis {
                    Axis::Horizontal => CursorStyle::ResizeColumn,
                    Axis::Vertical => CursorStyle::ResizeRow,
                };
                let line = match d.axis {
                    Axis::Horizontal => div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(DIVIDER_HIT / 2.0 - 1.0))
                        .w(px(2.0)),
                    Axis::Vertical => div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(DIVIDER_HIT / 2.0 - 1.0))
                        .h(px(2.0)),
                };
                let dragging = active == Some(d.node);
                let node = d.node;
                div()
                    .id(("pane-divider", node as usize))
                    .debug_selector(move || format!("divider-{node}"))
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(bw))
                    .h(px(bh))
                    .cursor(cursor)
                    .occlude()
                    .group("pane-divider")
                    .child(
                        line.rounded(px(1.0))
                            .when(dragging, |l| l.bg(ring))
                            .when(!dragging && !self.style.ignore_hover, |l| {
                                l.group_hover("pane-divider", |l| l.bg(ring.opacity(0.6)))
                            }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if ev.click_count >= 2 {
                                this.divider_drag = None;
                                return this.balance_panes(Some(node), window, cx);
                            }
                            this.begin_divider_drag(node, d.axis, ev, w, h, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.divider_release(cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.divider_release(cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    fn begin_divider_drag(
        &mut self,
        node: NodeId,
        axis: Axis,
        ev: &MouseDownEvent,
        w: f32,
        h: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.core.active_tab_id() else {
            return;
        };
        let area = pane_area(w, h, &self.tokens);
        let gap = self.tokens.geometry.pane_gap;
        let Some(d) = self
            .core
            .active_panes()
            .and_then(|(_, p)| p.layout.dividers(area, gap).into_iter().find(|d| d.node == node))
        else {
            return;
        };
        let centre = match axis {
            Axis::Horizontal => d.gutter.x + d.gutter.w / 2.0,
            Axis::Vertical => d.gutter.y + d.gutter.h / 2.0,
        };
        self.divider_drag = Some(DividerDrag {
            tab,
            node,
            axis,
            start_pointer: along(axis, f32::from(ev.position.x), f32::from(ev.position.y)),
            start_centre: centre,
            area,
            moved: false,
        });
        cx.notify();
    }

    fn divider_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if ev.pressed_button != Some(MouseButton::Left) {
            self.divider_release(cx);
            return;
        }
        let mismatched = {
            let Some(drag) = self.divider_drag.as_ref() else {
                return;
            };
            self.core.active_tab_id().as_ref() != Some(&drag.tab) || self.core.active_panes().is_none()
        };
        if mismatched {
            self.divider_release(cx);
            return;
        }
        let Some(drag) = self.divider_drag.as_mut() else {
            return;
        };
        let gap = self.tokens.geometry.pane_gap;
        let pointer = along(drag.axis, f32::from(ev.position.x), f32::from(ev.position.y));
        let mut pos = drag.start_centre + (pointer - drag.start_pointer);
        let Some((_, p)) = self.core.active_panes() else {
            self.divider_release(cx);
            return;
        };
        if !ev.modifiers.alt {
            pos = snap(pos, &p.layout.snap_lines(drag.node, drag.area, gap), DIVIDER_SNAP);
        }
        let Some(ratio) = p.layout.ratio_at(drag.node, pos, drag.area, gap, PANE_MIN) else {
            return;
        };
        drag.moved = true;
        let (tab, node) = (drag.tab.clone(), drag.node);
        if let Err(e) = self.core.resize_live(&tab, node, ratio) {
            tracing::debug!(error = %e, "divider resize");
        }
        cx.notify();
    }

    pub(super) fn divider_release(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.divider_drag.take() else {
            return;
        };
        if drag.moved
            && let Err(e) = self.core.commit_layout(&drag.tab)
        {
            self.toast(super::ToastKind::Error, format!("{e:#}"), cx);
        }
        cx.notify();
    }

    /// Window-wide pointer listeners while a divider is dragged (the pointer leaves the bar).
    pub(super) fn divider_listener(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        self.divider_drag.as_ref()?;
        let weak = cx.entity().downgrade();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, window: &mut Window, _| {
                    let w = weak.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Bubble {
                            let _ = w.update(cx, |this, cx| this.divider_move(ev, cx));
                        }
                    });
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Capture && ev.button == MouseButton::Left {
                            let _ = weak.update(cx, |this, cx| this.divider_release(cx));
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }
}
