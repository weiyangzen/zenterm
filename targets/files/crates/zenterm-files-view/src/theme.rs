//! Token → GPUI bridge. Every colour, size and radius the views paint comes from
//! [`DesignTokens`] (canon `zenterm_visual_craft_tokens.md`); nothing is hard-coded here
//! except the canon's optical radii (`radius.sm = 4`, `radius.md = 6`, `radius.lg = 10`).
use gpui::{Font, FontFeatures, FontStyle, FontWeight, HighlightStyle, Hsla, Pixels, SharedString, px};
use std::sync::Arc;
use zenterm_file_preview::HighlightKind;
use zenterm_view_api::{DesignTokens, Rgba, ThemeMode};

/// Canon §9 radii.
pub const RADIUS_SM: f32 = 4.0;
/// Canon §9 radii (tabs, panes, code blocks).
pub const RADIUS_MD: f32 = 6.0;
/// Canon §9 radii (sheets, popovers).
pub const RADIUS_LG: f32 = 10.0;

/// Resolved GPUI colours and fonts for one token set. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Theme {
    /// The source tokens.
    pub tokens: Arc<DesignTokens>,
    pub canvas: Hsla,
    pub window_bg: Hsla,
    pub header: Hsla,
    pub strip: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub elevated: Hsla,
    pub scrim: Hsla,
    pub hairline: Hsla,
    pub hairline_strong: Hsla,
    pub focus: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub muted: Hsla,
    pub on_accent: Hsla,
    pub link: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    pub info: Hsla,
    pub success_bg: Hsla,
    pub warning_bg: Hsla,
    pub error_bg: Hsla,
    /// Selection tint for the focused row (accent at low alpha).
    pub accent_bg: Hsla,
    /// Pill text: full-strength semantic colour in Dark, `text.primary` in Light (canon §7).
    pub pill_on_success: Hsla,
    pub pill_on_warning: Hsla,
    /// Hover highlights and tooltips. Off for golden renders ([`Theme::without_pointer_effects`]).
    pub pointer_effects: bool,
    ui_family: SharedString,
    mono_family: SharedString,
}

fn c(rgba: Rgba) -> Hsla {
    rgba.into()
}

impl Theme {
    /// Resolve `tokens`.
    pub fn new(tokens: DesignTokens) -> Self {
        let t = &tokens;
        let dark = t.mode == ThemeMode::Dark;
        Self {
            canvas: c(t.surface.canvas),
            window_bg: c(t.surface.window_bg),
            header: c(t.surface.pane_header),
            strip: c(t.surface.l2_strip),
            hover: c(t.surface.hover),
            selected: c(t.surface.selected),
            elevated: c(t.surface.elevated),
            scrim: c(t.surface.scrim),
            hairline: c(t.hairline),
            hairline_strong: c(t.hairline_strong),
            focus: c(t.focus_ring),
            text: c(t.text.primary),
            text_secondary: c(t.text.secondary),
            muted: c(t.text.muted),
            on_accent: c(t.text.on_accent),
            link: c(t.text.link),
            success: c(t.semantic.success),
            warning: c(t.semantic.warning),
            error: c(t.semantic.error),
            info: c(t.semantic.info),
            success_bg: c(t.semantic.success_bg),
            warning_bg: c(t.semantic.warning_bg),
            error_bg: c(t.semantic.error_bg),
            accent_bg: c(t.focus_ring.alpha(if dark { 0.20 } else { 0.14 })),
            pill_on_success: c(if dark { t.semantic.success } else { t.text.primary }),
            pill_on_warning: c(if dark { t.semantic.warning } else { t.text.primary }),
            ui_family: t.typography.ui_family.clone().into(),
            mono_family: t.typography.mono_family.clone().into(),
            pointer_effects: true,
            tokens: Arc::new(tokens),
        }
    }

    /// The same theme with hover highlights and tooltips disabled: rendering then depends
    /// only on state, never on the mouse position (deterministic golden captures).
    pub fn without_pointer_effects(mut self) -> Self {
        self.pointer_effects = false;
        self
    }

