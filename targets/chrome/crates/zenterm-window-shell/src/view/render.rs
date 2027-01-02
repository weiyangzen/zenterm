//! `Render` for [`WindowShell`]: chrome on top, tiling canvas + widget rail below, with the
//! ephemeral overlay, drop overlay and toasts layered over the canvas.

use super::icons::{Icon, icon};
use super::pane::{PaneProps, elevation, ring};
use super::{DraggedPane, WindowShell};
use crate::geometry::pane_area;
use crate::resize::{
    RESIZE_CORNER_PX, RESIZE_EDGE_PX, RESIZE_TOP_CORNER_H, RESIZE_TOP_CORNER_W, RESIZE_TOP_EDGE_PX,
    RESIZE_TOP_RIGHT_CORNER_W, active_resize_edges, cursor_for_resize_edge,
};
use crate::window::{
    BalancePanes, CallForGrid, ClosePane, CommandPalette, EditCopy, EditFind, EditPaste, EditSelectAll,
    Minimize, NewTermTab, NewWorktreeTab, OpenFolder, OpenHosts, OpenSettings, OptimizeLayout, SplitDown,
    SplitRight, ThemeDark, ThemeLight, ThemeSystem, ToggleBroadcast, ToggleFullScreen, ToggleRail,
    ToggleTheme, ToggleZoom, ZoomWindow,
};
use gpui::{
    AnyElement, Bounds, Context, Decorations, IntoElement, MouseButton, ParentElement, Render, ResizeEdge,
    ScrollWheelEvent, SharedString, Styled, Window, canvas, deferred, div, point, prelude::*, px, size,
};
use std::time::Instant;
use zenterm_config::ScaleSettings;
use zenterm_layout::Rect;
use zenterm_two_layer_tabbar::TabBarEvent;
use zenterm_two_layer_tabbar::keys::PaneDir;
use zenterm_view_api::platform::shortcut_hint;
use zenterm_view_api::{BlockId, PageViewMode, ThemeMode, ToastKind, view_kind};

/// Pure layout plan for the flat virtualized canvas grid (`CHR-018`) activated automatically
/// whenever an unmagnified page exceeds `ScaleSettings::max_visible_tiles` (default `36`),
/// such as a `206`-block page. Guarantees `visible.len() <= scale.max_visible_tiles`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct VirtualGridPlan {
    pub cols: usize,
    pub tile_w: f32,
    pub tile_h: f32,
    pub total_blocks: usize,
    pub total_height: f32,
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub first_shown: usize,
    pub last_shown: usize,
    pub visible: Vec<(BlockId, Rect)>,
}

/// Compute tile dimensions `(cols, tile_w, tile_h)` for the virtualized grid viewport.
pub(super) fn virtual_grid_metrics(area: Rect, gap: f32, scale: &ScaleSettings) -> (usize, f32, f32) {
    let max_tiles = scale.max_visible_tiles.max(1);
    let min_w = scale.min_tile_width.max(120.0);
    let min_h = scale.min_tile_height.max(80.0);
    let avail_w = area.w.max(min_w);
    let avail_h = area.h.max(min_h);
    let max_cols = ((avail_w + gap) / (min_w + gap)).floor().clamp(1.0, 6.0) as usize;
    let cols = max_cols.min(max_tiles).max(1);
    let tile_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / (cols as f32)).max(64.0);
    let max_rows_cap = (max_tiles / cols).max(1);
    let min_h_for_cap = (avail_h / (max_rows_cap as f32) - gap).max(0.0);
    let tile_h = min_h.max(min_h_for_cap).max(64.0);
    (cols, tile_w, tile_h)
}

/// Compute ONLY the panes intersecting `[scroll_y, scroll_y + area.h]` for a dense page.
pub(super) fn compute_virtual_grid(
    blocks: &[BlockId],
    area: Rect,
    gap: f32,
    scale: &ScaleSettings,
    raw_scroll_y: f32,
) -> VirtualGridPlan {
    let (cols, tile_w, tile_h) = virtual_grid_metrics(area, gap, scale);
    let total_blocks = blocks.len();
    if total_blocks == 0 {
        return VirtualGridPlan {
            cols,
            tile_w,
            tile_h,
            total_blocks: 0,
            total_height: 0.0,
            scroll_y: 0.0,
            max_scroll: 0.0,
            first_shown: 0,
            last_shown: 0,
            visible: Vec::new(),
        };
    }
    let total_rows = total_blocks.div_ceil(cols);
    let row_pitch = tile_h + gap;
    let total_height = total_rows as f32 * tile_h + (total_rows.saturating_sub(1)) as f32 * gap;
    let max_scroll = (total_height - area.h).max(0.0);
    let scroll_y = if raw_scroll_y.is_finite() {
        raw_scroll_y.clamp(0.0, max_scroll)
    } else {
        0.0
    };

    let mut first_row = (scroll_y / row_pitch).floor().max(0.0) as usize;
    if first_row < total_rows && (first_row as f32 * row_pitch + tile_h) <= scroll_y + 0.5 {
        first_row += 1;
    }
    first_row = first_row.min(total_rows.saturating_sub(1));

    let mut last_row =
        (((scroll_y + area.h) / row_pitch).floor().max(0.0) as usize).min(total_rows.saturating_sub(1));
    if last_row > first_row && (last_row as f32 * row_pitch) >= (scroll_y + area.h - 0.5) {
        last_row -= 1;
    }

    let max_tiles = scale.max_visible_tiles.max(1);
    let mut visible = Vec::with_capacity(((last_row - first_row + 1) * cols).min(max_tiles));
    let mut first_idx = None;
    let mut last_idx = 0usize;
    'rows: for r in first_row..=last_row {
        let y = area.y + r as f32 * row_pitch - scroll_y;
        for c in 0..cols {
            let idx = r * cols + c;
            if idx >= total_blocks || visible.len() >= max_tiles {
                break 'rows;
            }
            let x = area.x + c as f32 * (tile_w + gap);
            if first_idx.is_none() {
                first_idx = Some(idx);
            }
            last_idx = idx;
            visible.push((blocks[idx].clone(), Rect::new(x, y, tile_w, tile_h)));
        }
    }

    let (first_shown, last_shown) = match first_idx {
        Some(f) => (f + 1, last_idx + 1),
        None => (0, 0),
    };

    VirtualGridPlan {
        cols,
        tile_w,
        tile_h,
        total_blocks,
        total_height,
        scroll_y,
        max_scroll,
        first_shown,
        last_shown,
        visible,
    }
}

