//! Native Markdown rendering of the safe [`MdDoc`] model — no HTML engine, no script.
//! Allowed links (http/https/mailto, re-checked with [`is_safe_url`]) open through the OS;
//! disallowed ones (`javascript:`, `data:` …) render as inert muted text; images are never
//! fetched (alt text only).
use super::code::code_block;
use super::doc::CodeDoc;
use crate::theme::{RADIUS_MD, Theme};
use gpui::{
    AnyElement, Div, FontStyle, FontWeight, HighlightStyle, InteractiveText, IntoElement, ParentElement,
    StrikethroughStyle, Styled, StyledText, UnderlineStyle, div, prelude::FluentBuilder, px,
};
use std::ops::Range;
use zenterm_file_preview::{MdBlock, MdDoc, MdSpan, is_safe_url};

/// Flattened inline content of one paragraph/heading/cell.
#[derive(Default)]
struct Inline {
    text: String,
    hl: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
}

fn merge(base: HighlightStyle, over: HighlightStyle) -> HighlightStyle {
    base.highlight(over)
}

impl Inline {
    fn push(&mut self, text: &str, style: HighlightStyle) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        if style != HighlightStyle::default() {
            self.hl.push((start..self.text.len(), style));
        }
    }

    fn spans(&mut self, spans: &[MdSpan], style: HighlightStyle, th: &Theme) {
        for s in spans {
            match s {
                MdSpan::Text(t) => self.push(t, style),
                MdSpan::Code(t) => self.push(
                    t,
                    merge(
                        style,
                        HighlightStyle {
                            color: Some(th.ansi(9)),
                            background_color: Some(th.hover),
                            ..Default::default()
                        },
                    ),
                ),
                MdSpan::Emph(v) => {
                    let st = HighlightStyle {
                        font_style: Some(FontStyle::Italic),
                        ..Default::default()
                    };
                    self.spans(v, merge(style, st), th)
                }
                MdSpan::Strong(v) => {
                    let st = HighlightStyle {
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    };
                    self.spans(v, merge(style, st), th)
                }
                MdSpan::Link { url, allowed, text } => {
                    let start = self.text.len();
                    let st = if *allowed {
                        HighlightStyle {
                            color: Some(th.link),
                            underline: Some(UnderlineStyle {
                                thickness: px(1.0),
                                color: Some(th.link.opacity(0.5)),
                                wavy: false,
                            }),
                            ..Default::default()
                        }
                    } else {
                        HighlightStyle {
                            color: Some(th.muted),
                            strikethrough: Some(StrikethroughStyle {
                                thickness: px(1.0),
                                color: Some(th.muted.opacity(0.6)),
                            }),
                            ..Default::default()
                        }
                    };
                    self.spans(text, merge(style, st), th);
                    if *allowed && is_safe_url(url) {
                        self.links.push((start..self.text.len(), url.clone()));
                    }
                }
                MdSpan::Image { alt, .. } => {
                    let label = if alt.is_empty() {
                        "image".to_string()
                    } else {
                        alt.clone()
                    };
                    self.push(
                        &format!("▣ {label}"),
                        merge(
                            style,
                            HighlightStyle {
                                color: Some(th.muted),
                                ..Default::default()
                            },
                        ),
                    )
                }
            }
        }
    }

    fn into_element(self, id: String) -> AnyElement {
        let styled = StyledText::new(self.text).with_highlights(self.hl);
        if self.links.is_empty() {
            return styled.into_any_element();
        }
        let (ranges, urls): (Vec<_>, Vec<_>) = self.links.into_iter().unzip();
        InteractiveText::new(gpui::SharedString::from(id), styled)
            .on_click(ranges, move |ix, _window, cx| {
                // Only absolute web/mail links leave the app; relative links are inert here.
                let url = &urls[ix];
                let lower = url.to_ascii_lowercase();
                if lower.starts_with("https://")
                    || lower.starts_with("http://")
                    || lower.starts_with("mailto:")
                {
                    cx.open_url(url);
                }
            })
            .into_any_element()
    }
}

