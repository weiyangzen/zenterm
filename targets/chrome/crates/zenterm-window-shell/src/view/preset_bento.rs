//! `zenpi`-style Auto-Format Preset BentoBox renderer & mode switcher pill (`CHR-022`).
//!
//! Renders `Freeform <-> Preset(Project | Goal | Learn | Review | Session) <-> Dashboard`
//! switching and responsive 3-column named-slot Bento geometry while reusing the exact
//! same mounted [`BlockView`](zenterm_view_api::host::BlockView) entities (zero PTY restart).

use super::WindowShell;
use super::pane::PaneProps;
use crate::geometry::pane_area;
use gpui::{
    AnyElement, Context, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px,
};
use zenterm_layout::{compute_preset_rects, map_blocks_to_preset};
use zenterm_view_api::{BlockId, DashboardFilter, PageModeOp, PageViewMode, PresetKind, TabId};

impl WindowShell {
    /// Switch `tab`'s (or the active tab's) page view mode (`Freeform | Preset | Dashboard`)
    /// without restarting any running terminal or agent block.
    pub fn apply_mode_op_for_tab(
        &mut self,
        tab: Option<&TabId>,
        op: PageModeOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let target = match tab {
            Some(t) => {
                if self.core.ensure_tab_by_id(t)?.is_none() {
                    anyhow::bail!("unknown tab {t}");
                }
                t.clone()
            }
            None => self
                .core
                .active_tab_id()
                .ok_or_else(|| anyhow::anyhow!("no active tab"))?,
        };
        if let Err(e) = self.core.apply_page_mode_op(&target, op) {
            self.toast(super::ToastKind::Error, format!("{e:#}"), cx);
            return Err(e);
        }
        if self.core.active_tab_id().as_ref() == Some(&target) {
            self.sync_mounts(window, cx);
            cx.notify();
        }
        Ok(())
    }

    /// Switch the active tab's page view mode (`Freeform | Preset | Dashboard`) without
    /// restarting any running terminal or agent block.
    pub fn apply_mode_op(
        &mut self,
        op: PageModeOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        self.apply_mode_op_for_tab(None, op, window, cx)
    }

