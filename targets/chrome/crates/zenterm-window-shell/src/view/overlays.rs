//! Floating overlays for [`WindowShell`]: Quick Connect / Command Palette (`⇧⌘K`),
//! Layer-1 `[+]` Local + SSH workspace picker, Active Broadcast banner, and strict
//! Interactive Auth / TOFU / Red-Alert MITM Modal (`V15` §2.4 & §3.3, `DEC-12`).
use super::WindowShell;
use super::icons::{Icon, icon};
use super::pane::elevation;
use crate::palette::PaletteCategory;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use zenterm_view_api::{InteractiveChallenge, view_kind};

impl WindowShell {
    /// Unmistakable amber/coral banner at the top of the canvas when Broadcast Input is active.
    pub(super) fn render_broadcast_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = self.active_broadcast_count();
        if count == 0 {
            return None;
        }
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        Some(
            div()
                .id("broadcast-banner")
                .w_full()
                .h(px(28.0))
                .px(px(s.md))
                .flex()
                .items_center()
                .justify_between()
                .bg(c.warn)
                .text_color(gpui::black())
                .text_size(px(t.typography.ui_size_small))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(s.xs))
                        .child(icon(Icon::Radio, 14.0, gpui::black()))
                        .child(SharedString::from(format!(
                            "BROADCAST INPUT ACTIVE · mirroring keystrokes to {count} panes"
                        ))),
                )
                .child(
                    div()
                        .id("broadcast-stop-btn")
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(gpui::black())
                        .text_color(gpui::white())
                        .cursor_pointer()
                        .child("Stop Broadcast")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_broadcast(None, Vec::new(), window, cx);
                        })),
                )
                .into_any_element(),
        )
    }

    /// Layer-1 `[+]` dual picker offering Local Folder (`⇧⌘O`), Quick Connect SSH (`⇧⌘K`),
    /// and Browse Saved Hosts (`V15` §2.4).
    pub(super) fn render_open_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.open_picker {
            return None;
        }
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        Some(
            div()
                .id("l1-open-picker-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(c.scrim)
                .flex()
                .items_start()
                .justify_center()
                .pt(px(56.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.open_picker = false;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("l1-open-picker-card")
                        .w(px(340.0))
                        .p(px(s.sm))
                        .rounded(px(s.sm + s.xxs))
                        .bg(c.elevated)
                        .border_1()
                        .border_color(c.hairline_strong)
                        .shadow(elevation(c, s.sm, s.xl))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .gap(px(s.xs))
                        .child(
                            div()
                                .px(px(s.sm))
                                .py(px(s.xxs))
                                .text_size(px(t.typography.ui_size_small))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.text_secondary)
                                .child("Open Workspace"),
                        )
                        .child(
                            div()
                                .id("picker-local-folder")
                                .px(px(s.sm))
                                .py(px(s.sm))
                                .rounded(px(t.geometry.tab_radius))
                                .cursor_pointer()
                                .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(s.sm))
                                        .child(icon(Icon::Folder, 15.0, c.text))
                                        .child("Open Local Folder…"),
                                )
                                .child(
                                    div().text_color(c.text_muted).child(
                                        zenterm_view_api::platform::shortcut_hint("⇧⌘O", "Ctrl+Shift+O"),
                                    ),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_picker = false;
                                    this.pick_folder(window, cx);
                                })),
                        )
                        .child(
                            div()
                                .id("picker-quick-ssh")
                                .px(px(s.sm))
                                .py(px(s.sm))
                                .rounded(px(t.geometry.tab_radius))
                                .cursor_pointer()
                                .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(s.sm))
                                        .child(icon(Icon::Server, 15.0, c.ring))
                                        .child("Quick Connect SSH / Host…"),
                                )
                                .child(
                                    div().text_color(c.text_muted).child(
                                        zenterm_view_api::platform::shortcut_hint("⇧⌘K", "Ctrl+Shift+K"),
                                    ),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_picker = false;
                                    this.open_command_palette(window, cx);
                                })),
                        )
                        .child(
                            div()
                                .id("picker-hosts-vault")
                                .px(px(s.sm))
                                .py(px(s.sm))
                                .rounded(px(t.geometry.tab_radius))
                                .cursor_pointer()
                                .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(s.sm))
                                        .child(icon(Icon::Server, 15.0, c.text_secondary))
                                        .child("Browse Saved Hosts Vault"),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_picker = false;
                                    this.open_kind(view_kind::HOSTS, None, window, cx);
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Floating Quick Connect & Command Palette (`⇧⌘K`).
    pub(super) fn render_palette(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pal = self.palette.as_ref()?;
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let items = pal.items();
        let selected = pal.selected.min(items.len().saturating_sub(1));
        let query_display: SharedString = if pal.query.is_empty() {
            "Type host, ssh://user@host, telnet://, serial://, snippet, or command…".into()
        } else {
            pal.query.clone().into()
        };
        let query_empty = pal.query.is_empty();

        let rows = items.into_iter().enumerate().map(|(ix, item)| {
            let is_sel = ix == selected;
            let action = item.action.clone();
            let badge_color = match item.category {
                PaletteCategory::QuickConnect => c.ring,
                PaletteCategory::Host => c.success,
                PaletteCategory::Tunnel => c.warn,
                PaletteCategory::Snippet | PaletteCategory::Template | PaletteCategory::Command => {
                    c.text_secondary
                }
            };
            let has_subtitle = !item.subtitle.is_empty();
            div()
                .id(("palette-row", ix))
                .w_full()
                .px(px(s.sm))
                .py(px(s.xs + 2.0))
                .rounded(px(t.geometry.tab_radius))
                .cursor_pointer()
                .when(is_sel, |d| d.bg(c.selected))
                .when(!is_sel && hover, |d| d.hover(|d| d.bg(c.hover)))
                .flex()
                .items_center()
                .gap(px(s.sm))
                .min_w_0()
                .overflow_hidden()
                .child(
                    div()
                        .flex_none()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .bg(c.header)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(badge_color)
                        .child(item.category.badge()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .overflow_hidden()
                        .child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(t.typography.ui_size))
                                .text_color(c.text)
                                .child(item.title),
                        )
                        .when(has_subtitle, |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(t.typography.ui_size_small))
                                    .text_color(c.text_muted)
                                    .child(item.subtitle),
                            )
                        }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.execute_palette_action(action.clone(), window, cx);
                }))
                .into_any_element()
        });

        Some(
            div()
                .id("command-palette-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(c.scrim)
                .flex()
                .items_start()
                .justify_center()
                .pt(px(64.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.palette = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("command-palette-card")
                        .w(px(640.0))
                        .max_h(px(480.0))
                        .overflow_hidden()
                        .p(px(s.sm))
                        .rounded(px(s.sm + s.xxs))
                        .bg(c.elevated)
                        .border_1()
                        .border_color(c.hairline_strong)
                        .shadow(elevation(c, s.sm, s.xl + s.sm))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .gap(px(s.xs))
                        .child(
                            div()
                                .px(px(s.sm))
                                .py(px(s.sm))
                                .rounded(px(t.geometry.tab_radius))
                                .bg(c.canvas)
                                .border_1()
                                .border_color(c.ring)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(s.sm))
                                .min_w_0()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .font_family(t.typography.mono_family.clone())
                                        .text_size(px(t.typography.ui_size))
                                        .text_color(if query_empty { c.text_muted } else { c.text })
                                        .child(query_display),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .text_size(px(11.0))
                                        .text_color(c.text_muted)
                                        .child("↵ run · esc close"),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .overflow_hidden()
                                .children(rows),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Right-sidebar `Call for Grid` (`#N`) drawer (`CHR-026`, `DEC-22`).
    pub(super) fn render_call_grid_drawer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let cg = self.call_grid.as_ref()?;
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;
        let items = cg.filtered();
        let selected = cg.selected.min(items.len().saturating_sub(1));
        let query_empty = cg.query.is_empty();
        let query_display: SharedString = if query_empty {
            "Type grid # (e.g. 12) or filter TAB/PAGE…".into()
        } else {
            cg.query.clone().into()
        };
        let submit_num = cg.resolve_grid_num();

        let rows: Vec<AnyElement> = items
            .into_iter()
            .take(16)
            .enumerate()
            .map(|(ix, entry)| {
                let is_sel = ix == selected;
                let gnum = entry.grid_num;
                let row_sel = format!("call-grid-row-{gnum}");
                let mut tags = Vec::new();
                if entry.pinned {
                    tags.push("PIN");
                }
                if entry.minimized {
                    tags.push("MIN");
                }
                if entry.in_active_tab {
                    tags.push("HERE");
                }
                let subtitle = match entry.cwd.as_deref() {
                    Some(cwd) if !cwd.is_empty() => format!(
                        "{} / {} · {}",
                        entry.workspace_name,
                        entry.tab_title,
                        super::pane::tildify(cwd, self.home.as_deref())
                    ),
                    _ => format!("{} / {}", entry.workspace_name, entry.tab_title),
                };
                div()
                    .id(SharedString::from(row_sel.clone()))
                    .debug_selector(move || row_sel.clone())
                    .w_full()
                    .px(px(s.sm))
                    .py(px(s.xs + 1.0))
                    .rounded(px(t.geometry.tab_radius))
                    .cursor_pointer()
                    .when(is_sel, |d| d.bg(c.selected))
                    .when(!is_sel && hover, |d| d.hover(|d| d.bg(c.hover)))
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(c.header)
                            .border_1()
                            .border_color(if entry.pinned { c.ring } else { c.hairline })
                            .font_family(t.typography.mono_family.clone())
                            .text_size(px(t.typography.ui_size_small))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if entry.pinned { c.ring } else { c.text })
                            .child(SharedString::from(format!("#{gnum}"))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(s.xs))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(t.typography.ui_size))
                                            .text_color(c.text)
                                            .child(SharedString::from(entry.tab_title)),
                                    )
                                    .when(!tags.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .px(px(4.0))
                                                .rounded(px(3.0))
                                                .bg(c.header)
                                                .text_size(px(9.0))
                                                .text_color(c.text_muted)
                                                .child(SharedString::from(tags.join(" · "))),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(t.typography.ui_size_small))
                                    .text_color(c.text_muted)
                                    .child(SharedString::from(subtitle)),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.call_grid = None;
                        this.call_grid_by_num(gnum, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();

        Some(
            div()
                .id("call-grid-scrim")
                .absolute()
                .inset_0()
                .bg(c.scrim)
                .flex()
                .items_start()
                .justify_end()
                .pt(px(72.0))
                .pr(px(48.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.call_grid = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("call-grid-overlay")
                        .debug_selector(|| "call-grid-overlay".into())
                        .w(px(380.0))
                        .max_h(px(480.0))
                        .overflow_hidden()
                        .p(px(s.sm))
                        .rounded(px(s.sm + s.xxs))
                        .bg(c.elevated)
                        .border_1()
                        .border_color(c.hairline_strong)
                        .shadow(elevation(c, s.sm, s.xl + s.sm))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .gap(px(s.xs))
                        .child(
                            div()
                                .px(px(s.xs))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(s.xs))
                                        .child(icon(Icon::GridCall, 14.0, c.ring))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.text)
                                                .child("Call for Grid"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(c.text_muted)
                                        .child("↵ move here · esc"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(s.xs))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .px(px(s.sm))
                                        .py(px(s.xs + 2.0))
                                        .rounded(px(t.geometry.tab_radius))
                                        .bg(c.canvas)
                                        .border_1()
                                        .border_color(c.ring)
                                        .font_family(t.typography.mono_family.clone())
                                        .text_size(px(t.typography.ui_size))
                                        .text_color(if query_empty { c.text_muted } else { c.text })
                                        .truncate()
                                        .child(query_display),
                                )
                                .child(
                                    div()
                                        .id("call-grid-submit")
                                        .debug_selector(|| "call-grid-submit".into())
                                        .px(px(s.sm))
                                        .py(px(s.xs + 2.0))
                                        .rounded(px(t.geometry.tab_radius))
                                        .bg(if submit_num.is_some() { c.ring } else { c.selected })
                                        .text_color(if submit_num.is_some() {
                                            gpui::white()
                                        } else {
                                            c.text_muted
                                        })
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .cursor_pointer()
                                        .child("Call")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(num) = submit_num {
                                                this.call_grid = None;
                                                this.call_grid_by_num(num, window, cx);
                                            }
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .overflow_hidden()
                                .when(rows.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .px(px(s.sm))
                                            .py(px(s.md))
                                            .text_size(px(t.typography.ui_size_small))
                                            .text_color(c.text_muted)
                                            .child("No matching grid # found"),
                                    )
                                })
                                .children(rows),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Strict Interactive Auth / TOFU / Red-Alert MITM Modal (`V15` §2.4, `DEC-12`).
    pub(super) fn render_auth_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.auth_modal.as_ref()?;
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let mitm = modal.is_mitm_alert();
        let border_color = if mitm { c.error } else { c.hairline_strong };

        let mut body = div().flex().flex_col().gap(px(s.sm));
        match &modal.challenge {
            InteractiveChallenge::HostKeyMismatch {
                host,
                port,
                expected,
                presented,
            } => {
                body = body
                    .child(
                        div()
                            .px(px(s.sm))
                            .py(px(s.xs))
                            .rounded(px(4.0))
                            .bg(c.error)
                            .text_color(gpui::white())
                            .font_weight(FontWeight::BOLD)
                            .child("HOST KEY CHANGED — POSSIBLE MITM ATTACK"),
                    )
                    .child(
                        div()
                            .text_color(c.text)
                            .child(SharedString::from(format!(
                                "Connection to {host}:{port} was aborted because the remote host key does not match your known_hosts record."
                            ))),
                    )
                    .child(
                        div()
                            .p(px(s.sm))
                            .rounded(px(4.0))
                            .bg(c.canvas)
                            .font_family(t.typography.mono_family.clone())
                            .text_size(px(11.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(SharedString::from(format!("Expected:  {expected}")))
                            .child(
                                div()
                                    .text_color(c.error)
                                    .child(SharedString::from(format!("Presented: {presented}"))),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text_secondary)
                            .child(SharedString::from(format!(
                                "If you intentionally reinstalled this server, remove the old key in Hosts → Known Hosts or run: ssh-keygen -R {host}"
                            ))),
                    );
            }
            InteractiveChallenge::HostKeyTofu {
                host,
                port,
                algo,
                fingerprint_sha256,
            } => {
                body = body
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.text)
                            .child("Verify Unknown SSH Host Key (TOFU)"),
                    )
                    .child(
                        div()
                            .text_color(c.text_secondary)
                            .child(SharedString::from(format!(
                                "First connection to {host}:{port} ({algo}). Verify this fingerprint before trusting:"
                            ))),
                    )
                    .child(
                        div()
                            .p(px(s.sm))
                            .rounded(px(4.0))
                            .bg(c.canvas)
                            .font_family(t.typography.mono_family.clone())
                            .text_size(px(11.0))
                            .text_color(c.ring)
                            .child(fingerprint_sha256.clone()),
                    );
            }
            InteractiveChallenge::Password { host, prompt } => {
                let masked = modal.masked_display(0);
                body = body
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SharedString::from(format!("Authenticate · {host}"))),
                    )
                    .child(div().text_color(c.text_secondary).child(prompt.clone()))
                    .child(
                        div()
                            .px(px(s.sm))
                            .py(px(s.sm))
                            .rounded(px(4.0))
                            .bg(c.canvas)
                            .border_1()
                            .border_color(c.ring)
                            .font_family(t.typography.mono_family.clone())
                            .child(if masked.is_empty() {
                                "••••••••".to_string()
                            } else {
                                masked
                            }),
                    )
                    .child(
                        div()
                            .id("auth-save-keychain")
                            .cursor_pointer()
                            .text_size(px(t.typography.ui_size_small))
                            .text_color(c.text_secondary)
                            .child(if modal.save_to_keychain {
                                "[x] Save in OS Keychain"
                            } else {
                                "[ ] Save in OS Keychain"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(m) = &mut this.auth_modal {
                                    m.save_to_keychain = !m.save_to_keychain;
                                    cx.notify();
                                }
                            })),
                    );
            }
            InteractiveChallenge::Passphrase { key_path } => {
                let masked = modal.masked_display(0);
                body = body
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Unlock Private Key"),
                    )
                    .child(
                        div()
                            .text_color(c.text_secondary)
                            .child(SharedString::from(format!("Passphrase for {key_path}"))),
                    )
                    .child(
                        div()
                            .px(px(s.sm))
                            .py(px(s.sm))
                            .rounded(px(4.0))
                            .bg(c.canvas)
                            .border_1()
                            .border_color(c.ring)
                            .font_family(t.typography.mono_family.clone())
                            .child(if masked.is_empty() {
                                "••••••••".to_string()
                            } else {
                                masked
                            }),
                    );
            }
            InteractiveChallenge::KeyboardInteractive {
                name,
                instructions,
                prompts,
            } => {
                body = body
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(
                        if name.is_empty() {
                            "2FA / Challenge".to_string()
                        } else {
                            name.clone()
                        },
                    )))
                    .when(!instructions.is_empty(), |d| {
                        d.child(div().text_color(c.text_secondary).child(instructions.clone()))
                    });
                for (ix, pr) in prompts.iter().enumerate() {
                    let active = ix == modal.active_field;
                    let display = modal.masked_display(ix);
                    body = body.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(t.typography.ui_size_small))
                                    .text_color(c.text_secondary)
                                    .child(pr.prompt.clone()),
                            )
                            .child(
                                div()
                                    .id(("auth-kbd-field", ix))
                                    .px(px(s.sm))
                                    .py(px(s.xs))
                                    .rounded(px(4.0))
                                    .bg(c.canvas)
                                    .border_1()
                                    .border_color(if active { c.ring } else { c.hairline })
                                    .font_family(t.typography.mono_family.clone())
                                    .child(display)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(m) = &mut this.auth_modal {
                                            m.active_field = ix;
                                            cx.notify();
                                        }
                                    })),
                            ),
                    );
                }
            }
        }

        // Security invariant (DEC-12): MITM mismatch ONLY renders "Disconnect (Safe)".
        let buttons = if mitm {
            div().flex().justify_end().gap(px(s.sm)).child(
                div()
                    .id("auth-mitm-disconnect")
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .bg(c.error)
                    .text_color(gpui::white())
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child("Disconnect (Safe)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(m) = this.auth_modal.take() {
                            m.cancel();
                        }
                        cx.notify();
                    })),
            )
        } else {
            let accept_label = match &modal.challenge {
                InteractiveChallenge::HostKeyTofu { .. } => "Trust & Save to known_hosts",
                _ => "Submit",
            };
            div()
                .flex()
                .justify_end()
                .gap(px(s.sm))
                .child(
                    div()
                        .id("auth-cancel")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .bg(c.selected)
                        .text_color(c.text)
                        .cursor_pointer()
                        .child("Cancel")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.resolve_auth_modal(false, cx);
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("auth-accept")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .bg(c.ring)
                        .text_color(gpui::white())
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .child(accept_label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.resolve_auth_modal(true, cx);
                            cx.notify();
                        })),
                )
        };

        Some(
            div()
                .id("auth-modal-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(c.scrim)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("auth-modal-card")
                        .w(px(540.0))
                        .overflow_hidden()
                        .p(px(s.lg))
                        .rounded(px(s.sm + s.xxs))
                        .bg(c.elevated)
                        .border_2()
                        .border_color(border_color)
                        .shadow(elevation(c, s.sm, s.xl + s.sm))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .gap(px(s.md))
                        .child(body)
                        .child(buttons),
                )
                .into_any_element(),
        )
    }

    /// Floating modal for `Import Grid ID…` (into a PAGE) and `Import PAGE ID…` (into a TAB).
    pub(super) fn render_import_id_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.import_modal.as_ref()?;
        let t = &self.tokens;
        let c = &self.colors;
        let s = &t.spacing;
        let hover = !self.style.ignore_hover;

        let (heading, placeholder, hint) = match &modal.target {
            super::ImportTarget::GridIntoPage { tab_title, .. } => (
                format!("Import Grid ID → {tab_title}"),
                "Paste #N or blk-… (e.g. #12)".to_owned(),
                "Moves the Grid into this PAGE without restarting its terminal.".to_owned(),
            ),
            super::ImportTarget::PageIntoTab { workspace_name, .. } => (
                format!("Import PAGE ID → {workspace_name}"),
                "Paste tab-… PAGE ID".to_owned(),
                "Moves the entire PAGE (all grids & live PTYs) into this TAB.".to_owned(),
            ),
        };
        let query_display = if modal.query.is_empty() {
            placeholder
        } else {
            format!("{}|", modal.query)
        };
        let is_empty = modal.query.is_empty();

        Some(
            div()
                .id("import-id-modal-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(c.scrim)
                .flex()
                .items_start()
                .justify_center()
                .pt(px(88.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.import_modal = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("import-id-modal-card")
                        .w(px(440.0))
                        .p(px(s.md))
                        .rounded(px(s.sm + s.xxs))
                        .bg(c.elevated)
                        .border_1()
                        .border_color(c.hairline_strong)
                        .shadow(elevation(c, s.sm, s.xl))
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .gap(px(s.sm))
                        .child(
                            div()
                                .text_size(px(t.typography.ui_size))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.text)
                                .truncate()
                                .child(SharedString::from(heading)),
                        )
                        .child(
                            div()
                                .text_size(px(t.typography.ui_size_small))
                                .text_color(c.text_secondary)
                                .child(SharedString::from(hint)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(s.xs))
                                .child(
                                    div()
                                        .id("import-id-input")
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(32.0))
                                        .px(px(s.sm))
                                        .flex()
                                        .items_center()
                                        .rounded(px(t.geometry.tab_radius))
                                        .bg(c.canvas)
                                        .border_1()
                                        .border_color(c.ring)
                                        .font_family(t.typography.mono_family.clone())
                                        .text_size(px(t.typography.ui_size_small))
                                        .text_color(if is_empty { c.text_muted } else { c.text })
                                        .truncate()
                                        .child(SharedString::from(query_display)),
                                )
                                .child(
                                    div()
                                        .id("import-id-paste")
                                        .h(px(32.0))
                                        .px(px(s.sm))
                                        .flex()
                                        .items_center()
                                        .rounded(px(t.geometry.tab_radius))
                                        .bg(c.hover)
                                        .border_1()
                                        .border_color(c.hairline_strong)
                                        .cursor_pointer()
                                        .when(hover, |d| d.hover(|d| d.bg(c.selected)))
                                        .text_size(px(t.typography.ui_size_small))
                                        .text_color(c.text)
                                        .child("Paste")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.paste_into_import_modal(cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(s.xs))
                                .pt(px(s.xxs))
                                .child(
                                    div()
                                        .id("import-id-cancel")
                                        .h(px(28.0))
                                        .px(px(s.md))
                                        .flex()
                                        .items_center()
                                        .rounded(px(t.geometry.tab_radius))
                                        .cursor_pointer()
                                        .when(hover, |d| d.hover(|d| d.bg(c.hover)))
                                        .text_size(px(t.typography.ui_size_small))
                                        .text_color(c.text_secondary)
                                        .child("Cancel")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.import_modal = None;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("import-id-submit")
                                        .h(px(28.0))
                                        .px(px(s.md))
                                        .flex()
                                        .items_center()
                                        .rounded(px(t.geometry.tab_radius))
                                        .bg(c.ring)
                                        .cursor_pointer()
                                        .text_size(px(t.typography.ui_size_small))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(gpui::white())
                                        .child("Import")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.submit_import_modal(window, cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
