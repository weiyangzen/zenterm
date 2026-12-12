//! The GPUI `TwoLayerTabBar` entity: renders both strips from a [`TabBarSnapshot`] and
//! [`DesignTokens`], and emits [`TabBarEvent`]s.

mod env_tag;
mod l1;
mod l2;
mod paint;
mod strip;
mod text;

use crate::events::{TabBarEvent, TabHit, route_to_events};
use crate::geometry::TabGeom;
use crate::keys::{ChromeRoute, KeyChord, route_keystroke};
use crate::labels::{RenameBuffer, RenameError, validate_alias, validate_tab_title};
use crate::metrics::ChromeMetrics;
use crate::palette::Palette;
use crate::snapshot::TabBarSnapshot;
use gpui::{
    App, Context, DispatchPhase, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, Window, canvas, div, prelude::*, px,
};
use std::rc::Rc;
use std::time::{Duration, Instant};
use strip::StripState;
use text::TextCache;
use zenterm_view_api::DesignTokens;

/// Which strip a gesture belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    One,
    Two,
}

/// An inline rename in progress (canon L1-11 / L2-15).
#[derive(Clone, Debug)]
struct Rename {
    target: TabHit,
    buffer: RenameBuffer,
    error: Option<RenameError>,
}

/// Pointer hover target, used to reveal `[×]` and hide adjacent separators.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Hover {
    Tab(Layer, usize),
    Close(Layer, usize),
}

/// Chrome-grade two-layer top bar (34 px workspaces + 30 px tabs / worktrees).
pub struct TwoLayerTabBar {
    tokens: DesignTokens,
    palette: Palette,
    metrics: ChromeMetrics,
    vibrancy: bool,
    snapshot: TabBarSnapshot,
    focus: FocusHandle,
    text: TextCache,
    l1: StripState,
    l2: StripState,
    /// Tween state for the `└` connector / L2 indent when the active card moves.
    connector: strip::Glide,
    rename: Option<Rename>,
    hover: Option<Hover>,
    /// `false` ignores the pointer for presentation (golden renders): no hover state,
    /// no hover backgrounds, so a frame never depends on where the mouse happens to be.
    hover_enabled: bool,
    /// Committed-order geometry of the last frame (drop targets on release).
    l1_slots: Vec<TabGeom>,
    l2_slots: Vec<TabGeom>,
    /// Optional callback triggered by the leading `≡` app-menu button on non-macOS platforms.
    pub(super) on_app_menu: Option<AppMenuCallback>,
}

type AppMenuCallback = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

impl EventEmitter<TabBarEvent> for TwoLayerTabBar {}

impl Focusable for TwoLayerTabBar {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TwoLayerTabBar {
    /// Create the bar. Inline rename commits when the bar loses focus.
    pub fn new(
        tokens: DesignTokens,
        snapshot: TabBarSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        cx.on_blur(&focus, window, |this, _window, cx| this.finish_rename(true, cx))
            .detach();
        let vibrancy = false;
        Self {
            palette: Palette::new(&tokens, vibrancy),
            metrics: ChromeMetrics::new(&tokens),
            tokens,
            vibrancy,
            snapshot: snapshot.normalized(),
            focus,
            text: TextCache::default(),
            l1: StripState::default(),
            l2: StripState::default(),
            connector: strip::Glide::default(),
            rename: None,
            hover: None,
            hover_enabled: true,
            l1_slots: Vec::new(),
            l2_slots: Vec::new(),
            on_app_menu: None,
        }
    }

    /// Register a callback invoked when the non-macOS leading `≡` app-menu button is clicked.
    pub fn on_app_menu(mut self, callback: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_app_menu = Some(Rc::new(callback));
        self
    }

    /// Replace the rendered snapshot (after the host applied an event or state changed).
    pub fn set_snapshot(&mut self, snapshot: TabBarSnapshot, cx: &mut Context<Self>) {
        let snapshot = snapshot.normalized();
        if snapshot != self.snapshot {
            self.snapshot = snapshot;
            cx.notify();
        }
    }

    /// Current snapshot.
    pub fn snapshot(&self) -> &TabBarSnapshot {
        &self.snapshot
    }