    /// Compact mode pill strip (`Freeform | Preset | Dashboard`), hidden from the UI pending
    /// `b3ehive v3.3` architecture review (`blueprints/V182_B3EHIVE_V33_MODES_DISCUSSION.md`).
    #[allow(dead_code)]
    pub(super) fn render_mode_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let syn = self.core.active_synergy();
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let mode_btn = |id: &'static str, label: SharedString, active: bool, op: PageModeOp| -> AnyElement {
            div()
                .id(id)
                .px(px(s.sm))
                .h(px(20.0))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_size(px(t.typography.ui_size_small))
                .bg(if active {
                    c.ring.opacity(0.18)
                } else {
                    gpui::transparent_black()
                })
                .text_color(if active { c.text } else { c.text_muted })
                .when(hover && !active, |d| d.hover(|d| d.bg(c.hover)))
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let _ = this.apply_mode_op(op.clone(), window, cx);
                }))
                .into_any_element()
        };

        let mut bar = div()
            .id("synergy-mode-switcher")
            .debug_selector(|| "synergy-mode-switcher".into())
            .absolute()
            .top(px(s.xs))
            .right(px(s.sm))
            .h(px(26.0))
            .px(px(s.xxs + 2.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .rounded_full()
            .bg(c.elevated)
            .border_1()
            .border_color(c.hairline_strong)
            .occlude()
            .child(mode_btn(
                "mode-freeform",
                "Freeform".into(),
                syn.mode == PageViewMode::Freeform,
                PageModeOp::SetFreeform,
            ))
            .child(mode_btn(
                "mode-preset",
                format!("Preset: {}", syn.preset_kind.as_str()).into(),
                syn.mode == PageViewMode::Preset,
                PageModeOp::SetPreset {
                    kind: syn.preset_kind,
                },
            ))
            .child(mode_btn(
                "mode-dashboard",
                "Dashboard".into(),
                syn.mode == PageViewMode::Dashboard,
                PageModeOp::SetDashboard {
                    filter: DashboardFilter::All,
                    headless_suspend_vt: true,
                },
            ));

        if syn.mode == PageViewMode::Preset {
            for kind in PresetKind::ALL {
                let active = syn.preset_kind == kind;
                let id: &'static str = match kind {
                    PresetKind::Project => "preset-kind-project",
                    PresetKind::Goal => "preset-kind-goal",
                    PresetKind::Learn => "preset-kind-learn",
                    PresetKind::Review => "preset-kind-review",
                    PresetKind::Session => "preset-kind-session",
                };
                bar = bar.child(mode_btn(
                    id,
                    SharedString::from(match kind {
                        PresetKind::Project => "P",
                        PresetKind::Goal => "G",
                        PresetKind::Learn => "L",
                        PresetKind::Review => "R",
                        PresetKind::Session => "S",
                    }),
                    active,
                    PageModeOp::SetPreset { kind },
                ));
            }
        }
        bar.into_any_element()
    }

    /// Render the active tab using `zenpi`'s responsive 3-column named-slot preset geometry.
    pub(super) fn render_preset_canvas(
        &mut self,
        w: f32,
        h: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let c = self.colors.clone();
        let gap = t.geometry.pane_gap;
        let top_pad = 32.0;
        let mut area = pane_area(w, h, &t);
        area.y += top_pad;
        area.h = (area.h - top_pad).max(0.0);

        let Some((_, p)) = self.core.active_panes() else {
            return self.render_empty(cx);
        };
        let syn = p.synergy.clone();
        let focused = p.layout.focused().cloned();
        let live_blocks = p.layout.blocks();
        let assigned = map_blocks_to_preset(syn.preset_kind, &syn.slot_bindings, &live_blocks);
        let geom = compute_preset_rects(
            syn.preset_kind,
            syn.ratios,
            syn.row_weights,
            &syn.collapsed,
            area,
            gap,
        );

        let mut children: Vec<AnyElement> = Vec::with_capacity(geom.slots.len() + 2);
        for slot in geom.slots {
            if slot.rect.w < 2.0 || slot.rect.h < 2.0 {
                continue;
            }
            if let Some(block_id) = assigned.bindings.get(slot.spec.id) {
                let grid_num = self.core.block_grid_num(block_id);
                let pinned = self.core.is_block_pinned(block_id);
                let props = PaneProps {
                    focused: focused.as_ref() == Some(block_id),
                    magnified: false,
                    overlay: false,
                    grid_num,
                    pinned,
                    block: block_id.clone(),
                    rect: slot.rect,
                };
                children.push(self.render_pane(props, cx));
            } else {
                let slot_id = slot.spec.id.to_owned();
                children.push(
                    div()
                        .id(SharedString::from(format!("preset-empty-{}", slot.spec.id)))
                        .absolute()
                        .left(px(slot.rect.x))
                        .top(px(slot.rect.y))
                        .w(px(slot.rect.w))
                        .h(px(slot.rect.h))
                        .rounded(px(t.geometry.tab_radius))
                        .border_1()
                        .border_color(c.hairline)
                        .bg(c.canvas.opacity(0.45))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(t.spacing.xs))
                        .child(
                            div()
                                .text_size(px(t.typography.ui_size))
                                .text_color(c.text_secondary)
                                .child(slot.spec.label),
                        )
                        .child(
                            div()
                                .text_size(px(t.typography.ui_size_small))
                                .text_color(c.text_muted)
                                .child(format!("slot: {slot_id}")),
                        )
                        .into_any_element(),
                );
            }
        }

        // Subtle column dividers marking the preset ratios.
        for dx in geom.column_dividers {
            children.push(
                div()
                    .absolute()
                    .left(px(dx - 0.5))
                    .top(px(area.y))
                    .w(px(1.0))
                    .h(px(area.h))
                    .bg(c.hairline)
                    .into_any_element(),
            );
        }

        // Overflow dock for extra live panes (never closed or restarted).
        if !assigned.overflow.is_empty() {
            let overflow_chips: Vec<AnyElement> = assigned
                .overflow
                .iter()
                .enumerate()
                .map(|(idx, bid)| {
                    let b: BlockId = bid.clone();
                    let label = self
                        .blocks()
                        .header(bid, cx)
                        .map(|h| h.title)
                        .unwrap_or_else(|| bid.as_str().to_owned());
                    div()
                        .id(("preset-overflow-chip", idx))
                        .px(px(t.spacing.sm))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(c.elevated)
                        .border_1()
                        .border_color(c.hairline_strong)
                        .cursor_pointer()
                        .text_size(px(t.typography.ui_size_small))
                        .text_color(c.text_secondary)
                        .child(SharedString::from(label))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.focus_block(&b, window, cx);
                        }))
                        .into_any_element()
                })
                .collect();
            children.push(
                div()
                    .id("preset-overflow-dock")
                    .debug_selector(|| "preset-overflow-dock".into())
                    .absolute()
                    .left(px(area.x + t.spacing.sm))
                    .bottom(px(t.spacing.sm))
                    .flex()
                    .items_center()
                    .gap(px(t.spacing.xs))
                    .px(px(t.spacing.sm))
                    .py(px(t.spacing.xs))
                    .rounded_full()
                    .bg(c.elevated.opacity(0.95))
                    .border_1()
                    .border_color(c.hairline_strong)
                    .child(
                        div()
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text_muted)
                            .child(format!("Overflow ({})", assigned.overflow.len())),
                    )
                    .children(overflow_chips)
                    .into_any_element(),
            );
        }

        let toasts = self.render_toasts(cx);
        div()
            .id("preset-bento-canvas")
            .debug_selector(|| "preset-bento-canvas".into())
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .bg(c.window_bg)
            .children(children)
            .child(toasts)
            .into_any_element()
    }
}