    /// `font.ui.size.base` (13 px).
    pub fn ui_size(&self) -> Pixels {
        px(self.tokens.typography.ui_size)
    }
    /// `font.ui.size.small` (12 px).
    pub fn small_size(&self) -> Pixels {
        px(self.tokens.typography.ui_size_small)
    }
    /// `font.mono.size` (13 px).
    pub fn mono_size(&self) -> Pixels {
        px(self.tokens.typography.mono_size)
    }
    /// Monospace line height (`mono_size * mono_line_height`, rounded to whole pixels).
    pub fn mono_line(&self) -> Pixels {
        let t = &self.tokens.typography;
        px((t.mono_size * t.mono_line_height).round() + 2.0)
    }
    /// Files table row height (22 px).
    pub fn row_height(&self) -> Pixels {
        px(self.tokens.geometry.files_row_height)
    }
    /// Spacing step `n` of the 4 px grid (`space.n`).
    pub fn space(&self, n: u8) -> Pixels {
        px(self.tokens.spacing.xs * f32::from(n))
    }
    /// Hairline width.
    pub fn hairline_w(&self) -> Pixels {
        px(self.tokens.geometry.hairline)
    }

    /// UI font with the given weight.
    pub fn ui_font(&self, weight: FontWeight) -> Font {
        Font {
            family: self.ui_family.clone(),
            features: FontFeatures::default(),
            fallbacks: None,
            weight,
            style: FontStyle::Normal,
        }
    }
    /// UI font with `tabular-nums` (`tnum`) on — mandatory for sizes/timestamps (canon §8).
    pub fn ui_tabular(&self, weight: FontWeight) -> Font {
        Font {
            features: tabular(),
            ..self.ui_font(weight)
        }
    }
    /// Monospace font (`tnum` on so gutters never jitter).
    pub fn mono_font(&self) -> Font {
        Font {
            family: self.mono_family.clone(),
            features: tabular(),
            fallbacks: None,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        }
    }

    /// Syntax colour for a highlight class, drawn from the terminal palette so code
    /// preview and terminal output stay in one colour system.
    pub fn syntax(&self, kind: HighlightKind) -> HighlightStyle {
        let a = &self.tokens.terminal.ansi;
        let (rgba, italic) = match kind {
            HighlightKind::Keyword | HighlightKind::Label => (a[5], false),
            HighlightKind::Function => (a[4], false),
            HighlightKind::Macro | HighlightKind::Escape => (a[6], false),
            HighlightKind::Type | HighlightKind::Constructor | HighlightKind::Attribute => (a[3], false),
            HighlightKind::Constant | HighlightKind::Number => (a[11], false),
            HighlightKind::String => (a[2], false),
            HighlightKind::Comment => (self.tokens.text.muted, true),
            HighlightKind::VariableBuiltin => (a[1], true),
            HighlightKind::Property | HighlightKind::Tag => (a[9], false),
            HighlightKind::Module => (a[14], false),
            HighlightKind::Markup => (a[12], false),
            HighlightKind::Operator | HighlightKind::Punctuation => (self.tokens.text.secondary, false),
            HighlightKind::Variable | HighlightKind::Embedded => (self.tokens.text.primary, false),
        };
        HighlightStyle {
            color: Some(c(rgba)),
            font_style: italic.then_some(FontStyle::Italic),
            ..Default::default()
        }
    }

    /// Terminal palette entry `i` (0–15) as GPUI colour.
    pub fn ansi(&self, i: usize) -> Hsla {
        c(self.tokens.terminal.ansi[i % 16])
    }
}

fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_reads_tokens_for_both_modes() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let t = DesignTokens::for_mode(mode);
            let th = Theme::new(t.clone());
            assert_eq!(th.canvas, Hsla::from(t.surface.canvas));
            assert_eq!(th.row_height(), px(22.0));
            assert_eq!(th.space(2), px(8.0));
            assert!(th.ui_tabular(FontWeight::NORMAL).features.tag_value_list()[0].0 == "tnum");
            assert!(th.syntax(HighlightKind::Comment).font_style.is_some());
        }
    }
}