    /// Switch theme / tokens live (geometry is theme-invariant: zero relayout).
    pub fn set_tokens(&mut self, tokens: DesignTokens, cx: &mut Context<Self>) {
        self.palette = Palette::new(&tokens, self.vibrancy);
        self.metrics = ChromeMetrics::new(&tokens);
        if tokens.typography != self.tokens.typography {
            self.text.clear();
        }
        self.tokens = tokens;
        cx.notify();
    }

    /// Draw Layer 1 as a tint over native window vibrancy (the shell enables the material).
    pub fn set_vibrancy(&mut self, on: bool, cx: &mut Context<Self>) {
        self.vibrancy = on;
        self.palette = Palette::new(&self.tokens, on);
        cx.notify();
    }

    /// Enable or disable pointer hover presentation (hover-revealed `[×]`, hover
    /// backgrounds, separator hiding). Disabled for deterministic golden renders.
    pub fn set_hover_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.hover_enabled != enabled {
            self.hover_enabled = enabled;
            if !enabled {
                self.hover = None;
            }
            cx.notify();
        }
    }

    /// Whether pointer hover presentation is enabled (see [`Self::set_hover_enabled`]).
    pub fn hover_enabled(&self) -> bool {
        self.hover_enabled
    }

    /// Total bar height (`l1_height + l2_height`).
    pub fn height(&self) -> f32 {
        self.tokens.geometry.l1_height + self.tokens.geometry.l2_height
    }

    /// Route a key chord; bar-owned routes are emitted as events. Returns the route so
    /// the caller forwards [`ChromeRoute::Terminal`] chords to the PTY.
    pub fn handle_chord(&mut self, chord: &KeyChord, cx: &mut Context<Self>) -> ChromeRoute {
        let route = route_keystroke(chord);
        for ev in route_to_events(&self.snapshot, &route) {
            cx.emit(ev);
        }
        route
    }

    /// Start an inline rename of a card or tab (double-click, or the context menu).
    pub fn begin_rename(&mut self, target: TabHit, window: &mut Window, cx: &mut Context<Self>) {
        let current = match &target {
            TabHit::Workspace(id) => self
                .snapshot
                .workspaces
                .iter()
                .find(|c| &c.id == id)
                .map(|c| c.label.clone()),
            TabHit::Tab(id) => self
                .snapshot
                .tabs
                .iter()
                .find(|t| &t.id == id)
                .map(|t| t.title.clone()),
        };
        let Some(current) = current else { return };
        self.rename = Some(Rename {
            target,
            buffer: RenameBuffer::new(&current),
            error: None,
        });
        window.focus(&self.focus);
        cx.notify();
    }

    fn duration(&self) -> Duration {
        Duration::from_millis(self.tokens.motion.effective(self.tokens.motion.reorder_ms) as u64)
    }

    fn reduce_motion(&self) -> bool {
        self.tokens.motion.reduce_motion
    }

    /// Commit (`true`) or cancel the inline rename. An invalid name on commit keeps the
    /// editor open with the error shown, except on blur where it is cancelled.
    fn finish_rename(&mut self, commit: bool, cx: &mut Context<Self>) {
        self.finish_rename_inner(commit, true, cx);
    }

