//! Pane chrome drawn over the grid: optional header (`local · ~/path` + agent badge), the
//! floating `Cmd+F` search pill, the paste-confirmation and link-confirmation sheets,
//! transient toasts, the OSC 8 URL tooltip and the "scrolled back" pill.
use gpui::{
    AnyElement, BoxShadow, Context, CursorStyle, Div, FontWeight, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, PathBuilder, Render, SharedString, StatefulInteractiveElement, Styled,
    Window, canvas, div, point, px,
};
use zenterm_view_api::{HostRequest, ToastKind};

use crate::element::TermElement;
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, TEXT_LEFT, TEXT_TOP, Theme};
use crate::view::{
    ClearScrollback, ConfirmPaste, Copy, Find, FindNext, FindPrevious, KEY_CONTEXT, Paste, ScrollPageDown,
    ScrollPageUp, SelectAll, TermBlockView,
};

/// Lines of a pasted payload previewed in the confirmation sheet.
const PREVIEW_LINES: usize = 4;
/// Characters per previewed line.
const PREVIEW_COLS: usize = 64;

fn shadow(theme: &Theme, y: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: theme.shadow,
        offset: point(px(0.0), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
    }]
}

/// Middle-truncate `s` to `max` characters.
pub fn ellipsize(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_owned();
    }
    let head: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

/// Vector magnifier glyph (never a font glyph, so it is crisp in both themes).
fn search_icon(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            let o = b.origin;
            let mut ring = PathBuilder::stroke(px(1.5));
            let (cx, cy, r) = (6.0, 6.0, 4.0);
            ring.move_to(point(o.x + px(cx + r), o.y + px(cy)));
            for i in 1..=24 {
                let a = std::f32::consts::TAU * i as f32 / 24.0;
                ring.line_to(point(o.x + px(cx + r * a.cos()), o.y + px(cy + r * a.sin())));
            }
            if let Ok(p) = ring.build() {
                window.paint_path(p, color);
            }
            let mut handle = PathBuilder::stroke(px(1.5));
            handle.move_to(point(o.x + px(9.0), o.y + px(9.0)));
            handle.line_to(point(o.x + px(12.5), o.y + px(12.5)));
            if let Ok(p) = handle.build() {
                window.paint_path(p, color);
            }
        },
    )
    .size(px(14.0))
    .flex_none()
}

