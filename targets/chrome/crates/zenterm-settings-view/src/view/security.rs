//! The Security section (`blueprints/V141_FIXES_AND_INJECT_SPEC.md` §2.3):
//! opt-in `term.allow_pty_inject` switch (`zt send`), fail-closed OFF by default.
//!
//! Enabling requires an explicit second confirmation explaining the local-process injection
//! risk (`Confirm enable` / `Cancel`, `Esc` also cancels). Disabling applies immediately in
//! one click (safe direction).

use super::SettingsView;
use super::style::{RADIUS_MD, RADIUS_SM, Style};
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use zenterm_view_api::host::HostRequest;

impl SettingsView {
    /// Current state of the PTY input injection safety switch: `(enabled, pending_confirm)`.
    pub fn pty_inject_state(&self) -> (bool, bool) {
        (self.allow_pty_inject, self.pending_inject_confirm)
    }

    /// Re-read `term.allow_pty_inject` from `settings.toml` (fail-closed `false`).
    pub(crate) fn refresh_pty_inject(&mut self) {
        self.allow_pty_inject = zenterm_config::read_pty_inject(&self.opts.config_dir);
        if self.allow_pty_inject {
            self.pending_inject_confirm = false;
        }
    }

    /// Toggle click handler:
    /// - When currently OFF: enters inline confirmation (`pending_inject_confirm = true`) without
    ///   emitting `HostRequest::SetPtyInject` or writing config.
    /// - When currently ON: disables immediately (`HostRequest::SetPtyInject(false)`).
    pub fn click_pty_inject_toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_edit(cx);
        if self.allow_pty_inject {
            self.allow_pty_inject = false;
            self.pending_inject_confirm = false;
            if let Err(e) = self.host.request(HostRequest::SetPtyInject(false), window, cx) {
                tracing::warn!(error = %e, "cannot disable PTY input injection");
            }
        } else {
            self.pending_inject_confirm = true;
        }
        cx.notify();
    }

    /// Second-step confirmation: enables `term.allow_pty_inject` and notifies the host.
    pub fn confirm_pty_inject(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pending_inject_confirm {
            return;
        }
        self.pending_inject_confirm = false;
        self.allow_pty_inject = true;
        if let Err(e) = self.host.request(HostRequest::SetPtyInject(true), window, cx) {
            tracing::warn!(error = %e, "cannot enable PTY input injection");
        }
        cx.notify();
    }

    /// Cancel the pending enable confirmation without writing anything.
    pub fn cancel_pty_inject(&mut self, cx: &mut Context<Self>) {
        if self.pending_inject_confirm {
            self.pending_inject_confirm = false;
            cx.notify();
        }
    }

    pub(super) fn render_security(&mut self, st: &Style, cx: &mut Context<Self>) -> AnyElement {
        let s = st.sp();
        let enabled = self.allow_pty_inject;
        let pending = self.pending_inject_confirm;

        let status_label = if enabled { "On" } else { "Off" };
        let toggle = div()
            .id("security-pty-inject-toggle")
            .debug_selector(|| "settings-security-pty-inject-toggle".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(s.xs))
            .h(px(28.0))
            .px(px(s.md))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(if enabled { st.warning } else { st.hairline_strong })
            .bg(if enabled {
                Hsla::from(st.tokens.semantic.warning_bg)
            } else {
                st.field
            })
            .text_size(px(st.small()))
            .font_weight(st.medium())
            .text_color(if enabled { st.warning } else { st.text_secondary })
            .cursor_pointer()
            .child(status_label)
            .on_click(cx.listener(|this, _, window, cx| this.click_pty_inject_toggle(window, cx)));

        let caption = if enabled {
            "Enabled: local processes running as your user can inject text and Enter into any open terminal via `zt send` over the local UDS socket (never over SSH in-band OSC)."
        } else {
            "Disabled by default (fail-closed): `zt send` is refused so no external script or agent can type into an existing terminal pane."
        };

        let mut card = st
            .card()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(s.xxs))
                    .child(div().font_weight(st.medium()).child("Security"))
                    .child(div().text_size(px(st.small())).text_color(st.muted).child(
                        "Control high-privilege local automation boundaries. Saved to settings.toml under [term].",
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(s.md))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(s.xxs))
                            .child(
                                div()
                                    .font_weight(st.medium())
                                    .child("Allow external PTY input (`zt send`)"),
                            )
                            .child(
                                div()
                                    .text_size(px(st.small()))
                                    .text_color(st.muted)
                                    .child(caption),
                            ),
                    )
                    .child(toggle),
            );

        if pending {
            let confirm_btn = div()
                .id("security-pty-inject-confirm")
                .debug_selector(|| "settings-security-pty-inject-confirm".to_owned())
                .flex()
                .items_center()
                .h(px(28.0))
                .px(px(s.md))
                .rounded(px(RADIUS_SM))
                .bg(st.warning)
                .text_size(px(st.small()))
                .font_weight(st.medium())
                .text_color(Hsla::from(st.tokens.text.on_accent))
                .cursor_pointer()
                .child("Confirm enable")
                .on_click(cx.listener(|this, _, window, cx| this.confirm_pty_inject(window, cx)));

            let cancel_btn = st
                .hover_bg(
                    div()
                        .id("security-pty-inject-cancel")
                        .debug_selector(|| "settings-security-pty-inject-cancel".to_owned())
                        .flex()
                        .items_center()
                        .h(px(28.0))
                        .px(px(s.md))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(st.hairline_strong)
                        .text_size(px(st.small()))
                        .text_color(st.text)
                        .cursor_pointer()
                        .child("Cancel"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.cancel_pty_inject(cx)));

            card = card.child(
                div()
                    .id("security-pty-inject-confirm-box")
                    .debug_selector(|| "settings-security-pty-inject-confirm-box".to_owned())
                    .flex()
                    .flex_col()
                    .gap(px(s.sm))
                    .p(px(s.md))
                    .rounded(px(RADIUS_MD))
                    .bg(Hsla::from(st.tokens.semantic.warning_bg))
                    .border_1()
                    .border_color(st.warning)
                    .child(
                        div()
                            .font_weight(st.medium())
                            .text_color(st.warning)
                            .child("Confirm enabling external PTY input injection"),
                    )
                    .child(div().text_size(px(st.small())).text_color(st.text).child(
                        "Any local script or agent running as your user will be able to paste text and press Enter inside open terminals using `zt send <block-id> --enter`. In-band remote SSH sequences remain permanently blocked.",
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(s.sm))
                            .child(confirm_btn)
                            .child(cancel_btn),
                    ),
            );
        }

        card.into_any_element()
    }
}