    fn finish_rename_inner(&mut self, commit: bool, close_on_error: bool, cx: &mut Context<Self>) {
        let Some(r) = self.rename.as_mut() else { return };
        if !commit {
            self.rename = None;
            cx.notify();
            return;
        }
        let result = match &r.target {
            TabHit::Workspace(id) => {
                validate_alias(r.buffer.text(), &self.snapshot.other_labels(id)).map(|alias| {
                    let unchanged = self
                        .snapshot
                        .workspaces
                        .iter()
                        .any(|c| &c.id == id && c.label == alias);
                    (!unchanged).then(|| TabBarEvent::RenameWorkspace {
                        id: id.clone(),
                        alias: alias.to_owned(),
                    })
                })
            }
            TabHit::Tab(id) => {
                validate_tab_title(r.buffer.text(), &self.snapshot.other_titles(id)).map(|title| {
                    let unchanged = self.snapshot.tabs.iter().any(|t| &t.id == id && t.title == title);
                    (!unchanged).then(|| TabBarEvent::RenameTab {
                        id: id.clone(),
                        title: title.to_owned(),
                    })
                })
            }
        };
        match result {
            Ok(ev) => {
                self.rename = None;
                if let Some(ev) = ev {
                    cx.emit(ev);
                }
            }
            Err(e) if close_on_error => {
                tracing::debug!(error = %e, "inline rename cancelled on blur");
                self.rename = None;
            }
            Err(e) => r.error = Some(e),
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.rename.as_mut() else { return };
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        match ks.key.as_str() {
            "escape" => self.finish_rename_inner(false, false, cx),
            "enter" | "return" => self.finish_rename_inner(true, false, cx),
            "backspace" => {
                r.buffer.backspace();
                r.error = None;
                cx.notify();
            }
            _ => {
                if let Some(typed) = ks.key_char.as_deref()
                    && r.buffer.insert(typed, m.control, m.alt, m.platform)
                {
                    r.error = None;
                    cx.notify();
                }
            }
        }
        cx.stop_propagation();
    }

    fn set_hover(&mut self, h: Option<Hover>, cx: &mut Context<Self>) {
        let h = if self.hover_enabled { h } else { None };
        if self.hover != h {
            self.hover = h;
            cx.notify();
        }
    }

    fn strip_mut(&mut self, layer: Layer) -> &mut StripState {
        match layer {
            Layer::One => &mut self.l1,
            Layer::Two => &mut self.l2,
        }
    }

    /// Cancel a TAB / PAGE drag in progress (`Esc`): the tab glides back to its slot and
    /// nothing is reordered. Returns `false` when no drag is in progress.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let mut cancelled = false;
        for strip in [&mut self.l1, &mut self.l2] {
            if strip.press.as_ref().is_some_and(|p| p.dragging) {
                strip.cancel();
                cancelled = true;
            }
        }
        if cancelled {
            cx.notify();
        }
        cancelled
    }

    /// `true` while a TAB or PAGE is being dragged.
    pub fn is_dragging(&self) -> bool {
        [&self.l1, &self.l2]
            .iter()
            .any(|s| s.press.as_ref().is_some_and(|p| p.dragging))
    }

    fn on_drag_move(&mut self, layer: Layer, x: f32, cx: &mut Context<Self>) {
        let threshold = self.metrics.drag_threshold;
        if self.strip_mut(layer).drag_to(x, threshold) {
            cx.notify();
        }
    }

    /// Global pointer listeners while a press is armed, so drags keep tracking outside
    /// the strip. Registered from an overlay canvas (no hitbox) during paint.
    fn drag_listener(&self, layer: Layer, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let armed = match layer {
            Layer::One => self.l1.press.is_some(),
            Layer::Two => self.l2.press.is_some(),
        };
        if !armed {
            return None;
        }
        let weak = cx.entity().downgrade();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let w = weak.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Bubble {
                            let x = f32::from(ev.position.x);
                            let _ = w.update(cx, |this, cx| this.on_drag_move(layer, x, cx));
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Bubble {
                            let _ = weak.update(cx, |this, cx| this.on_release(layer, cx));
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }

    fn on_release(&mut self, layer: Layer, cx: &mut Context<Self>) {
        match layer {
            Layer::One => {
                if let Some(order) = self.l1.release(&self.l1_slots, 0) {
                    let ids = order
                        .iter()
                        .filter_map(|&i| self.snapshot.workspaces.get(i).map(|c| c.id.clone()))
                        .collect();
                    cx.emit(TabBarEvent::ReorderWorkspaces(ids));
                }
            }
            Layer::Two => {
                if let Some(order) = self.l2.release(&self.l2_slots, 1) {
                    let ids = order
                        .iter()
                        .filter_map(|&i| self.snapshot.tabs.get(i).map(|t| t.id.clone()))
                        .collect();
                    cx.emit(TabBarEvent::ReorderTabs(ids));
                }
            }
        }
        cx.notify();
    }
}

impl Render for TwoLayerTabBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let now = Instant::now();
        let (l1, l1_info) = self.render_l1(width, now, window, cx);
        let (l2, l2_animating) = self.render_l2(width, now, &l1_info, window, cx);
        if l1_info.animating || l2_animating {
            window.request_animation_frame();
        }
        let t = &self.tokens.typography;
        div()
            .id("zenterm-two-layer-tabbar")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .w_full()
            .h(px(self.height()))
            .flex_shrink_0()
            .font_family(t.ui_family.clone())
            .text_size(px(t.ui_size))
            .child(l1)
            .child(l2)
    }
}