/// Compute the adjusted `scroll_y` needed to bring `target` into view in the virtual grid,
/// or `None` if already fully visible (or unknown).
pub(super) fn virtual_scroll_into_view(
    blocks: &[BlockId],
    target: &BlockId,
    area: Rect,
    gap: f32,
    scale: &ScaleSettings,
    current_scroll_y: f32,
) -> Option<f32> {
    let idx = blocks.iter().position(|b| b == target)?;
    let (cols, _, tile_h) = virtual_grid_metrics(area, gap, scale);
    let total_rows = blocks.len().div_ceil(cols);
    let row_pitch = tile_h + gap;
    let total_height = total_rows as f32 * tile_h + (total_rows.saturating_sub(1)) as f32 * gap;
    let max_scroll = (total_height - area.h).max(0.0);
    let scroll_y = if current_scroll_y.is_finite() {
        current_scroll_y.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    let row = idx / cols;
    let top = row as f32 * row_pitch;
    let bottom = top + tile_h;
    if top < scroll_y {
        Some(top.clamp(0.0, max_scroll))
    } else if bottom > scroll_y + area.h {
        Some((bottom - area.h).clamp(0.0, max_scroll))
    } else {
        None
    }
}

/// Directional neighbour in the flat virtualized grid (`⌘⌥Arrow` navigation).
pub(super) fn virtual_grid_neighbor(
    blocks: &[BlockId],
    from: &BlockId,
    dir: PaneDir,
    cols: usize,
) -> Option<BlockId> {
    let idx = blocks.iter().position(|b| b == from)?;
    let cols = cols.max(1);
    let next = match dir {
        PaneDir::Left => idx.checked_sub(1)?,
        PaneDir::Right => (idx + 1 < blocks.len()).then_some(idx + 1)?,
        PaneDir::Up => idx.checked_sub(cols)?,
        PaneDir::Down => (idx + cols < blocks.len()).then_some(idx + cols)?,
    };
    blocks.get(next).cloned()
}

impl Render for WindowShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if (self.drop.is_some() || self.drop_tab.is_some()) && !cx.has_active_drag() {
            self.drop = None;
            if self.drop_tab.take().is_some() {
                self.tabbar
                    .update(cx, |bar, cx| bar.set_external_l2_drop_target(None, cx));
            }
        }
        let (cw, ch) = self.canvas_size(window);
        let canvas = self.render_canvas(cw, ch, window, cx);
        let rail = self.render_rail(cx);
        let menu = self.render_context_menu(cx);
        let pane_menu = self.render_pane_context_menu(cx);
        let import_modal = self.render_import_id_modal(cx);
        let app_menu = self.render_app_menu(cx);
        let broadcast_banner = self.render_broadcast_banner(cx);
        let open_picker = self.render_open_picker(cx);
        let palette = self.render_palette(cx);
        let call_grid = self.render_call_grid_drawer(cx);
        let auth_modal = self.render_auth_modal(cx);
        let csd_frame = self.render_csd_frame(window);
        let resize_handles = self.render_resize_handles(window);
        let t = &self.tokens;
        div()
            .id("zenterm-window-shell")
            .key_context("WindowShell")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .when(!cfg!(target_os = "macos") || self.style.opaque, |d| {
                d.bg(self.colors.window_bg)
            })
            .font_family(t.typography.ui_family.clone())
            .text_size(px(t.typography.ui_size))
            .text_color(self.colors.text)
            .on_drag_move::<DraggedPane>(cx.listener(Self::on_root_drag_move))
            .on_drop::<DraggedPane>(cx.listener(Self::on_root_drop))
            .capture_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| {
                this.bar_event(TabBarEvent::OpenFolder, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &CommandPalette, window, cx| this.toggle_command_palette(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenHosts, window, cx| {
                this.open_kind(view_kind::HOSTS, None, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleBroadcast, window, cx| {
                this.toggle_broadcast_active_tab(window, cx)
            }))
            .on_action(cx.listener(|this, _: &NewTermTab, window, cx| {
                this.bar_event(TabBarEvent::NewTermTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NewWorktreeTab, window, cx| {
                this.bar_event(TabBarEvent::NewWorktreeTab, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SplitRight, window, cx| this.split(false, window, cx)))
            .on_action(cx.listener(|this, _: &SplitDown, window, cx| this.split(true, window, cx)))
            .on_action(cx.listener(|this, _: &ClosePane, window, cx| this.close_focused_pane(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleZoom, window, cx| this.toggle_zoom(window, cx)))
            .on_action(cx.listener(|this, _: &BalancePanes, window, cx| this.balance_panes(None, window, cx)))
            .on_action(cx.listener(|this, _: &OptimizeLayout, window, cx| {
                this.optimize_active_page_layout(window, cx)
            }))
            .on_action(cx.listener(|this, _: &CallForGrid, window, cx| {
                this.toggle_call_grid_drawer(window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleRail, _window, cx| this.toggle_rail(cx)))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| this.toggle_theme(window, cx)))
            .on_action(cx.listener(|this, _: &ThemeSystem, window, cx| this.set_theme(None, window, cx)))
            .on_action(cx.listener(|this, _: &ThemeLight, window, cx| {
                this.set_theme(Some(ThemeMode::Light), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ThemeDark, window, cx| {
                this.set_theme(Some(ThemeMode::Dark), window, cx)
            }))
            .on_action(cx.listener(|_, _: &ToggleFullScreen, window, _cx| window.toggle_fullscreen()))
            .on_action(cx.listener(|_, _: &Minimize, window, _cx| window.minimize_window()))
            .on_action(cx.listener(|_, _: &ZoomWindow, window, _cx| window.zoom_window()))
            .on_action(cx.listener(|this, _: &EditCopy, window, cx| {
                this.forward_edit(shortcut_hint("cmd-c", "ctrl-shift-c"), window, cx)
            }))
            .on_action(cx.listener(|this, _: &EditPaste, window, cx| {
                this.forward_edit(shortcut_hint("cmd-v", "ctrl-shift-v"), window, cx)
            }))
            .on_action(cx.listener(|this, _: &EditSelectAll, window, cx| {
                this.forward_edit(shortcut_hint("cmd-a", "ctrl-shift-a"), window, cx)
            }))
            .on_action(cx.listener(|this, _: &EditFind, window, cx| {
                this.forward_edit(shortcut_hint("cmd-f", "ctrl-shift-f"), window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(None, window, cx)))
            .child(self.tabbar.clone())
            .children(broadcast_banner)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(canvas)
                    .child(rail),
            )
            .children(menu)
            .children(pane_menu)
            .children(import_modal)
            .children(app_menu)
            .children(open_picker)
            .children(palette)
            .children(call_grid)
            .children(auth_modal)
            .children(csd_frame)
            .children(resize_handles)
    }
}

impl WindowShell {
    /// Subtle token-driven `1 px` outer border on floating Linux client-decorated windows so
    /// dark windows have a crisp, discoverable resize perimeter against dark desktops without
    /// altering macOS or SSD (`Decorations::Server`) frames (`CHR-020`).
    fn render_csd_frame(&self, window: &Window) -> Option<AnyElement> {
        if cfg!(target_os = "macos") || window.is_maximized() || window.is_fullscreen() {
            return None;
        }
        let Decorations::Client { tiling } = window.window_decorations() else {
            return None;
        };
        if tiling.is_tiled() {
            return None;
        }
        let border = self.colors.hairline_strong;
        Some(
            canvas(
                |_, _, _| (),
                move |b, _, window, _| {
                    let w = b.size.width;
                    let h = b.size.height;
                    let t = px(1.0);
                    window.paint_quad(gpui::fill(Bounds::new(b.origin, size(w, t)), border));
                    window.paint_quad(gpui::fill(
                        Bounds::new(point(b.origin.x, b.bottom() - t), size(w, t)),
                        border,
                    ));
                    window.paint_quad(gpui::fill(Bounds::new(b.origin, size(t, h)), border));
                    window.paint_quad(gpui::fill(
                        Bounds::new(point(b.right() - t, b.origin.y), size(t, h)),
                        border,
                    ));
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }

    /// 8-direction transparent `.occlude()` perimeter resize handles mounted ONLY on floating
    /// client-decorated (`Decorations::Client`) windows (`CHR-020`).
    fn render_resize_handles(&self, window: &Window) -> Vec<AnyElement> {
        let Decorations::Client { tiling } = window.window_decorations() else {
            return Vec::new();
        };
        let mask = active_resize_edges(tiling, window.is_maximized(), window.is_fullscreen());
        if !mask.any() {
            return Vec::new();
        }
        let strip = |id: &'static str, edge: ResizeEdge| {
            div()
                .id(id)
                .absolute()
                .occlude()
                .cursor(cursor_for_resize_edge(edge))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                })
        };
        let mut out = Vec::with_capacity(8);
        if mask.top {
            let l = if mask.top_left { RESIZE_TOP_CORNER_W } else { 0.0 };
            let r = if mask.top_right {
                RESIZE_TOP_RIGHT_CORNER_W
            } else {
                0.0
            };
            out.push(
                strip("win-resize-n", ResizeEdge::Top)
                    .top_0()
                    .left(px(l))
                    .right(px(r))
                    .h(px(RESIZE_TOP_EDGE_PX))
                    .into_any_element(),
            );
        }
        if mask.bottom {
            let l = if mask.bottom_left { RESIZE_CORNER_PX } else { 0.0 };
            let r = if mask.bottom_right { RESIZE_CORNER_PX } else { 0.0 };
            out.push(
                strip("win-resize-s", ResizeEdge::Bottom)
                    .bottom_0()
                    .left(px(l))
                    .right(px(r))
                    .h(px(RESIZE_EDGE_PX))
                    .into_any_element(),
            );
        }
        if mask.left {
            let t = if mask.top_left { RESIZE_TOP_CORNER_H } else { 0.0 };
            let b = if mask.bottom_left { RESIZE_CORNER_PX } else { 0.0 };
            out.push(
                strip("win-resize-w", ResizeEdge::Left)
                    .left_0()
                    .top(px(t))
                    .bottom(px(b))
                    .w(px(RESIZE_EDGE_PX))
                    .into_any_element(),
            );
        }
        if mask.right {
            let t = if mask.top_right { RESIZE_TOP_CORNER_H } else { 0.0 };
            let b = if mask.bottom_right { RESIZE_CORNER_PX } else { 0.0 };
            out.push(
                strip("win-resize-e", ResizeEdge::Right)
                    .right_0()
                    .top(px(t))
                    .bottom(px(b))
                    .w(px(RESIZE_EDGE_PX))
                    .into_any_element(),
            );
        }
        if mask.top_left {
            out.push(
                strip("win-resize-nw", ResizeEdge::TopLeft)
                    .top_0()
                    .left_0()
                    .w(px(RESIZE_TOP_CORNER_W))
                    .h(px(RESIZE_TOP_CORNER_H))
                    .into_any_element(),
            );
        }
        if mask.top_right {
            out.push(
                strip("win-resize-ne", ResizeEdge::TopRight)
                    .top_0()
                    .right_0()
                    .w(px(RESIZE_TOP_RIGHT_CORNER_W))
                    .h(px(RESIZE_TOP_CORNER_H))
                    .into_any_element(),
            );
        }
        if mask.bottom_left {
            out.push(
                strip("win-resize-sw", ResizeEdge::BottomLeft)
                    .bottom_0()
                    .left_0()
                    .w(px(RESIZE_CORNER_PX))
                    .h(px(RESIZE_CORNER_PX))
                    .into_any_element(),
            );
        }
        if mask.bottom_right {
            out.push(
                strip("win-resize-se", ResizeEdge::BottomRight)
                    .bottom_0()
                    .right_0()
                    .w(px(RESIZE_CORNER_PX))
                    .h(px(RESIZE_CORNER_PX))
                    .into_any_element(),
            );
        }
        out
    }
    fn render_canvas(&mut self, w: f32, h: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.core.active_synergy().mode {
            PageViewMode::Preset => return self.render_preset_canvas(w, h, window, cx),
            PageViewMode::Dashboard => return self.render_agent_dashboard(w, h, window, cx),
            PageViewMode::Freeform => {}
        }
        if (self.last_canvas_size.0 - w).abs() > 1.0 || (self.last_canvas_size.1 - h).abs() > 1.0 {
            self.last_canvas_size = (w, h);
            if self.is_active_tab_virtualized() {
                self.sync_mounts(window, cx);
            }
        }
        let t = self.tokens.clone();
        let gap = t.geometry.pane_gap;
        let (active_tab, ephemeral, magnified, focused, tiled_blocks, minimized_blocks) =
            match self.core.active_panes() {
                Some((tab, p)) => (
                    Some(tab),
                    p.layout.ephemeral.clone(),
                    p.layout.magnified.clone(),
                    p.layout.focused().cloned(),
                    p.layout.blocks(),
                    p.layout.minimized().to_vec(),
                ),
                None => (None, None, None, None, Vec::new(), Vec::new()),
            };
        const MINIMIZED_DOCK_H: f32 = 30.0;
        let is_archived_space = !minimized_blocks.is_empty()
            && minimized_blocks
                .iter()
                .any(|b| self.core.is_block_archived(b));
        let all_minimized_archive =
            tiled_blocks.is_empty() && ephemeral.is_none() && is_archived_space;
        let dock_h = if minimized_blocks.is_empty() || all_minimized_archive {
            0.0
        } else {
            MINIMIZED_DOCK_H
        };
        let area = pane_area(w, (h - dock_h).max(0.0), &t);
        let virtualized = magnified.is_none() && tiled_blocks.len() > self.scale.max_visible_tiles;
        let mut virtual_hud = None;
        let rects = if virtualized {
            let raw_scroll = active_tab
                .as_ref()
                .and_then(|id| self.canvas_scroll_y.get(id).copied())
                .unwrap_or(0.0);
            let plan = compute_virtual_grid(&tiled_blocks, area, gap, &self.scale, raw_scroll);
            if let Some(tab_id) = active_tab.as_ref() {
                self.canvas_scroll_y.insert(tab_id.clone(), plan.scroll_y);
            }
            virtual_hud = Some(self.render_virtual_hud(&plan, cx));
            let mut list = plan.visible;
            if let Some(ref ep) = ephemeral {
                const EPHEMERAL_SCALE: f32 = 0.7;
                let ew = area.w * EPHEMERAL_SCALE;
                let eh = area.h * EPHEMERAL_SCALE;
                let er = Rect::new(area.x + (area.w - ew) * 0.5, area.y + (area.h - eh) * 0.5, ew, eh);
                list.push((ep.clone(), er));
            }
            list
        } else {
            self.core.rects(area, gap)
        };
        let overlay_open = ephemeral.is_some();
        let mut panes = Vec::with_capacity(rects.len());
        let mut overlay = None;
        for (block, rect) in rects {
            let is_overlay = ephemeral.as_ref() == Some(&block);
            if !is_overlay && (rect.w < 2.0 || rect.h < 2.0) {
                continue;
            }
            let grid_num = self.core.block_grid_num(&block);
            let pinned = self.core.is_block_pinned(&block);
            let props = PaneProps {
                focused: if overlay_open {
                    is_overlay
                } else {
                    focused.as_ref() == Some(&block)
                },
                magnified: magnified.as_ref() == Some(&block),
                overlay: is_overlay,
                grid_num,
                pinned,
                block,
                rect,
            };
            let el = self.render_pane(props, cx);
            if is_overlay {
                overlay = Some(el);
            } else {
                panes.push(el);
            }
        }
        let empty = panes.is_empty() && overlay.is_none();
        let has_workspace = self.core.active_tab_id().is_some();
        let minimized_dock = (!minimized_blocks.is_empty() && !all_minimized_archive)
            .then(|| self.render_minimized_dock(&minimized_blocks, MINIMIZED_DOCK_H, cx));
        let drop = if virtualized {
            None
        } else {
            self.drop_overlay(Instant::now())
        };
        if drop.is_some_and(|(_, animating)| animating) {
            window.request_animation_frame();
        }
        let c = &self.colors;
        let toasts = self.render_toasts(cx);
        div()
            .id("tiling-canvas")
            .debug_selector(|| "tiling-canvas".into())
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .bg(c.window_bg)
            .when(virtualized, |d| {
                d.on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                    let dy = f32::from(ev.delta.pixel_delta(px(32.0)).y);
                    if this.scroll_canvas_by(-dy, window, cx) {
                        cx.stop_propagation();
                    }
                }))
            })
            .when(!virtualized, |d| {
                d.on_drag_move::<DraggedPane>(cx.listener(Self::on_drag_move))
                    .on_drop::<DraggedPane>(cx.listener(Self::on_drop))
            })
            .children(panes)
            .when(!virtualized, |d| {
                d.children(self.render_dividers(w, h - dock_h, cx))
                    .children(self.divider_listener(cx))
            })
            .children(virtual_hud)
            .when_some(overlay, |d, el| {
                let block = ephemeral.clone();
                d.child(
                    div()
                        .id("overlay-scrim")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(c.scrim)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                if let Some(b) = &block {
                                    this.close_block(b, window, cx);
                                }
                            }),
                        ),
                )
                .child(el)
            })
            .when_some(drop, |d, (r, _)| {
                let radius = t.geometry.tab_radius;
                d.child(
                    div()
                        .absolute()
                        .left(px(r.x))
                        .top(px(r.y))
                        .w(px(r.w))
                        .h(px(r.h))
                        .rounded(px(radius))
                        .bg(c.drop_fill)
                        .child(ring(radius, t.geometry.focus_ring_width, 0.0, c.ring)),
                )
            })
            .when(empty, |d| {
                if !minimized_blocks.is_empty() {
                    d.child(self.render_all_minimized_empty(&minimized_blocks, dock_h, cx))
                } else if has_workspace {
                    d.child(self.render_empty_page(cx))
                } else {
                    d.child(self.render_empty(cx))
                }
            })
            .children(minimized_dock)
            .child(toasts)
            .into_any_element()
    }

    /// Compact floating HUD pill for virtualized dense pages (`> max_visible_tiles` blocks, `CHR-018`).
    fn render_virtual_hud(&self, plan: &VirtualGridPlan, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let page_step = (plan.tile_h + t.geometry.pane_gap) * 2.0;
        let label = format!(
            "Showing {}–{} of {} panes",
            plan.first_shown, plan.last_shown, plan.total_blocks
        );
        let zoom_hint = format!("{} Zoom", shortcut_hint("⌘M", "Ctrl+Shift+M"));
        let can_up = plan.scroll_y > 0.5;
        let can_down = plan.scroll_y + 0.5 < plan.max_scroll;
        div()
            .id("virtual-canvas-hud")
            .absolute()
            .bottom(px(s.sm))
            .right(px(s.md))
            .h(px(26.0))
            .px(px(s.sm))
            .flex()
            .items_center()
            .gap(px(s.xs + s.xxs))
            .rounded_full()
            .bg(c.elevated)
            .border_1()
            .border_color(c.hairline_strong)
            .shadow(elevation(c, s.xs, s.md))
            .text_size(px(t.typography.ui_size_small))
            .text_color(c.text_secondary)
            .occlude()
            .child(SharedString::from(label))
            .child(
                div()
                    .id("virtual-hud-up")
                    .px(px(s.xs))
                    .rounded(px(s.xs))
                    .cursor_pointer()
                    .text_color(if can_up { c.text } else { c.text_muted })
                    .when(hover && can_up, |d| d.hover(|d| d.bg(c.hover)))
                    .child("▲")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.scroll_canvas_by(-page_step, window, cx);
                    })),
            )
            .child(
                div()
                    .id("virtual-hud-down")
                    .px(px(s.xs))
                    .rounded(px(s.xs))
                    .cursor_pointer()
                    .text_color(if can_down { c.text } else { c.text_muted })
                    .when(hover && can_down, |d| d.hover(|d| d.bg(c.hover)))
                    .child("▼")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.scroll_canvas_by(page_step, window, cx);
                    })),
            )
            .child(div().text_color(c.text_muted).child("·"))
            .child(
                div()
                    .text_color(c.text_muted)
                    .child(SharedString::from(zoom_hint)),
            )
            .into_any_element()
    }

    /// Bottom Minimized Panes Dock (`CHR-026`, `DEC-21`): shows `#N · title` pills for panes
    /// minimized inside the active PAGE with 1-click Restore and `×` close.
    fn render_minimized_dock(
        &self,
        minimized: &[BlockId],
        dock_h: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let pills = minimized.iter().map(|block_id| {
            let num = self.core.block_grid_num(block_id);
            let pinned = self.core.is_block_pinned(block_id);
            let header = self.shared.header(block_id, cx);
            let title = header
                .as_ref()
                .map(|h| h.title.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| self.core.spec(block_id).map(|sp| sp.view.clone()))
                .unwrap_or_else(|| "pane".to_owned());
            let id_str = block_id.to_string();
            let restore_sel = format!("min-restore-{id_str}");
            let close_sel = format!("min-close-{id_str}");
            let b_restore = block_id.clone();
            let b_close = block_id.clone();
            div()
                .id(SharedString::from(restore_sel.clone()))
                .debug_selector(move || restore_sel.clone())
                .h(px(22.0))
                .px(px(s.xs + s.xxs))
                .flex()
                .items_center()
                .gap(px(s.xs))
                .rounded(px(t.geometry.tab_radius))
                .bg(c.header)
                .border_1()
                .border_color(if pinned { c.ring } else { c.hairline_strong })
                .cursor_pointer()
                .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                .text_size(px(t.typography.ui_size_small))
                .text_color(c.text)
                .when_some(num, |d, n| {
                    d.child(
                        div()
                            .font_family(t.typography.mono_family.clone())
                            .text_color(if pinned { c.ring } else { c.text_secondary })
                            .child(SharedString::from(format!("#{n}"))),
                    )
                })
                .child(
                    div()
                        .max_w(px(140.0))
                        .truncate()
                        .child(SharedString::from(title)),
                )
                .child(
                    div()
                        .id(SharedString::from(close_sel.clone()))
                        .debug_selector(move || close_sel.clone())
                        .size(px(14.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .text_color(c.text_muted)
                        .when(hover, |d| d.hover(|d| d.bg(c.selected).text_color(c.text)))
                        .child(icon(Icon::Close, 9.0, c.text_muted))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_block(&b_close, window, cx);
                        })),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.restore_pane(&b_restore, window, cx);
                }))
                .into_any_element()
        });

        div()
            .id("minimized-panes-dock")
            .debug_selector(|| "minimized-panes-dock".into())
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(dock_h))
            .px(px(s.sm))
            .flex()
            .items_center()
            .gap(px(s.xs))
            .bg(c.rail)
            .border_t_1()
            .border_color(c.hairline_strong)
            .occlude()
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(t.typography.ui_size_small))
                    .text_color(c.text_muted)
                    .child("Minimized:"),
            )
            .children(pills)
            .into_any_element()
    }

    /// Calm prompt or scrollable Archived Space card grid shown when every pane on the active
    /// PAGE is minimized (`CHR-026`). Archived sessions carry `archive:origin_*` metadata and
    /// restore directly back into their original Layer-1 TAB and Layer-2 PAGE on click.
    fn render_all_minimized_empty(
        &self,
        minimized: &[BlockId],
        dock_h: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = minimized.len();
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;

        let is_archived = minimized.iter().any(|b| self.core.is_block_archived(b));
        if is_archived {
            use std::collections::HashMap;
            use zenterm_view_api::{
                META_ARCHIVE_GROUP_ID, META_ARCHIVE_ORIGIN_PINNED, META_ARCHIVE_ORIGIN_TAB_TITLE,
                META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS,
            };

            let mut btw_counts: HashMap<String, usize> = HashMap::new();
            for bid in minimized {
                if let Some(sp) = self.core.spec(bid)
                    && let Some(gid) = sp
                        .meta
                        .get(META_ARCHIVE_GROUP_ID)
                        .and_then(serde_json::Value::as_str)
                    && sp.meta.get("agy:role").and_then(serde_json::Value::as_str) == Some("btw")
                {
                    *btw_counts.entry(gid.to_owned()).or_insert(0) += 1;
                }
            }

            let primary_blocks: Vec<BlockId> = minimized
                .iter()
                .filter(|bid| {
                    self.core.spec(bid).is_none_or(|sp| {
                        sp.meta.get("agy:role").and_then(serde_json::Value::as_str) != Some("btw")
                    })
                })
                .cloned()
                .collect();
            let session_count = primary_blocks.len();

            let cards = primary_blocks.into_iter().map(|block_id| {
                let spec = self.core.spec(&block_id);
                let num = self.core.block_grid_num(&block_id);
                let title = spec
                    .and_then(|sp| {
                        sp.meta
                            .get(META_ARCHIVE_ORIGIN_TAB_TITLE)
                            .or_else(|| sp.meta.get("title"))
                            .and_then(serde_json::Value::as_str)
                            .filter(|v| !v.trim().is_empty())
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| "Archived session".to_owned());
                let origin_ws = spec
                    .and_then(|sp| {
                        sp.meta
                            .get(META_ARCHIVE_ORIGIN_WORKSPACE_ALIAS)
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                let was_pinned = spec
                    .and_then(|sp| {
                        sp.meta
                            .get(META_ARCHIVE_ORIGIN_PINNED)
                            .and_then(serde_json::Value::as_bool)
                    })
                    .unwrap_or(false);
                let btw_n = spec
                    .and_then(|sp| {
                        sp.meta
                            .get(META_ARCHIVE_GROUP_ID)
                            .and_then(serde_json::Value::as_str)
                    })
                    .and_then(|gid| btw_counts.get(gid).copied())
                    .unwrap_or(0);

                let id_str = block_id.to_string();
                let restore_sel = format!("archive-restore-{id_str}");
                let close_sel = format!("archive-close-{id_str}");
                let b_restore = block_id.clone();
                let b_close = block_id.clone();

                div()
                    .id(SharedString::from(restore_sel.clone()))
                    .debug_selector(move || restore_sel.clone())
                    .w(px(272.0))
                    .p(px(s.sm))
                    .flex()
                    .flex_col()
                    .gap(px(s.xs))
                    .rounded(px(t.geometry.tab_radius))
                    .bg(c.header)
                    .border_1()
                    .border_color(if was_pinned { c.ring } else { c.hairline_strong })
                    .cursor_pointer()
                    .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.restore_pane(&b_restore, window, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(s.xs))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(s.xs))
                                    .min_w_0()
                                    .when_some(num, |d, n| {
                                        d.child(
                                            div()
                                                .font_family(t.typography.mono_family.clone())
                                                .text_size(px(t.typography.ui_size_small))
                                                .text_color(if was_pinned {
                                                    c.ring
                                                } else {
                                                    c.text_muted
                                                })
                                                .child(SharedString::from(format!("#{n}"))),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(t.typography.ui_size))
                                            .text_color(c.text)
                                            .child(SharedString::from(title)),
                                    ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(close_sel.clone()))
                                    .debug_selector(move || close_sel.clone())
                                    .size(px(16.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(3.0))
                                    .text_color(c.text_muted)
                                    .when(hover, |d| {
                                        d.hover(|d| d.bg(c.selected).text_color(c.text))
                                    })
                                    .child(icon(Icon::Close, 10.0, c.text_muted))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.close_block(&b_close, window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(s.xs))
                            .text_size(px(t.typography.ui_size_small))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(s.xs))
                                    .min_w_0()
                                    .when(!origin_ws.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .truncate()
                                                .text_color(c.text_secondary)
                                                .child(SharedString::from(format!("→ {origin_ws}"))),
                                        )
                                    })
                                    .when(btw_n > 0, |d| {
                                        d.child(
                                            div()
                                                .px(px(4.0))
                                                .rounded(px(3.0))
                                                .bg(c.selected)
                                                .text_color(c.text)
                                                .child(SharedString::from(format!("+{btw_n} btw"))),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(c.ring)
                                    .child("Restore ↗"),
                            ),
                    )
                    .into_any_element()
            });

            return div()
                .id("archived-minimized-space")
                .debug_selector(|| "archived-minimized-space".into())
                .absolute()
                .inset_0()
                .p(px(s.lg))
                .flex()
                .flex_col()
                .gap(px(s.md))
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(t.typography.ui_size))
                                .text_color(c.text)
                                .child(SharedString::from(format!(
                                    "Archived Space · {session_count} minimized session{} ({count} grid{})",
                                    if session_count == 1 { "" } else { "s" },
                                    if count == 1 { "" } else { "s" },
                                ))),
                        )
                        .child(
                            div()
                                .text_size(px(t.typography.ui_size_small))
                                .text_color(c.text_muted)
                                .child("Click any card to restore directly to its original TAB / PAGE"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(s.sm))
                        .children(cards),
                )
                .into_any_element();
        }

        div()
            .id("all-minimized-empty")
            .debug_selector(|| "all-minimized-empty".into())
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom(px(dock_h))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(s.md))
            .child(div().text_color(c.text_secondary).child(SharedString::from(format!(
                "{count} minimized pane{} docked below",
                if count == 1 { "" } else { "s" }
            ))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .child(
                        div()
                            .id("restore-all-minimized")
                            .debug_selector(|| "restore-all-minimized".into())
                            .px(px(s.md))
                            .h(px(s.xl + s.xs))
                            .flex()
                            .items_center()
                            .rounded(px(t.geometry.tab_radius))
                            .border_1()
                            .border_color(c.ring)
                            .cursor_pointer()
                            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text)
                            .child("Restore All Panes")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.restore_all_minimized(window, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id("minimized-new-term")
                            .px(px(s.md))
                            .h(px(s.xl + s.xs))
                            .flex()
                            .items_center()
                            .rounded(px(t.geometry.tab_radius))
                            .border_1()
                            .border_color(c.hairline_strong)
                            .cursor_pointer()
                            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text)
                            .child("+ New Terminal")
                            .on_click(cx.listener(|this, _, window, cx| this.split(false, window, cx))),
                    ),
            )
            .into_any_element()
    }

    /// Empty PAGE prompt shown when a PAGE's panes were moved away via `Call for Grid` (`CHR-026`).
    fn render_empty_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        div()
            .id("empty-page-state")
            .debug_selector(|| "empty-page-state".into())
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(s.md))
            .child(div().text_color(c.text_secondary).child("No panes on this PAGE"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .child(
                        div()
                            .id("empty-new-term")
                            .px(px(s.md))
                            .h(px(s.xl + s.xs))
                            .flex()
                            .items_center()
                            .rounded(px(t.geometry.tab_radius))
                            .border_1()
                            .border_color(c.ring)
                            .cursor_pointer()
                            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text)
                            .child("+ New Terminal")
                            .on_click(cx.listener(|this, _, window, cx| this.split(false, window, cx))),
                    )
                    .child(
                        div()
                            .id("empty-call-grid")
                            .px(px(s.md))
                            .h(px(s.xl + s.xs))
                            .flex()
                            .items_center()
                            .rounded(px(t.geometry.tab_radius))
                            .border_1()
                            .border_color(c.hairline_strong)
                            .cursor_pointer()
                            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text)
                            .child("Call for Grid (#N)…")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_call_grid_drawer(window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_toasts(&self, _cx: &mut Context<Self>) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        div()
            .absolute()
            .right(px(s.lg))
            .bottom(px(s.lg))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(s.sm))
            .children(self.toasts.iter().map(|e| {
                let dot = match e.toast.kind {
                    ToastKind::Info => c.ring,
                    ToastKind::Success => c.success,
                    ToastKind::Warning => c.warn,
                    ToastKind::Error => c.error,
                };
                div()
                    .max_w(px(420.0))
                    .px(px(s.md))
                    .py(px(s.sm))
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .rounded(px(s.sm + s.xxs))
                    .bg(c.elevated)
                    .border_1()
                    .border_color(c.hairline_strong)
                    .shadow(elevation(c, s.xs, s.lg))
                    .text_size(px(t.typography.ui_size_small))
                    .text_color(c.text)
                    .child(div().flex_shrink_0().size(px(6.0)).rounded_full().bg(dot))
                    .child(e.toast.message.clone())
            }))
            .into_any_element()
    }

    pub(super) fn render_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.tokens;
        let c = &self.colors;
        let hover = !self.style.ignore_hover;
        let s = &t.spacing;
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(s.md))
            .child(icon(Icon::Folder, s.xl + s.sm, c.text_muted))
            .child(div().text_color(c.text_secondary).child("No workspace open"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .child(
                        div()
                            .id("empty-open-folder")
                            .px(px(s.md))
                            .h(px(s.xl + s.xs))
                            .flex()
                            .items_center()
                            .gap(px(s.sm))
                            .rounded(px(t.geometry.tab_radius))
                            .border_1()
                            .border_color(c.hairline_strong)
                            .cursor_pointer()
                            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text)
                            .child("Open Folder…")
                            .child(
                                div()
                                    .text_color(c.text_muted)
                                    .child(shortcut_hint("⇧⌘O", "Ctrl+Shift+O")),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.bar_event(TabBarEvent::OpenFolder, window, cx)
                            })),
                    )
                    .child(
                        div()
                            .id("empty-quick-connect")
                            .px(px(s.md))
                            .h(px(s.xl + s.xs))
                            .flex()
                            .items_center()
                            .gap(px(s.sm))
                            .rounded(px(t.geometry.tab_radius))
                            .border_1()
                            .border_color(c.ring)
                            .cursor_pointer()
                            .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text)
                            .child("Quick Connect SSH…")
                            .child(
                                div()
                                    .text_color(c.text_muted)
                                    .child(shortcut_hint("⇧⌘K", "Ctrl+Shift+K")),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_command_palette(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Compact floating dropdown application menu triggered by the non-macOS Row-1 `≡` button.
    fn render_app_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.app_menu_open {
            return None;
        }
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let row_h = s.lg + s.sm;
        let radius = t.geometry.tab_radius;
        let text_color = c.text;
        let muted = c.text_muted;
        let hover_bg = c.hover;
        let small = t.typography.ui_size_small;
        let divider = || {
            div()
                .my(px(s.xs))
                .h(px(t.geometry.hairline))
                .bg(c.hairline)
                .into_any_element()
        };
        type AppMenuAction = Box<dyn Fn(&mut WindowShell, &mut Window, &mut Context<WindowShell>) + 'static>;
        let item = |id: &'static str,
                    label: &'static str,
                    hint: Option<&'static str>,
                    active: bool,
                    action: AppMenuAction|
         -> AnyElement {
            let display = if active {
                format!("✓ {label}")
            } else {
                label.to_owned()
            };
            div()
                .id(id)
                .h(px(row_h))
                .px(px(s.sm))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(s.md))
                .rounded(px(radius))
                .cursor_pointer()
                .text_color(text_color)
                .when(hover, |d| d.hover(move |d| d.bg(hover_bg)))
                .child(display)
                .when_some(hint, |d, h| {
                    d.child(div().text_size(px(small)).text_color(muted).child(h))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.app_menu_open = false;
                    action(this, window, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let entries: Vec<AnyElement> = vec![
            item(
                "app-menu-open",
                "Open Folder / Host…",
                Some("Ctrl+Shift+O"),
                false,
                Box::new(|this, window, cx| this.bar_event(TabBarEvent::OpenFolder, window, cx)),
            ),
            item(
                "app-menu-new-tab",
                "New Terminal Tab",
                Some("Ctrl+Shift+T"),
                false,
                Box::new(|this, window, cx| this.bar_event(TabBarEvent::NewTermTab, window, cx)),
            ),
            item(
                "app-menu-new-wt",
                "New Worktree Tab",
                Some("Ctrl+Alt+T"),
                false,
                Box::new(|this, window, cx| this.bar_event(TabBarEvent::NewWorktreeTab, window, cx)),
            ),
            divider(),
            item(
                "app-menu-split-r",
                "Split Right",
                Some("Ctrl+Shift+D"),
                false,
                Box::new(|this, window, cx| this.split(false, window, cx)),
            ),
            item(
                "app-menu-split-d",
                "Split Down",
                Some("Ctrl+Alt+D"),
                false,
                Box::new(|this, window, cx| this.split(true, window, cx)),
            ),
            item(
                "app-menu-balance",
                "Balance Panes",
                Some("Ctrl+Alt+E"),
                false,
                Box::new(|this, window, cx| this.balance_panes(None, window, cx)),
            ),
            item(
                "app-menu-optimize",
                "Optimize Grid Layout (Pinned First)",
                None,
                false,
                Box::new(|this, window, cx| this.optimize_active_page_layout(window, cx)),
            ),
            item(
                "app-menu-call-grid",
                "Call for Grid (#N)…",
                None,
                false,
                Box::new(|this, window, cx| this.open_call_grid_drawer(window, cx)),
            ),
            item(
                "app-menu-broadcast",
                "Toggle Broadcast Input",
                None,
                self.active_broadcast_count() > 0,
                Box::new(|this, window, cx| this.toggle_broadcast_active_tab(window, cx)),
            ),
            divider(),
            item(
                "app-menu-rail",
                "Toggle Widget Rail",
                Some("Ctrl+Shift+\\"),
                false,
                Box::new(|this, _window, cx| this.toggle_rail(cx)),
            ),
            item(
                "app-menu-fullscreen",
                "Full Screen",
                Some("F11"),
                false,
                Box::new(|_this, window, _cx| window.toggle_fullscreen()),
            ),
            item(
                "app-menu-theme-system",
                "Theme: System",
                None,
                self.theme_override.is_none(),
                Box::new(|this, window, cx| this.set_theme(None, window, cx)),
            ),
            item(
                "app-menu-theme-dark",
                "Theme: Dark",
                None,
                self.theme_override == Some(ThemeMode::Dark),
                Box::new(|this, window, cx| this.set_theme(Some(ThemeMode::Dark), window, cx)),
            ),
            item(
                "app-menu-theme-light",
                "Theme: Light",
                None,
                self.theme_override == Some(ThemeMode::Light),
                Box::new(|this, window, cx| this.set_theme(Some(ThemeMode::Light), window, cx)),
            ),
            divider(),
            item(
                "app-menu-settings",
                "Settings…",
                Some("Ctrl+,"),
                false,
                Box::new(|this, window, cx| this.open_settings(None, window, cx)),
            ),
            item(
                "app-menu-quit",
                "Quit Zenterm",
                Some("Ctrl+Shift+Q"),
                false,
                Box::new(|_this, _window, cx| cx.quit()),
            ),
        ];
        Some(
            deferred(
                div()
                    .id("app-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.app_menu_open = false;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.app_menu_open = false;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("app-menu-panel")
                            .absolute()
                            .top(px(34.0))
                            .left(px(6.0))
                            .w(px(268.0))
                            .p(px(s.xs))
                            .flex()
                            .flex_col()
                            .rounded(px(s.sm + s.xxs))
                            .bg(c.elevated)
                            .border_1()
                            .border_color(c.hairline_strong)
                            .shadow(elevation(c, s.xs, s.lg))
                            .text_size(px(t.typography.ui_size))
                            .occlude()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .children(entries),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<BlockId> {
        (0..n).map(|i| BlockId::new(format!("blk-{i:04}"))).collect()
    }

    #[test]
    fn virtual_grid_206_blocks_bounds_visible_panes_and_scrolls_smoothly() {
        let blocks = ids(206);
        let area = Rect::new(8.0, 8.0, 1220.0, 720.0);
        let scale = ScaleSettings::default();
        let top = compute_virtual_grid(&blocks, area, 4.0, &scale, 0.0);
        assert_eq!(top.cols, 5);
        assert!(top.visible.len() <= scale.max_visible_tiles);
        assert_eq!(top.first_shown, 1);
        assert_eq!(top.last_shown, top.visible.len());
        assert!(top.max_scroll > 5000.0);

        // Scroll to the middle: shows middle slice, never exceeds max_visible_tiles.
        let mid = compute_virtual_grid(&blocks, area, 4.0, &scale, top.max_scroll * 0.5);
        assert!(mid.visible.len() <= scale.max_visible_tiles);
        assert!(mid.first_shown > 80 && mid.last_shown < 160);

        // Scroll past the bottom: clamps cleanly and reveals pane #206.
        let bot = compute_virtual_grid(&blocks, area, 4.0, &scale, 999_999.0);
        assert!((bot.scroll_y - top.max_scroll).abs() < 0.01);
        assert_eq!(bot.last_shown, 206);
        assert!(bot.visible.len() <= scale.max_visible_tiles);
        assert_eq!(bot.visible.last().map(|(b, _)| b.as_str()), Some("blk-0205"));
    }

    #[test]
    fn virtual_grid_1000_blocks_and_4k_display_never_exceed_max_visible_tiles() {
        let blocks = ids(1000);
        let area = Rect::new(0.0, 0.0, 3840.0, 2160.0);
        let scale = ScaleSettings::default();
        for offset in [0.0_f32, 333.0, 4200.0, 25_000.0, 999_999.0] {
            let plan = compute_virtual_grid(&blocks, area, 4.0, &scale, offset);
            assert!(
                plan.visible.len() <= scale.max_visible_tiles,
                "offset {offset} yielded {} visible tiles > {}",
                plan.visible.len(),
                scale.max_visible_tiles
            );
            assert!(!plan.visible.is_empty());
        }
    }

    #[test]
    fn virtual_scroll_into_view_and_directional_neighbor() {
        let blocks = ids(206);
        let area = Rect::new(0.0, 0.0, 1220.0, 720.0);
        let scale = ScaleSettings::default();
        // Block 0 is already visible at scroll 0.
        assert_eq!(
            virtual_scroll_into_view(&blocks, &blocks[0], area, 4.0, &scale, 0.0),
            None
        );
        // Block 150 is far below: scroll_into_view jumps so it becomes visible.
        let scrolled =
            virtual_scroll_into_view(&blocks, &blocks[150], area, 4.0, &scale, 0.0).expect("must scroll");
        let plan = compute_virtual_grid(&blocks, area, 4.0, &scale, scrolled);
        assert!(
            plan.visible.iter().any(|(b, _)| b == &blocks[150]),
            "block 150 must be in visible slice after scroll_into_view"
        );
        // Directional neighbor on 5-column grid.
        assert_eq!(
            virtual_grid_neighbor(&blocks, &blocks[12], PaneDir::Right, 5),
            Some(blocks[13].clone())
        );
        assert_eq!(
            virtual_grid_neighbor(&blocks, &blocks[12], PaneDir::Left, 5),
            Some(blocks[11].clone())
        );
        assert_eq!(
            virtual_grid_neighbor(&blocks, &blocks[12], PaneDir::Down, 5),
            Some(blocks[17].clone())
        );
        assert_eq!(
            virtual_grid_neighbor(&blocks, &blocks[12], PaneDir::Up, 5),
            Some(blocks[7].clone())
        );
    }
}
