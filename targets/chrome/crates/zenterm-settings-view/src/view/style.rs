//! Token → GPUI colours and the small primitives the page is built from. Every colour comes
//! from [`DesignTokens`]; the only constants are canon radii and opacity steps.

use gpui::{
    AnyView, App, AppContext, Context, Div, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, px,
};
use zenterm_view_api::{DesignTokens, Rgba, ThemeMode};

/// Canon §9 radii.
pub(crate) const RADIUS_SM: f32 = 4.0;
pub(crate) const RADIUS_MD: f32 = 6.0;
pub(crate) const RADIUS_LG: f32 = 10.0;
/// Accent tint behind the selected segment and focused fields (canon §7 pill band).
const ACCENT_TINT: f32 = 0.14;

fn c(rgba: Rgba) -> Hsla {
    rgba.into()
}

/// Resolved colours for one token set.
#[derive(Clone, Debug)]
pub(crate) struct Style {
    pub tokens: DesignTokens,
    pub window_bg: Hsla,
    pub canvas: Hsla,
    pub card: Hsla,
    pub field: Hsla,
    pub hover: Hsla,
    pub elevated: Hsla,
    pub hairline: Hsla,
    pub hairline_strong: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub accent_tint: Hsla,
    pub link: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    pub error_bg: Hsla,
    /// Hover highlights and tooltips (off for golden renders).
    pub pointer: bool,
}

impl Style {
    pub fn new(tokens: DesignTokens, pointer: bool) -> Self {
        let t = &tokens;
        let dark = t.mode == ThemeMode::Dark;
        Self {
            window_bg: c(t.surface.window_bg),
            canvas: c(t.surface.canvas),
            // Cards climb one luminance step above the canvas (canon §1.3: depth by steps).
            card: c(if dark {
                t.surface.pane_header
            } else {
                t.surface.canvas
            }),
            field: c(if dark {
                t.surface.canvas
            } else {
                t.surface.l2_strip
            }),
            hover: c(t.surface.hover),
            elevated: c(t.surface.elevated),
            hairline: c(t.hairline),
            hairline_strong: c(t.hairline_strong),
            text: c(t.text.primary),
            text_secondary: c(t.text.secondary),
            muted: c(t.text.muted),
            accent: c(t.focus_ring),
            accent_tint: c(t.focus_ring.alpha(ACCENT_TINT)),
            link: c(t.text.link),
            success: c(t.semantic.success),
            warning: c(t.semantic.warning),
            error: c(t.semantic.error),
            error_bg: c(t.semantic.error_bg),
            pointer,
            tokens,
        }
    }

    pub fn sp(&self) -> &zenterm_view_api::tokens::Spacing {
        &self.tokens.spacing
    }

    pub fn ui(&self) -> f32 {
        self.tokens.typography.ui_size
    }

    pub fn small(&self) -> f32 {
        self.tokens.typography.ui_size_small
    }

    pub fn mono(&self) -> SharedString {
        self.tokens.typography.mono_family.clone().into()
    }

    pub fn medium(&self) -> FontWeight {
        FontWeight(self.tokens.typography.ui_weight_active as f32)
    }

    /// Hover background (skipped without pointer effects).
    pub fn hover_bg(&self, d: Stateful<Div>) -> Stateful<Div> {
        if self.pointer {
            let h = self.hover;
            d.hover(move |s| s.bg(h))
        } else {
            d
        }
    }

    /// A themed tooltip (skipped without pointer effects).
    pub fn tip(&self, d: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
        if !self.pointer {
            return d;
        }
        let (text, style) = (text.into(), self.clone());
        d.tooltip(move |_, cx: &mut App| -> AnyView {
            let (text, style) = (text.clone(), style.clone());
            cx.new(|_| Tip { text, style }).into()
        })
    }

    /// A card: rounded, hairline-bordered surface one step above the canvas.
    pub fn card(&self) -> Div {
        let s = self.sp();
        div()
            .flex()
            .flex_col()
            .gap(px(s.md))
            .p(px(s.lg + s.xs))
            .rounded(px(RADIUS_LG))
            .bg(self.card)
            .border_1()
            .border_color(self.hairline)
    }

    /// A 24 px bordered text button.
    pub fn button(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
    ) -> Stateful<Div> {
        let s = self.sp();
        let b = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(s.xs + s.xxs))
            .h(px(s.lg + s.sm))
            .px(px(s.sm + s.xs))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(self.hairline_strong)
            .bg(self.field)
            .text_size(px(self.small()))
            .font_weight(self.medium())
            .whitespace_nowrap()
            .child(label.into());
        if enabled {
            self.hover_bg(b.text_color(self.text).cursor_pointer())
        } else {
            b.text_color(self.muted.opacity(0.6))
        }
    }

    /// A 24 px square icon button.
    pub fn icon_button(
        &self,
        id: impl Into<ElementId>,
        child: impl IntoElement,
        enabled: bool,
    ) -> Stateful<Div> {
        let s = self.sp();
        let b = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(s.lg + s.sm))
            .rounded(px(RADIUS_MD))
            .child(child);
        if enabled {
            self.hover_bg(b.cursor_pointer())
        } else {
            b.opacity(0.45)
        }
    }

    /// A small uppercase layer chip (`GLOBAL`, `TAB`, `PAGE`).
    pub fn chip(&self, text: &'static str, strong: bool) -> Div {
        let s = self.sp();
        div()
            .flex_none()
            .h(px(s.md + s.xs))
            .px(px(s.xs + s.xxs))
            .flex()
            .items_center()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if strong {
                self.accent.opacity(0.5)
            } else {
                self.hairline_strong
            })
            .bg(if strong { self.accent_tint } else { self.field })
            .font_family(self.mono())
            .text_size(px(self.small()))
            .text_color(if strong { self.text } else { self.text_secondary })
            .child(text)
    }
}

/// Tooltip bubble.
pub(crate) struct Tip {
    text: SharedString,
    style: Style,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let st = &self.style;
        let s = st.sp();
        div()
            .max_w(px(360.0))
            .px(px(s.sm))
            .py(px(s.xs))
            .rounded(px(RADIUS_SM))
            .bg(st.elevated)
            .border_1()
            .border_color(st.hairline_strong)
            .shadow_md()
            .font_family(st.tokens.typography.ui_family.clone())
            .text_size(px(st.small()))
            .text_color(st.text)
            .child(self.text.clone())
    }
}
