//! Small shared UI primitives (buttons, pills, tooltips) styled from [`Theme`].
use crate::theme::{RADIUS_SM, Theme};
use gpui::{
    AnyView, App, AppContext, Bounds, Context, Div, ElementId, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Pixels, Render, SharedString, Stateful, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, Window, canvas, div, fill, point, px, size,
};

/// Tooltip bubble view.
pub struct Tip {
    text: SharedString,
    theme: Theme,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let th = &self.theme;
        div()
            .max_w(px(360.0))
            .px(th.space(2))
            .py(th.space(1))
            .rounded(px(RADIUS_SM))
            .bg(th.elevated)
            .border_1()
            .border_color(th.hairline_strong)
            .shadow_md()
            .font(th.ui_font(FontWeight::NORMAL))
            .text_size(th.small_size())
            .text_color(th.text)
            .child(self.text.clone())
    }
}

/// A tooltip builder for `.tooltip(...)`.
pub fn tooltip(
    text: impl Into<SharedString>,
    theme: &Theme,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (text, theme) = (text.into(), theme.clone());
    move |_, cx| {
        let (text, theme) = (text.clone(), theme.clone());
        cx.new(|_| Tip { text, theme }).into()
    }
}

/// Pointer-driven decoration (hover highlight, tooltip). Both are skipped when
/// [`Theme::pointer_effects`] is off (golden renders), so the mouse position can never
/// change a captured frame.
pub trait PointerFx: Sized {
    /// Highlight with `surface.hover` while the pointer is over the element.
    fn hover_bg(self, th: &Theme) -> Self;
    /// Attach a themed tooltip.
    fn tip(self, text: impl Into<SharedString>, th: &Theme) -> Self;
}

impl PointerFx for Stateful<Div> {
    fn hover_bg(self, th: &Theme) -> Self {
        if !th.pointer_effects {
            return self;
        }
        let hover = th.hover;
        self.hover(move |s| s.bg(hover))
    }

    fn tip(self, text: impl Into<SharedString>, th: &Theme) -> Self {
        if !th.pointer_effects {
            return self;
        }
        self.tooltip(tooltip(text, th))
    }
}

/// A 20 px text button. Disabled buttons are muted and inert (no hover, no click).
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    th: &Theme,
    enabled: bool,
) -> Stateful<Div> {
    let b = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(th.space(1))
        .h(px(20.0))
        .px(th.space(2))
        .rounded(px(RADIUS_SM))
        .text_size(th.small_size())
        .font(th.ui_font(FontWeight::MEDIUM))
        .whitespace_nowrap()
        .child(label.into());
    if enabled {
        b.text_color(th.text_secondary).cursor_pointer().hover_bg(th)
    } else {
        b.text_color(th.muted.opacity(0.7))
    }
}

/// A 20 px square icon button (`↻`, `←`, …).
pub fn icon_button(
    id: impl Into<ElementId>,
    glyph: impl IntoElement,
    th: &Theme,
    enabled: bool,
) -> Stateful<Div> {
    let b = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(RADIUS_SM))
        .text_size(th.ui_size())
        .child(glyph);
    if enabled {
        b.text_color(th.text_secondary).cursor_pointer().hover_bg(th)
    } else {
        b.text_color(th.muted.opacity(0.5))
    }
}

/// A round dot of `size` px.
pub fn dot(size: f32, color: gpui::Hsla) -> Div {
    div().flex_none().size(px(size)).rounded_full().bg(color)
}

/// Hairline-bordered key cap (`⌘S`, `/`, `esc`).
pub fn keycap(text: &'static str, th: &Theme) -> Div {
    div()
        .flex_none()
        .px(th.space(1))
        .h(px(16.0))
        .flex()
        .items_center()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(th.hairline_strong)
        .text_size(px(th.tokens.typography.ui_size_small - 1.0))
        .text_color(th.muted)
        .child(text)
}

/// Static overlay scrollbar thumb for a `uniform_list` of `items` rows of `item_h`
/// (painted after the list's prepaint, so it reflects this frame's offset; no animation).
pub fn scrollbar(
    handle: UniformListScrollHandle,
    items: usize,
    item_h: Pixels,
    color: Hsla,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, (), window, _| {
            let off = -handle.0.borrow().base_handle.offset().y;
            let content = item_h * items as f32;
            let view = b.size.height;
            if content <= view {
                return;
            }
            let thumb = (view * (view / content)).max(px(28.0));
            let frac = (off / (content - view)).clamp(0.0, 1.0);
            let y = b.top() + (view - thumb) * frac;
            let r = Bounds::new(point(b.right() - px(8.0), y), size(px(6.0), thumb));
            window.paint_quad(fill(r, color).corner_radii(px(3.0)));
        },
    )
    .absolute()
    .top_0()
    .right_0()
    .w(px(10.0))
    .h_full()
}
