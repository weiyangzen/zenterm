//! Line-numbered, highlighted code rendering (one row per line, so the pane can
//! virtualize with `uniform_list` and only shape the lines on screen).
use super::doc::CodeDoc;
use crate::theme::{RADIUS_MD, Theme};
use gpui::{Div, IntoElement, ParentElement, Pixels, Styled, StyledText, div, px};

/// Width of the line-number gutter for `lines` lines (digits × advance + padding).
pub fn gutter_width(lines: usize, char_w: Pixels) -> Pixels {
    let digits = lines.max(1).to_string().len().max(3) as f32;
    char_w * digits + px(24.0)
}

/// Highlighted text of line `i` (no gutter).
pub fn line_text(doc: &CodeDoc, i: usize, th: &Theme) -> StyledText {
    let text = doc.line(i).to_string();
    let spans = doc.spans.get(i).map(Vec::as_slice).unwrap_or(&[]);
    let hl: Vec<_> = spans
        .iter()
        .filter(|(r, _)| r.end <= text.len())
        .map(|(r, k)| (r.clone(), th.syntax(*k)))
        .collect();
    StyledText::new(text).with_highlights(hl)
}

/// One gutter + text row. `current` brightens the line number (cursor line).
pub fn code_row(doc: &CodeDoc, i: usize, th: &Theme, gutter: Pixels, current: bool) -> Div {
    div()
        .flex()
        .flex_row()
        .h(th.mono_line())
        .items_center()
        .whitespace_nowrap()
        .child(
            div()
                .flex_none()
                .w(gutter)
                .pr(th.space(4))
                .text_right()
                .text_color(if current {
                    th.text_secondary
                } else {
                    th.muted.opacity(0.8)
                })
                .child((i + 1).to_string()),
        )
        .child(div().flex_1().child(line_text(doc, i, th)))
}

/// A static code block (Markdown fences): elevated surface, no gutter, language tag.
pub fn code_block(doc: &CodeDoc, th: &Theme) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .p(th.space(3))
        .rounded(px(RADIUS_MD))
        .bg(th.strip)
        .border_1()
        .border_color(th.hairline)
        .font(th.mono_font())
        .text_size(px(th.tokens.typography.mono_size - 1.0))
        .text_color(th.text)
        .child(
            div()
                .absolute()
                .top(th.space(2))
                .right(th.space(3))
                .text_size(th.small_size())
                .text_color(th.muted)
                .font(th.ui_font(gpui::FontWeight::NORMAL))
                .child(doc.lang.clone()),
        )
        .children((0..doc.lines.len()).map(|i| {
            div()
                .h(th.mono_line())
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(line_text(doc, i, th))
                .into_any_element()
        }))
}