fn inline(spans: &[MdSpan], th: &Theme, id: String) -> AnyElement {
    let mut i = Inline::default();
    i.spans(spans, HighlightStyle::default(), th);
    i.into_element(id)
}

/// Render a whole document as a column of blocks.
pub fn render_doc(doc: &MdDoc, th: &Theme) -> Div {
    div().flex().flex_col().gap(th.space(3)).children(
        doc.blocks
            .iter()
            .enumerate()
            .map(|(i, b)| block(b, th, format!("md-{i}"))),
    )
}

fn block(b: &MdBlock, th: &Theme, id: String) -> AnyElement {
    match b {
        MdBlock::Heading { level, text } => {
            let (size, color) = match level {
                1 => (22.0, th.text),
                2 => (18.0, th.text),
                3 => (15.0, th.text),
                _ => (13.0, th.text_secondary),
            };
            let d = div()
                .text_size(px(size))
                .line_height(px(size * 1.35))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(inline(text, th, id));
            if *level <= 2 {
                d.pt(th.space(1))
                    .pb(th.space(2))
                    .border_b_1()
                    .border_color(th.hairline)
                    .into_any_element()
            } else {
                d.pt(th.space(1)).into_any_element()
            }
        }
        MdBlock::Paragraph(spans) => div()
            .line_height(px(20.0))
            .text_color(th.text)
            .child(inline(spans, th, id))
            .into_any_element(),
        MdBlock::Code { lang, text } => {
            let lang = lang.clone().unwrap_or_else(|| "text".into());
            let doc = CodeDoc::new(&lang, text.trim_end_matches('\n'));
            code_block(&doc, th).into_any_element()
        }
        MdBlock::List { ordered, items } => div()
            .flex()
            .flex_col()
            .gap(th.space(1))
            .children(items.iter().enumerate().map(|(n, item)| {
                let marker = if *ordered {
                    format!("{}.", n + 1)
                } else {
                    "•".into()
                };
                div()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .flex_none()
                            .w(px(20.0))
                            .text_color(th.muted)
                            .font(th.ui_tabular(FontWeight::NORMAL))
                            .line_height(px(20.0))
                            .child(marker),
                    )
                    .child(
                        div().flex_1().flex().flex_col().gap(th.space(1)).children(
                            item.iter()
                                .enumerate()
                                .map(|(k, b)| block(b, th, format!("{id}-{n}-{k}"))),
                        ),
                    )
            }))
            .into_any_element(),
        MdBlock::Quote(blocks) => div()
            .flex()
            .flex_row()
            .child(
                div()
                    .flex_none()
                    .w(px(3.0))
                    .rounded(px(1.5))
                    .bg(th.hairline_strong),
            )
            .child(
                div()
                    .flex_1()
                    .pl(th.space(3))
                    .text_color(th.text_secondary)
                    .flex()
                    .flex_col()
                    .gap(th.space(2))
                    .children(
                        blocks
                            .iter()
                            .enumerate()
                            .map(|(k, b)| block(b, th, format!("{id}-q{k}"))),
                    ),
            )
            .into_any_element(),
        MdBlock::Table { head, rows } => {
            let cell = |spans: &[MdSpan], header: bool, cid: String| {
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .px(th.space(3))
                    .py(th.space(1) + px(2.0))
                    .when(header, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(inline(spans, th, cid))
            };
            div()
                .flex()
                .flex_col()
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(th.hairline_strong)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .bg(th.strip)
                        .font_weight(FontWeight::SEMIBOLD)
                        .children(
                            head.iter()
                                .enumerate()
                                .map(|(c, h)| cell(h, true, format!("{id}-h{c}"))),
                        ),
                )
                .children(rows.iter().enumerate().map(|(r, row)| {
                    div()
                        .flex()
                        .flex_row()
                        .border_t_1()
                        .border_color(th.hairline)
                        .children(
                            row.iter()
                                .enumerate()
                                .map(|(c, v)| cell(v, false, format!("{id}-{r}-{c}"))),
                        )
                }))
                .into_any_element()
        }
        MdBlock::Rule => div()
            .h(px(1.0))
            .my(th.space(2))
            .bg(th.hairline_strong)
            .into_any_element(),
    }
}
