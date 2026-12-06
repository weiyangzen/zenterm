//! The About section: mark, version + git hash, licence, contacts and `Open settings.toml`.

use super::SettingsView;
use super::icons::{Glyph, glyph, logo};
use super::style::Style;
use crate::about::{Contact, LICENSE};
use crate::links::open_https;
use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};

const CAPTION_W: f32 = 96.0;
const LOGO: f32 = 52.0;

impl SettingsView {
    pub(super) fn render_about(&mut self, st: &Style, cx: &mut Context<Self>) -> AnyElement {
        let s = st.sp();
        let info = self.opts.about.clone();
        let identity = div()
            .flex()
            .items_center()
            .gap(px(s.lg))
            .child(logo(LOGO, st.window_bg, st.hairline_strong, st.accent))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(s.xs))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(s.sm))
                            .child(
                                div()
                                    .text_size(px(st.ui() + s.xxs))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("Zenterm {}", info.version)),
                            )
                            .child(
                                div()
                                    .font_family(st.mono())
                                    .text_size(px(st.small()))
                                    .text_color(st.muted)
                                    .child(format!("({})", info.git_hash)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(s.sm))
                            .text_size(px(st.small()))
                            .text_color(st.text_secondary)
                            .child(st.chip(LICENSE, false))
                            .child("A clean-room, pure-Rust terminal."),
                    )
                    .when_some(info.author.clone(), |d, a| {
                        d.child(
                            div()
                                .text_size(px(st.small()))
                                .text_color(st.muted)
                                .child(format!("Made by {a}")),
                        )
                    }),
            );
        let contacts: Vec<Div> = info
            .contacts
            .iter()
            .enumerate()
            .map(|(i, c)| self.contact_row(st, i, c, cx))
            .collect();
        let open_file = st
            .button("open-settings-toml", "Open settings.toml", true)
            .child(glyph(Glyph::Document, s.md, st.text_secondary))
            .flex_row_reverse()
            .on_click(cx.listener(|this, _, window, cx| this.open_settings_file(window, cx)));
        st.card()
            .child(div().font_weight(st.medium()).child("About"))
            .child(identity)
            .child(rule(st))
            .child(div().flex().flex_col().children(contacts))
            .child(rule(st))
            .child(
                div().flex().items_center().gap(px(s.md)).child(open_file).child(
                    div()
                        .text_size(px(st.small()))
                        .text_color(st.muted)
                        .child("Theme, fonts and widgets are configured there."),
                ),
            )
            .into_any_element()
    }

    fn contact_row(&self, st: &Style, i: usize, c: &Contact, cx: &mut Context<Self>) -> Div {
        let s = st.sp();
        let value: AnyElement = match (&c.url, &c.copy_text) {
            (Some(url), _) => {
                let url = url.clone();
                st.hover_bg(
                    div()
                        .id(("contact-link", i))
                        .flex()
                        .items_center()
                        .gap(px(s.xs))
                        .px(px(s.xs))
                        .mx(px(-s.xs))
                        .rounded(px(s.xs))
                        .cursor_pointer()
                        .text_color(st.link)
                        .child(c.label.clone())
                        .child(glyph(Glyph::ArrowOut, s.md, st.link)),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    open_https(&url, cx);
                }))
                .into_any_element()
            }
            (None, Some(text)) => {
                let (kind, text) = (c.kind, text.clone());
                let copied = self.copied == Some(kind);
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .child(div().font_family(st.mono()).child(c.label.clone()))
                    .child(
                        st.button(("copy", i), if copied { "Copied" } else { "Copy" }, true)
                            .child(glyph(
                                if copied { Glyph::Check } else { Glyph::Copy },
                                s.md,
                                if copied { st.success } else { st.text_secondary },
                            ))
                            .flex_row_reverse()
                            .on_click(cx.listener(move |this, _, _, cx| this.copy(kind, text.clone(), cx))),
                    )
                    .into_any_element()
            }
            (None, None) => div().child(c.label.clone()).into_any_element(),
        };
        div()
            .flex()
            .items_center()
            .min_h(px(s.xl + s.xs))
            .text_size(px(st.small()))
            .child(
                div()
                    .w(px(CAPTION_W))
                    .flex_none()
                    .text_color(st.muted)
                    .child(c.kind.caption()),
            )
            .child(value)
    }
}

fn rule(st: &Style) -> Div {
    div().h(px(1.0)).w_full().bg(st.hairline)
}
