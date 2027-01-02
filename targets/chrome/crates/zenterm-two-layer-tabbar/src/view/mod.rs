//! The GPUI `TwoLayerTabBar` entity: renders both strips from a [`TabBarSnapshot`] and
//! [`DesignTokens`], and emits [`TabBarEvent`]s.

mod env_tag;
mod l1;
mod l2;
mod paint;
mod strip;
mod text;

pub use l1::{WIN_TOP_RESIZE_INSET_PX, win_top_resize_inset};

use crate::events::{TabBarEvent, TabHit, route_to_events};
use crate::geometry::TabGeom;
use crate::keys::{ChromeRoute, KeyChord, route_keystroke};
use crate::labels::{
    RenameBuffer, RenameError, is_forbidden_rename_char, validate_alias, validate_tab_title,
};
use crate::metrics::ChromeMetrics;
use crate::palette::Palette;
use crate::snapshot::TabBarSnapshot;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, DispatchPhase, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, Render, ShapedLine, UTF16Selection, Window, anchored, canvas, deferred, div, point, prelude::*,
    px, size,
};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};
use strip::StripState;
use text::TextCache;
use zenterm_view_api::{DesignTokens, TabId, WorkspaceId};

/// Which strip a gesture belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    One,
    Two,
}

/// An inline rename in progress (canon L1-11 / L2-15 / `CHR-019`).
#[derive(Clone, Debug)]
pub(super) struct Rename {
    pub(super) target: TabHit,
    pub(super) buffer: RenameBuffer,
    pub(super) error: Option<RenameError>,
    /// Horizontal text scroll offset (px) inside `rename-field` keeping the caret visible.
    pub(super) scroll_x: Rc<Cell<f32>>,
    /// Last painted inner text bounds (window coords) for click hit-testing & IME anchoring.
    pub(super) text_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Last shaped text line for pixel <-> byte offset conversion.
    pub(super) shaped: Rc<RefCell<Option<ShapedLine>>>,
    /// `true` while dragging the mouse inside `rename-field` to select text.
    pub(super) selecting: bool,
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
    rename: Option<Rename>,
    hover: Option<Hover>,
    /// `false` ignores the pointer for presentation (golden renders): no hover state,
    /// no hover backgrounds, so a frame never depends on where the mouse happens to be.
    hover_enabled: bool,
    /// Committed-order geometry of the last frame (drop targets on release).
    l1_slots: Vec<TabGeom>,
    l2_slots: Vec<TabGeom>,
    /// Last painted window bounds of Layer-1 & Layer-2 viewports for cross-layer drag hit-testing.
    pub(super) l1_vp_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) l2_vp_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Highlighted Layer-1 TAB while dragging a Layer-2 PAGE upward onto another TAB.
    pub(super) l1_drop_target: Option<WorkspaceId>,
    /// Highlighted Layer-2 PAGE while dragging a Grid pane onto another PAGE.
    pub(super) l2_drop_target: Option<TabId>,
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
        cx.on_blur(&focus, window, |this, _window, cx| {
            let mut changed = false;
            if this.l1.press.is_some() {
                this.l1.cancel();
                changed = true;
            }
            if this.l2.press.is_some() {
                this.l2.cancel();
                changed = true;
            }
            if let Some(r) = this.rename.as_mut()
                && r.selecting
            {
                r.selecting = false;
                changed = true;
            }
            this.finish_rename(true, cx);
            if changed {
                cx.notify();
            }
        })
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
            rename: None,
            hover: None,
            hover_enabled: true,
            l1_slots: Vec::new(),
            l2_slots: Vec::new(),
            l1_vp_bounds: Rc::new(Cell::new(None)),
            l2_vp_bounds: Rc::new(Cell::new(None)),
            l1_drop_target: None,
            l2_drop_target: None,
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
        let mut changed = false;
        if let Some(r) = &self.rename {
            let still_exists = match &r.target {
                TabHit::Workspace(id) => snapshot.workspaces.iter().any(|c| &c.id == id),
                TabHit::Tab(id) => snapshot.tabs.iter().any(|t| &t.id == id),
            };
            if !still_exists {
                self.rename = None;
                changed = true;
            }
        }
        if snapshot != self.snapshot {
            self.snapshot = snapshot;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Current snapshot.
    pub fn snapshot(&self) -> &TabBarSnapshot {
        &self.snapshot
    }

    /// Hit-test a window point against the Layer-2 PAGE strip (for dragging a Grid onto another PAGE).
    pub fn l2_tab_at(&self, pos: Point<Pixels>) -> Option<TabId> {
        let b = self.l2_vp_bounds.get()?;
        if !b.contains(&pos) {
            return None;
        }
        let local_x = f32::from(pos.x - b.origin.x) - self.metrics.flare + self.l2.scroll;
        for (i, slot) in self.l2_slots.iter().enumerate() {
            if local_x >= slot.x && local_x <= slot.right() {
                return self.snapshot.tabs.get(i).map(|t| t.id.clone());
            }
        }
        None
    }

    /// Hit-test a window point against the Layer-1 TAB strip (for dragging a PAGE onto another TAB).
    pub fn l1_workspace_at(&self, pos: Point<Pixels>) -> Option<WorkspaceId> {
        let b = self.l1_vp_bounds.get()?;
        if !b.contains(&pos) {
            return None;
        }
        let local_x = f32::from(pos.x - b.origin.x) - self.metrics.flare + self.l1.scroll;
        for (i, slot) in self.l1_slots.iter().enumerate() {
            if local_x >= slot.x && local_x <= slot.right() {
                return self.snapshot.workspaces.get(i).map(|w| w.id.clone());
            }
        }
        None
    }

    /// Highlight (or clear) a Layer-2 PAGE drop target during an external Grid drag.
    pub fn set_external_l2_drop_target(&mut self, target: Option<TabId>, cx: &mut Context<Self>) {
        if self.l2_drop_target != target {
            self.l2_drop_target = target;
            cx.notify();
        }
    }

    /// `true` while an inline Layer-1 or Layer-2 rename editor is open (`CHR-019`).
    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    /// Current inline rename buffer text, if an inline rename is active.
    pub fn rename_text(&self) -> Option<&str> {
        self.rename.as_ref().map(|r| r.buffer.text())
    }

    /// Active inline rename validation error, if any.
    pub fn rename_error(&self) -> Option<&RenameError> {
        self.rename.as_ref().and_then(|r| r.error.as_ref())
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
        self.l1.press = None;
        self.l2.press = None;
        self.rename = Some(Rename {
            target,
            buffer: RenameBuffer::new(&current),
            error: None,
            scroll_x: Rc::new(Cell::new(0.0)),
            text_bounds: Rc::new(Cell::new(None)),
            shaped: Rc::new(RefCell::new(None)),
            selecting: false,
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

    /// Commit (`true`) or cancel the inline rename on blur / click-outside. An invalid name
    /// on blur cancels the rename rather than trapping focus.
    pub(super) fn finish_rename(&mut self, commit: bool, cx: &mut Context<Self>) {
        self.finish_rename_inner(commit, true, false, cx);
    }

    fn finish_rename_inner(
        &mut self,
        commit: bool,
        close_on_error: bool,
        emit_ended: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self.rename.as_mut() else { return };
        if !commit {
            self.rename = None;
            if emit_ended {
                cx.emit(TabBarEvent::RenameEnded);
            }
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
                if emit_ended {
                    cx.emit(TabBarEvent::RenameEnded);
                }
            }
            Err(e) if close_on_error => {
                tracing::debug!(error = %e, "inline rename cancelled on blur");
                self.rename = None;
                if emit_ended {
                    cx.emit(TabBarEvent::RenameEnded);
                }
            }
            Err(e) => r.error = Some(e),
        }
        cx.notify();
    }

    pub(super) fn rename_index_for_point(&self, pos: Point<Pixels>) -> usize {
        let Some(r) = self.rename.as_ref() else {
            return 0;
        };
        let len = r.buffer.text().len();
        let Some(bounds) = r.text_bounds.get() else {
            return len;
        };
        let sx = r.scroll_x.get();
        let local_x = f32::from(pos.x - bounds.origin.x) + sx;
        if local_x <= 0.0 {
            return 0;
        }
        let shaped = r.shaped.borrow();
        match shaped.as_ref() {
            Some(line) => line.closest_index_for_x(px(local_x)).min(len),
            None => len,
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.rename.as_mut() else { return };
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        let primary = zenterm_view_api::platform::is_primary_edit_modifier(m.control, m.alt, m.platform);
        let word_mod = if cfg!(target_os = "macos") {
            m.alt && !m.platform && !m.control
        } else {
            m.control && !m.alt && !m.platform
        };
        let line_mod = cfg!(target_os = "macos") && m.platform && !m.alt && !m.control;
        let shift = m.shift;
        let key = ks.key.as_str();

        // Allow macOS `Cmd+Q` to quit cleanly even while renaming.
        if cfg!(target_os = "macos")
            && m.platform
            && !m.control
            && !m.alt
            && !m.shift
            && key.eq_ignore_ascii_case("q")
        {
            return;
        }

        // Clipboard paste (`Cmd+V` on macOS; `Ctrl+V` / `Ctrl+Shift+V` / `Super+V` elsewhere).
        if zenterm_view_api::platform::is_input_paste(key, m.control, m.alt, m.shift, m.platform) {
            if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx)
                && r.buffer.insert_sanitized(&text)
            {
                r.error = None;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }

        // Primary edit shortcuts (`Cmd+A/C/X/Z` on macOS; `Ctrl+[Shift+]A/C`, `Ctrl+X/Z` elsewhere).
        if primary && key.eq_ignore_ascii_case("a") && (!cfg!(target_os = "macos") || !shift) {
            r.buffer.select_all();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if primary && key.eq_ignore_ascii_case("c") && (!cfg!(target_os = "macos") || !shift) {
            let sel = r.buffer.selected_text();
            if !sel.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(sel.to_owned()));
            }
            cx.stop_propagation();
            return;
        }
        if primary && !shift && key.eq_ignore_ascii_case("x") {
            if r.buffer.has_selection() {
                let sel = r.buffer.selected_text().to_owned();
                cx.write_to_clipboard(ClipboardItem::new_string(sel));
                r.buffer.backspace();
                r.error = None;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if primary && !shift && key.eq_ignore_ascii_case("z") {
            r.buffer.undo_to_initial();
            r.error = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }

        // Terminal / macOS readline control chords (`Ctrl+U/K` everywhere; `Ctrl+A/E/B/F/D/W` on macOS).
        if m.control && !m.alt && !m.platform && !shift {
            let handled_readline = match key.to_ascii_lowercase().as_str() {
                "u" => {
                    r.buffer.delete_to_start();
                    r.error = None;
                    true
                }
                "k" => {
                    r.buffer.delete_to_end();
                    r.error = None;
                    true
                }
                "a" if cfg!(target_os = "macos") => {
                    r.buffer.move_home(false);
                    true
                }
                "e" if cfg!(target_os = "macos") => {
                    r.buffer.move_end(false);
                    true
                }
                "b" if cfg!(target_os = "macos") => {
                    r.buffer.move_left(false);
                    true
                }
                "f" if cfg!(target_os = "macos") => {
                    r.buffer.move_right(false);
                    true
                }
                "d" if cfg!(target_os = "macos") => {
                    r.buffer.delete_forward();
                    r.error = None;
                    true
                }
                "w" if cfg!(target_os = "macos") => {
                    r.buffer.delete_word_backward();
                    r.error = None;
                    true
                }
                _ => false,
            };
            if handled_readline {
                cx.notify();
                cx.stop_propagation();
                return;
            }
        }

        match key {
            "escape" => {
                if r.buffer.cancel_marked() {
                    cx.notify();
                } else {
                    self.finish_rename_inner(false, false, true, cx);
                }
                cx.stop_propagation();
                return;
            }
            "enter" | "return" => {
                if r.buffer.is_composing() {
                    r.buffer.unmark();
                    cx.notify();
                } else {
                    self.finish_rename_inner(true, false, true, cx);
                }
                cx.stop_propagation();
                return;
            }
            "tab" => {
                self.finish_rename_inner(true, false, true, cx);
                cx.stop_propagation();
                return;
            }
            "left" | "arrowleft" => {
                if line_mod {
                    r.buffer.move_home(shift);
                } else if word_mod {
                    r.buffer.move_word_left(shift);
                } else if !m.control && !m.alt && !m.platform {
                    r.buffer.move_left(shift);
                }
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "right" | "arrowright" => {
                if line_mod {
                    r.buffer.move_end(shift);
                } else if word_mod {
                    r.buffer.move_word_right(shift);
                } else if !m.control && !m.alt && !m.platform {
                    r.buffer.move_right(shift);
                }
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "home" => {
                r.buffer.move_home(shift);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "end" => {
                r.buffer.move_end(shift);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "up" | "arrowup" if cfg!(target_os = "macos") => {
                r.buffer.move_home(shift);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "down" | "arrowdown" if cfg!(target_os = "macos") => {
                r.buffer.move_end(shift);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "backspace" => {
                if line_mod {
                    r.buffer.delete_to_start();
                } else if word_mod {
                    r.buffer.delete_word_backward();
                } else {
                    r.buffer.backspace();
                }
                r.error = None;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "delete" => {
                if word_mod {
                    r.buffer.delete_word_forward();
                } else {
                    r.buffer.delete_forward();
                }
                r.error = None;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            _ => {}
        }

        // Let printable character keystrokes (including IME / dead-key / AltGr text) propagate
        // so GPUI dispatches them through `EntityInputHandler::replace_text_in_range` /
        // `replace_and_mark_text_in_range` without double-insertion.
        let printable_candidate =
            zenterm_view_api::platform::is_text_input_char_modifier(m.control, m.alt, m.platform)
                && (ks
                    .key_char
                    .as_deref()
                    .is_some_and(|s| !s.is_empty() && !s.chars().any(is_forbidden_rename_char))
                    || key == "space"
                    || key.chars().count() == 1);
        if printable_candidate {
            return;
        }

        // Swallow unhandled modifier chords / function keys so nothing leaks while renaming.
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
        if self.l1_drop_target.take().is_some() {
            cancelled = true;
        }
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
        self.l1_drop_target.is_some()
            || [&self.l1, &self.l2]
                .iter()
                .any(|s| s.press.as_ref().is_some_and(|p| p.dragging))
    }

    fn on_drag_move(&mut self, layer: Layer, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        // CHR-021: if the left button is no longer held (e.g. a fast click or macOS
        // Tap-to-Click whose MouseUp fired before Frame N+1 mounted the window listener),
        // release the stale armed press immediately instead of promoting it to a drag.
        if ev.pressed_button != Some(MouseButton::Left) {
            self.on_release(layer, cx);
            return;
        }
        let threshold = self.metrics.drag_threshold;
        let x = f32::from(ev.position.x);
        let y = f32::from(ev.position.y);
        // Cross-layer drag: dragging a Layer-2 PAGE upward onto another Layer-1 TAB.
        if layer == Layer::Two
            && let Some(p) = self.l2.press.as_ref()
            && (y - p.start_y).abs() > threshold
        {
            let active_ws = self.snapshot.active_card().map(|c| &c.id);
            let target_ws = self
                .l1_workspace_at(ev.position)
                .filter(|ws| Some(ws) != active_ws);
            if target_ws.is_some() {
                if self.l1_drop_target != target_ws {
                    self.l1_drop_target = target_ws;
                    cx.notify();
                }
                return;
            } else if self.l1_drop_target.take().is_some() {
                cx.notify();
            }
        }
        if self.strip_mut(layer).drag_to_point(x, y, threshold) {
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
                            let _ = w.update(cx, |this, cx| this.on_drag_move(layer, ev, cx));
                        }
                    });
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Capture && ev.button == MouseButton::Left {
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
                let Some(idx) = self.l1.press.as_ref().map(|p| p.index) else {
                    return;
                };
                let keys: Vec<&str> = self.snapshot.workspaces.iter().map(|c| c.id.as_str()).collect();
                let bounds = self.snapshot.l1_drag_range(idx);
                if let Some(order) = self.l1.release(&keys, &self.l1_slots, bounds) {
                    let ids = order
                        .iter()
                        .filter_map(|&i| self.snapshot.workspaces.get(i).map(|c| c.id.clone()))
                        .collect();
                    cx.emit(TabBarEvent::ReorderWorkspaces(ids));
                }
            }
            Layer::Two => {
                if let Some(dest_ws) = self.l1_drop_target.take() {
                    if let Some(p) = self.l2.press.take()
                        && let Some(tab) = self.snapshot.tabs.get(p.index).map(|t| t.id.clone())
                    {
                        cx.emit(TabBarEvent::MoveTabToWorkspace {
                            tab,
                            workspace: dest_ws,
                        });
                    }
                    cx.notify();
                    return;
                }
                let Some(idx) = self.l2.press.as_ref().map(|p| p.index) else {
                    return;
                };
                let keys: Vec<&str> = self.snapshot.tabs.iter().map(|t| t.id.as_str()).collect();
                let bounds = self.snapshot.l2_drag_range(idx);
                if let Some(order) = self.l2.release(&keys, &self.l2_slots, bounds) {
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

    /// Global pointer listeners while drag-selecting text inside `rename-field`.
    fn rename_drag_listener(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.rename.as_ref().is_some_and(|r| r.selecting) {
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
                            let pos = ev.position;
                            let held = ev.pressed_button == Some(MouseButton::Left);
                            let _ = w.update(cx, |this, cx| {
                                if !held {
                                    if let Some(r) = this.rename.as_mut() {
                                        r.selecting = false;
                                    }
                                    return;
                                }
                                if this.rename.as_ref().is_some_and(|r| r.selecting) {
                                    let idx = this.rename_index_for_point(pos);
                                    if let Some(r) = this.rename.as_mut() {
                                        r.buffer.set_cursor(idx, true);
                                        cx.notify();
                                    }
                                }
                            });
                        }
                    });
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Capture && ev.button == MouseButton::Left {
                            let _ = weak.update(cx, |this, _| {
                                if let Some(r) = this.rename.as_mut() {
                                    r.selecting = false;
                                }
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }

    /// Token-styled validation error popover anchored beneath `rename-field` (`CHR-019`).
    fn render_rename_error(&self) -> Option<AnyElement> {
        let r = self.rename.as_ref()?;
        let err = r.error.as_ref()?;
        let pos = match r.text_bounds.get() {
            Some(b) => point(
                px((f32::from(b.origin.x) - self.metrics.inner_gap_tight).max(8.0)),
                b.bottom() + px(6.0),
            ),
            None => point(px(16.0), px(self.height() + 4.0)),
        };
        let bg = crate::palette::hsla(self.tokens.semantic.error_bg.over(self.tokens.surface.elevated));
        let t = &self.tokens.typography;
        Some(
            deferred(
                anchored().position(pos).child(
                    div()
                        .id("rename-error-popover")
                        .px(px(self.metrics.inner_gap))
                        .py(px(self.metrics.xxs()))
                        .rounded(px(self.metrics.radius))
                        .bg(bg)
                        .border_1()
                        .border_color(self.palette.error)
                        .text_size(px(t.ui_size_small))
                        .text_color(self.palette.error)
                        .whitespace_nowrap()
                        .child(err.to_string()),
                ),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }
}

impl EntityInputHandler for TwoLayerTabBar {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.rename.as_ref()?;
        let range = r.buffer.range_from_utf16(&range_utf16);
        *adjusted_range = Some(r.buffer.range_to_utf16(&range));
        Some(r.buffer.text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let r = self.rename.as_ref()?;
        let sel = r.buffer.selection();
        Some(UTF16Selection {
            range: r.buffer.range_to_utf16(&sel),
            reversed: r.buffer.cursor() < r.buffer.anchor(),
        })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        let r = self.rename.as_ref()?;
        r.buffer.marked().map(|m| r.buffer.range_to_utf16(&m))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(r) = self.rename.as_mut() {
            r.buffer.unmark();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self.rename.as_mut() else { return };
        let range = range_utf16.map(|rg| r.buffer.range_from_utf16(&rg));
        r.buffer.replace_range(range, new_text);
        r.error = None;
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self.rename.as_mut() else { return };
        let range = range_utf16.map(|rg| r.buffer.range_from_utf16(&rg));
        r.buffer
            .replace_and_mark(range, new_text, new_selected_range_utf16);
        r.error = None;
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.rename.as_ref()?;
        let range = r.buffer.range_from_utf16(&range_utf16);
        let bounds = r.text_bounds.get().unwrap_or(element_bounds);
        let sx = r.scroll_x.get();
        let view_w = f32::from(bounds.size.width).max(1.0);
        let (x0, x1) = match r.shaped.borrow().as_ref() {
            Some(line) => (
                f32::from(line.x_for_index(range.start)) - sx,
                f32::from(line.x_for_index(range.end)) - sx,
            ),
            None => (0.0, 0.0),
        };
        let clamped_x0 = x0.clamp(0.0, view_w);
        let w = (x1 - x0).max(2.0).min((view_w - clamped_x0).max(2.0));
        Some(Bounds::new(
            point(bounds.origin.x + px(clamped_x0), bounds.origin.y),
            size(px(w), bounds.size.height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let r = self.rename.as_ref()?;
        let byte_idx = self.rename_index_for_point(point);
        Some(r.buffer.offset_to_utf16(byte_idx))
    }
}

impl Render for TwoLayerTabBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width);
        let now = Instant::now();
        let (l1, l1_info) = self.render_l1(width, now, window, cx);
        let (l2, l2_animating) = self.render_l2(width, now, window, cx);
        if l1_info.animating || l2_animating {
            window.request_animation_frame();
        }
        let t = &self.tokens.typography;
        div()
            .id("zenterm-two-layer-tabbar")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.l1.press.is_some() {
                        this.on_release(Layer::One, cx);
                    }
                    if this.l2.press.is_some() {
                        this.on_release(Layer::Two, cx);
                    }
                    if let Some(r) = this.rename.as_mut()
                        && r.selecting
                    {
                        r.selecting = false;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.l1.press.is_some() {
                        this.on_release(Layer::One, cx);
                    }
                    if this.l2.press.is_some() {
                        this.on_release(Layer::Two, cx);
                    }
                    if let Some(r) = this.rename.as_mut()
                        && r.selecting
                    {
                        r.selecting = false;
                        cx.notify();
                    }
                }),
            )
            .flex()
            .flex_col()
            .w_full()
            .h(px(self.height()))
            .flex_shrink_0()
            .font_family(t.ui_family.clone())
            .text_size(px(t.ui_size))
            .child(l1)
            .child(l2)
            .children(self.rename_drag_listener(cx))
            .children(self.render_rename_error())
    }
}
