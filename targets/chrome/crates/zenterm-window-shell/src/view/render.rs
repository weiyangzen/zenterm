//! `Render` for [`WindowShell`]: chrome on top, tiling canvas + widget rail below, with the
//! ephemeral overlay, drop overlay and toasts layered over the canvas.

use super::icons::{Icon, icon};
use super::pane::{PaneProps, elevation, ring};
use super::{DraggedPane, WindowShell};
use crate::geometry::pane_area;
use crate::window::{
    BalancePanes, ClosePane, CommandPalette, EditCopy, EditFind, EditPaste, EditSelectAll, Minimize,
    NewTermTab, NewWorktreeTab, OpenFolder, OpenHosts, OpenSettings, SplitDown, SplitRight, ThemeDark,
    ThemeLight, ThemeSystem, ToggleBroadcast, ToggleFullScreen, ToggleRail, ToggleTheme, ToggleZoom,
    ZoomWindow,
};
use gpui::{
    AnyElement, Context, IntoElement, MouseButton, ParentElement, Render, Styled, Window, deferred, div,
    prelude::*, px,
};
use std::time::Instant;
use zenterm_two_layer_tabbar::TabBarEvent;
use zenterm_view_api::platform::shortcut_hint;
use zenterm_view_api::{ThemeMode, ToastKind, view_kind};

impl Render for WindowShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.drop.is_some() && !cx.has_active_drag() {
            self.drop = None;
        }
        let (cw, ch) = self.canvas_size(window);
        let canvas = self.render_canvas(cw, ch, window, cx);
        let rail = self.render_rail(cx);
        let menu = self.render_context_menu(cx);
        let app_menu = self.render_app_menu(cx);
        let broadcast_banner = self.render_broadcast_banner(cx);
        let open_picker = self.render_open_picker(cx);
        let palette = self.render_palette(cx);
        let auth_modal = self.render_auth_modal(cx);
        let t = &self.tokens;
        div()
            .id("zenterm-window-shell")
            .key_context("WindowShell")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .when(!cfg!(target_os = "macos") || self.style.opaque, |d| d.bg(self.colors.window_bg))
            .font_family(t.typography.ui_family.clone())
            .text_size(px(t.typography.ui_size))
            .text_color(self.colors.text)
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
            .children(app_menu)
            .children(open_picker)
            .children(palette)
            .children(auth_modal)
    }
}

impl WindowShell {
    fn render_canvas(&mut self, w: f32, h: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens.clone();
        let gap = t.geometry.pane_gap;
        let area = pane_area(w, h, &t);
        let rects = self.core.rects(area, gap);
        let (ephemeral, magnified, focused) = match self.core.active_panes() {
            Some((_, p)) => (
                p.layout.ephemeral.clone(),
                p.layout.magnified.clone(),
                p.layout.focused().cloned(),
            ),
            None => (None, None, None),
        };
        let overlay_open = ephemeral.is_some();
        let mut panes = Vec::with_capacity(rects.len());
        let mut overlay = None;
        for (block, rect) in rects {
            let is_overlay = ephemeral.as_ref() == Some(&block);
            let props = PaneProps {
                focused: if overlay_open {
                    is_overlay
                } else {
                    focused.as_ref() == Some(&block)
                },
                magnified: magnified.as_ref() == Some(&block),
                overlay: is_overlay,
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
        let drop = self.drop_overlay(Instant::now());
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
            .on_drag_move::<DraggedPane>(cx.listener(Self::on_drag_move))
            .on_drop::<DraggedPane>(cx.listener(Self::on_drop))
            .children(panes)
            .children(self.render_dividers(w, h, cx))
            .children(self.divider_listener(cx))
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
            .when(empty, |d| d.child(self.render_empty(cx)))
            .child(toasts)
            .into_any_element()
    }

    fn render_toasts(&self, _cx: &mut Context<Self>) -> AnyElement {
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

    fn render_empty(&self, cx: &mut Context<Self>) -> AnyElement {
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
                            .child(div().text_color(c.text_muted).child(shortcut_hint("⇧⌘O", "Ctrl+Shift+O")))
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
                            .child(div().text_color(c.text_muted).child(shortcut_hint("⇧⌘K", "Ctrl+Shift+K")))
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
        let item = |id: &'static str,
                    label: &'static str,
                    hint: Option<&'static str>,
                    active: bool,
                    action: Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static>|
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