impl TermBlockView {
    fn icon_button(&self, id: &'static str, glyph: &'static str) -> gpui::Stateful<Div> {
        let t = &self.theme;
        div()
            .id(id)
            .size(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS_SM))
            .text_size(t.small())
            .text_color(t.text_secondary)
            .cursor(CursorStyle::PointingHand)
            .when_hover(!self.opts.static_pointer, t.hover)
            .child(glyph)
    }

    fn render_header(&self) -> AnyElement {
        let t = &self.theme;
        let header = self.session.header();
        let location = header.location.unwrap_or_default();
        let (conn, path) = location.split_once(" · ").unwrap_or(("local", location.as_str()));
        let focused_text = t.text;
        let badge = header.badge.map(|b| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(18.0))
                .px(px(8.0))
                .rounded_full()
                .bg(t.hover)
                .border_1()
                .border_color(t.hairline_strong)
                .text_size(t.small())
                .text_color(t.text_secondary)
                .child(div().size(px(6.0)).rounded_full().bg(t.accent))
                .child(SharedString::from(b))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(t.header_height())
            .px(px(12.0))
            .bg(t.header)
            .border_b_1()
            .border_color(t.hairline_strong)
            .font_family(t.ui.clone())
            .text_size(t.small())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(SharedString::from(conn.to_owned())),
                    )
                    .child(div().text_color(t.muted).child("·"))
                    .child(
                        div()
                            .text_color(focused_text)
                            .font_weight(FontWeight::MEDIUM)
                            .child(SharedString::from(path.to_owned())),
                    ),
            )
            .children(badge)
            .into_any_element()
    }

    fn render_search(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.theme;
        let invalid = self.search.is_invalid();
        let query = self.search.query().to_owned();
        let field = if query.is_empty() {
            div()
                .text_color(t.muted)
                .font_family(t.ui.clone())
                .child("Find (regex)")
        } else {
            div()
                .text_color(t.text)
                .child(SharedString::from(ellipsize(&query, 40)))
        };
        div()
            .absolute()
            .top(px(8.0))
            .right(px(12.0))
            .h(px(28.0))
            .pl(px(10.0))
            .pr(px(4.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded_full()
            .bg(t.elevated)
            .border_1()
            .border_color(if invalid { t.error } else { t.hairline_strong })
            .shadow(shadow(t, 4.0, 16.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(search_icon(t.muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w(px(148.0))
                    .font_family(t.mono.clone())
                    .text_size(t.small())
                    .child(field)
                    .child(div().ml(px(1.0)).w(px(1.5)).h(px(14.0)).bg(t.accent)),
            )
            .child(
                div()
                    .font(t.ui_tnum())
                    .text_size(t.small())
                    .text_color(if invalid { t.error } else { t.muted })
                    .child(SharedString::from(self.search.counter())),
            )
            .child(div().w(px(1.0)).h(px(14.0)).bg(t.hairline_strong))
            .child(
                self.icon_button("zt-search-prev", "↑")
                    .on_click(cx.listener(|v, _, w, cx| v.find_previous(&FindPrevious, w, cx))),
            )
            .child(
                self.icon_button("zt-search-next", "↓")
                    .on_click(cx.listener(|v, _, w, cx| v.find_next(&FindNext, w, cx))),
            )
            .child(
                self.icon_button("zt-search-close", "✕")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.search.close();
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// A centred sheet near the bottom of the pane.
    fn sheet(&self) -> Div {
        let t = &self.theme;
        div()
            .w(px(480.0))
            .max_w_full()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .rounded(px(RADIUS_LG))
            .bg(t.elevated)
            .border_1()
            .border_color(t.hairline_strong)
            .shadow(shadow(t, 8.0, 28.0))
            .font_family(t.ui.clone())
    }

    fn sheet_title(&self, glyph: &'static str, tint: Hsla, tint_bg: Hsla, title: String) -> Div {
        let t = &self.theme;
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .size(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(tint_bg)
                    .text_color(tint)
                    .text_size(t.small())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(glyph),
            )
            .child(
                div()
                    .text_size(t.base())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text)
                    .child(SharedString::from(title)),
            )
    }

    fn button(
        &self,
        id: &'static str,
        label: &'static str,
        hint: &'static str,
        primary: Option<(Hsla, Hsla)>,
    ) -> gpui::Stateful<Div> {
        let t = &self.theme;
        let (bg, fg) = primary.unwrap_or((t.hover, t.text));
        div()
            .id(id)
            .h(px(28.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(RADIUS_MD))
            .bg(bg)
            .text_size(t.small())
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .cursor(CursorStyle::PointingHand)
            .child(label)
            .child(div().opacity(0.7).font_weight(FontWeight::NORMAL).child(hint))
    }

    fn render_paste_sheet(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let verdict = self.session.pending_paste()?;
        let t = &self.theme;
        let text = verdict.text.trim_end_matches(['\r', '\n']);
        let lines: Vec<&str> = text.split(['\n', '\r']).collect();
        let n = lines.len().max(1);
        let title = if n > 1 {
            format!("Paste {n} lines into the terminal?")
        } else {
            "Paste into the terminal?".to_owned()
        };
        let reasons = verdict.reasons.iter().map(|r| {
            div()
                .flex()
                .gap(px(8.0))
                .text_size(t.small())
                .text_color(t.text_secondary)
                .child(div().text_color(t.warning).child("•"))
                .child(SharedString::from(r.clone()))
        });
        let mut preview: Vec<AnyElement> = lines
            .iter()
            .take(PREVIEW_LINES)
            .enumerate()
            .map(|(i, l)| {
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(12.0))
                            .text_color(t.muted)
                            .font(t.mono_tnum())
                            .child(SharedString::from(format!("{}", i + 1))),
                    )
                    .child(
                        div()
                            .text_color(t.text)
                            .whitespace_nowrap()
                            .child(SharedString::from(ellipsize(l, PREVIEW_COLS))),
                    )
                    .into_any_element()
            })
            .collect();
        if lines.len() > PREVIEW_LINES {
            preview.push(
                div()
                    .text_color(t.muted)
                    .child(SharedString::from(format!(
                        "… {} more",
                        lines.len() - PREVIEW_LINES
                    )))
                    .into_any_element(),
            );
        }
        let sheet = self
            .sheet()
            .child(self.sheet_title("!", t.warning, t.warning_bg, title))
            .child(div().flex().flex_col().gap(px(4.0)).children(reasons))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(RADIUS_MD))
                    .bg(t.canvas)
                    .border_1()
                    .border_color(t.hairline)
                    .font_family(t.mono.clone())
                    .text_size(t.small())
                    .children(preview),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        self.button("zt-paste-cancel", "Cancel", "esc", None)
                            .on_click(cx.listener(|v, _, _, cx| v.cancel_paste(cx))),
                    )
                    .child(
                        self.button("zt-paste-ok", "Paste anyway", "↩", Some((t.warning, t.on_accent)))
                            .on_click(cx.listener(|v, _, _, cx| v.confirm_paste(cx))),
                    ),
            );
        Some(self.bottom_center(sheet.into_any_element()))
    }

    fn render_link_sheet(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let url = self.link_confirm.as_ref()?;
        let t = &self.theme;
        let sheet = self
            .sheet()
            .child(self.sheet_title("↗", t.accent, t.selection, "Open file link?".to_owned()))
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(RADIUS_MD))
                    .bg(t.canvas)
                    .border_1()
                    .border_color(t.hairline)
                    .font_family(t.mono.clone())
                    .text_size(t.small())
                    .text_color(t.text)
                    .child(SharedString::from(ellipsize(url, 72))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        self.button("zt-link-cancel", "Cancel", "esc", None)
                            .on_click(cx.listener(|v, _, _, cx| v.resolve_link_confirm(false, cx))),
                    )
                    .child(
                        self.button("zt-link-open", "Open", "↩", Some((t.accent, t.on_accent)))
                            .on_click(cx.listener(|v, _, _, cx| v.resolve_link_confirm(true, cx))),
                    ),
            );
        Some(self.bottom_center(sheet.into_any_element()))
    }

    fn bottom_center(&self, child: AnyElement) -> AnyElement {
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(16.0))
            .px(px(16.0))
            .flex()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(child)
            .into_any_element()
    }

    fn render_toast(&self) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let t = &self.theme;
        let dot = match toast.kind {
            ToastKind::Info => t.accent,
            ToastKind::Success => t.success,
            ToastKind::Warning => t.warning,
            ToastKind::Error => t.error,
        };
        let pill = div()
            .h(px(32.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded_full()
            .bg(t.elevated)
            .border_1()
            .border_color(t.hairline_strong)
            .shadow(shadow(t, 4.0, 16.0))
            .font_family(t.ui.clone())
            .text_size(t.small())
            .text_color(t.text)
            .child(div().size(px(6.0)).rounded_full().bg(dot))
            .child(SharedString::from(ellipsize(&toast.message, 96)));
        Some(self.bottom_center(pill.into_any_element()))
    }

    fn render_tooltip(&self) -> Option<AnyElement> {
        let h = self.hover.as_ref()?;
        let t = &self.theme;
        let m = self.render.metrics?;
        let origin = self.render.origin;
        let left = f32::from(origin.x - px(TEXT_LEFT));
        let top = f32::from(origin.y - px(TEXT_TOP));
        let x = f32::from(h.pos.x) - left;
        let y = f32::from(origin.y + m.line_h * (h.row + 1) as f32) - top + 4.0;
        let allowed = matches!(
            crate::session::link_action(&h.url, self.opts.policy.allow_file_links),
            crate::session::LinkAction::Open(_)
        );
        Some(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .max_w(px(420.0))
                .px(px(8.0))
                .py(px(4.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .rounded(px(RADIUS_SM))
                .bg(t.elevated)
                .border_1()
                .border_color(t.hairline_strong)
                .shadow(shadow(t, 2.0, 8.0))
                .text_size(t.small())
                .child(
                    div()
                        .font_family(t.mono.clone())
                        .text_color(t.text)
                        .child(SharedString::from(ellipsize(&h.url, 64))),
                )
                .child(
                    div()
                        .font_family(t.ui.clone())
                        .text_color(if allowed { t.muted } else { t.error })
                        .child(if allowed {
                            "⌘-click to open"
                        } else {
                            "Link blocked by policy"
                        }),
                )
                .into_any_element(),
        )
    }

    fn render_status(&self, scrolled: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = &self.theme;
        let can_restart = self.exited && self.can_restart_local_shell();
        let (label, clickable) = if can_restart {
            ("Process exited · Restart shell".to_owned(), true)
        } else if self.exited {
            ("Process exited".to_owned(), false)
        } else if scrolled > 0 {
            (format!("↓ {scrolled} lines below"), true)
        } else {
            return None;
        };
        let pill = div()
            .id("zt-status")
            .absolute()
            .right(px(12.0))
            .bottom(px(8.0))
            .h(px(24.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .rounded_full()
            .bg(t.elevated)
            .border_1()
            .border_color(t.hairline_strong)
            .shadow(shadow(t, 2.0, 8.0))
            .font(t.ui_tnum())
            .text_size(t.small())
            .text_color(t.text_secondary)
            .child(SharedString::from(label));
        Some(if can_restart {
            pill.cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(|v, _, window, cx| v.drop_to_local_shell(window, cx)))
                .into_any_element()
        } else if clickable {
            pill.cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(|v, _, _, cx| v.jump_to_bottom(cx)))
                .into_any_element()
        } else {
            pill.into_any_element()
        })
    }

    /// Permanent red security badge on unencrypted Telnet sessions (`V15` §3.2).
    fn render_cleartext_banner(&self) -> AnyElement {
        let t = &self.theme;
        div()
            .absolute()
            .top(px(8.0))
            .left(px(10.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(RADIUS_SM))
            .bg(t.error)
            .text_color(gpui::white())
            .text_size(t.small())
            .font_weight(FontWeight::SEMIBOLD)
            .child("CLEARTEXT · TELNET")
            .into_any_element()
    }

    /// High-contrast amber/coral pill when this pane is broadcasting input (`V15` §3.2, `DEC-15`).
    /// Offsets below the `Cmd+F` search bar when search is open (`Y9`) and lets the user
    /// click to exclude/include this individual pane (`Y5`).
    fn render_broadcast_badge(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.theme;
        let top = if self.search.is_open() { 44.0 } else { 8.0 };
        let label = format!("BROADCAST · {} panes", self.broadcast_peers.max(1));
        div()
            .id("term-broadcast-pill")
            .absolute()
            .top(px(top))
            .right(px(10.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(RADIUS_SM))
            .bg(t.warning)
            .text_color(gpui::black())
            .text_size(t.small())
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(SharedString::from(label))
            .child(div().opacity(0.75).child("×"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|v, _, w, cx| {
                let _ = v.host.request(
                    HostRequest::ToggleBroadcastPane {
                        block_id: v.spec().block_id,
                    },
                    w,
                    cx,
                );
            }))
            .into_any_element()
    }

    /// Non-blocking in-pane overlay during background remote connect or retryable failure (`TRM-014`).
    fn render_conn_phase_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = &self.theme;
        match self.conn_phase() {
            crate::view::ConnPhase::Connected => None,
            crate::view::ConnPhase::Connecting => Some(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left(px(12.0))
                    .right(px(12.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(RADIUS_MD))
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.accent)
                    .shadow(shadow(t, 4.0, 14.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().size(px(8.0)).rounded_full().bg(t.accent))
                    .child(
                        div()
                            .text_size(t.small())
                            .text_color(t.text)
                            .font_weight(FontWeight::MEDIUM)
                            .child(SharedString::from(format!(
                                "Connecting to {}…",
                                self.spec().connection.short_label()
                            ))),
                    )
                    .into_any_element(),
            ),
            crate::view::ConnPhase::Failed(err) => Some(
                div()
                    .absolute()
                    .top(px(16.0))
                    .left(px(16.0))
                    .right(px(16.0))
                    .px(px(14.0))
                    .py(px(12.0))
                    .rounded(px(RADIUS_LG))
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.error)
                    .shadow(shadow(t, 8.0, 20.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(self.sheet_title(
                        "!",
                        t.error,
                        t.error.opacity(0.18),
                        format!("Connection failed · {}", self.spec().connection.short_label()),
                    ))
                    .child(
                        div()
                            .text_size(t.small())
                            .text_color(t.text_secondary)
                            .child(SharedString::from(err.clone())),
                    )
                    .child(
                        div().flex().items_center().gap(px(8.0)).child(
                            div()
                                .id("term-connect-retry")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(RADIUS_SM))
                                .bg(t.accent)
                                .text_color(gpui::white())
                                .text_size(t.small())
                                .font_weight(FontWeight::MEDIUM)
                                .cursor_pointer()
                                .child("Retry")
                                .on_click(cx.listener(|v, _, w, cx| v.reconnect_now(w, cx))),
                        ),
                    )
                    .into_any_element(),
            ),
        }
    }

    /// Non-intrusive top status banner when a remote SSH/Telnet/Serial session drops (`V15` §2.3).
    fn render_reconnect_banner(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.theme;
        let msg = match self.reconnect_countdown {
            Some(secs) => format!("Disconnected · Reconnecting in {secs}s…"),
            None => "Disconnected".to_string(),
        };
        div()
            .absolute()
            .top(px(8.0))
            .left(px(12.0))
            .right(px(12.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(RADIUS_MD))
            .bg(t.elevated)
            .border_1()
            .border_color(t.warning)
            .shadow(shadow(t, 4.0, 12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(t.small())
                    .text_color(t.text)
                    .child(SharedString::from(msg)),
            )
            .child(
                div()
                    .id("term-reconnect-now")
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(RADIUS_SM))
                    .bg(t.accent)
                    .text_color(gpui::white())
                    .text_size(t.small())
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .child("Reconnect now")
                    .on_click(cx.listener(|v, _, w, cx| v.reconnect_now(w, cx))),
            )
            .into_any_element()
    }
}

/// Hover background unless the pointer is ignored (golden renders).
trait WhenHover: Sized {
    fn when_hover(self, enabled: bool, bg: Hsla) -> Self;
}

impl WhenHover for gpui::Stateful<Div> {
    fn when_hover(self, enabled: bool, bg: Hsla) -> Self {
        if enabled {
            self.hover(move |s| s.bg(bg))
        } else {
            self
        }
    }
}

impl Render for TermBlockView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_theme(cx);
        self.sync_pulse(cx);
        let scrolled = self.io.terminal().lock().display_offset();
        let link_cursor = self.hover.is_some();
        let canvas_bg = self.theme.canvas;
        let mut overlays: Vec<AnyElement> = Vec::new();
        if self.search.is_open() {
            overlays.push(self.render_search(cx));
        }
        if self.spec().connection.is_cleartext() {
            overlays.push(self.render_cleartext_banner());
        }
        if self.broadcast_active {
            overlays.push(self.render_broadcast_badge(cx));
        }
        if let Some(phase_banner) = self.render_conn_phase_overlay(cx) {
            overlays.push(phase_banner);
        } else if self.exited && !self.spec().connection.is_local() {
            overlays.push(self.render_reconnect_banner(cx));
        }
        overlays.extend(self.render_status(scrolled, cx));
        overlays.extend(self.render_tooltip());
        if let Some(sheet) = self.render_paste_sheet(cx).or_else(|| self.render_link_sheet(cx)) {
            overlays.push(sheet);
        } else {
            overlays.extend(self.render_toast());
        }
        let mut root = div()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(canvas_bg)
            .overflow_hidden();
        if self.broadcast_active {
            // High-contrast amber/coral safety border preventing accidental production input (`DEC-15`).
            root = root.border_2().border_color(self.theme.warning);
        }
        root.on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|v, a: &Copy, w, cx| v.copy(a, w, cx)))
            .on_action(cx.listener(|v, a: &Paste, w, cx| v.paste(a, w, cx)))
            .on_action(cx.listener(|v, a: &Find, w, cx| v.find(a, w, cx)))
            .on_action(cx.listener(|v, a: &FindNext, w, cx| v.find_next(a, w, cx)))
            .on_action(cx.listener(|v, a: &FindPrevious, w, cx| v.find_previous(a, w, cx)))
            .on_action(cx.listener(|v, a: &SelectAll, w, cx| v.select_all(a, w, cx)))
            .on_action(cx.listener(|v, a: &ClearScrollback, w, cx| v.clear_scrollback(a, w, cx)))
            .on_action(cx.listener(|v, a: &ScrollPageUp, w, cx| v.page_up(a, w, cx)))
            .on_action(cx.listener(|v, a: &ScrollPageDown, w, cx| v.page_down(a, w, cx)))
            .on_action(cx.listener(|v, a: &ConfirmPaste, w, cx| v.confirm_paste_action(a, w, cx)))
            .on_drop::<gpui::ExternalPaths>(cx.listener(Self::drop_external_paths))
            .children(self.opts.show_header.then(|| self.render_header()))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .w_full()
                    .cursor(if link_cursor {
                        CursorStyle::PointingHand
                    } else {
                        CursorStyle::IBeam
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
                    .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
                    .on_mouse_move(cx.listener(Self::mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                    .on_scroll_wheel(cx.listener(Self::scroll_wheel))
                    .on_modifiers_changed(cx.listener(Self::modifiers_changed))
                    .child(TermElement::new(cx.entity()))
                    .children(overlays),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsize_truncates_by_chars() {
        assert_eq!(ellipsize("abc", 5), "abc");
        assert_eq!(ellipsize("abcdef", 4), "abc…");
        assert_eq!(ellipsize("中文中文中文", 3), "中文…");
    }
}
