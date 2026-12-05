//! Token → GPUI bridge for the pane. Every colour, size and radius comes from
//! [`DesignTokens`] (canon `zenterm_visual_craft_tokens.md`); the only literals are the canon's
//! optical radii and the pane's 4 px-grid insets.
use std::sync::Arc;

use gpui::{Font, FontFeatures, FontStyle, FontWeight, Hsla, Pixels, SharedString, px};
use zenterm_view_api::{DesignTokens, Rgba, ThemeMode};

/// Canon §9 `radius.sm` (pills, chips).
pub const RADIUS_SM: f32 = 4.0;
/// Canon §9 `radius.md` (tabs, panes, preview boxes).
pub const RADIUS_MD: f32 = 6.0;
/// Canon §9 `radius.lg` (sheets, popovers, toasts).
pub const RADIUS_LG: f32 = 10.0;
/// Canon §11: the prompt tick sits flush left in a 6 px gutter.
pub const GUTTER: f32 = 6.0;
/// Pane inset before the gutter (`space.1`).
pub const INSET: f32 = 4.0;
/// Text starts at `INSET + GUTTER + 6` = 16 px (`space.4`).
pub const TEXT_LEFT: f32 = 16.0;
/// Top / right / bottom text insets (`space.2`, `space.3`, `space.2`).
pub const TEXT_TOP: f32 = 8.0;
pub const TEXT_RIGHT: f32 = 12.0;
pub const TEXT_BOTTOM: f32 = 8.0;

/// GPUI colour from a token.
pub fn c(rgba: Rgba) -> Hsla {
    rgba.into()
}

fn tnum() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// Resolved colours and fonts for one token set (cheap to clone).
#[derive(Clone, Debug)]
pub struct Theme {
    pub tokens: Arc<DesignTokens>,
    pub dark: bool,
    pub canvas: Hsla,
    pub header: Hsla,
    pub elevated: Hsla,
    pub hover: Hsla,
    pub hairline: Hsla,
    pub hairline_strong: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub link: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    pub warning_bg: Hsla,
    pub error_bg: Hsla,
    pub success_bg: Hsla,
    /// Pill text on a warning pill (full-strength in Dark, `text.primary` in Light; canon §7).
    pub on_warning: Hsla,
    pub selection: Hsla,
    pub cursor: Hsla,
    pub match_bg: Hsla,
    pub match_current: Hsla,
    pub shadow: Hsla,
    pub reduce_motion: bool,
    pub mono: SharedString,
    pub ui: SharedString,
}

impl Theme {
    /// Resolve `tokens`; `reduce_motion` overrides the token when `Some`.
    pub fn new(tokens: DesignTokens, reduce_motion: Option<bool>) -> Self {
        let t = &tokens;
        let dark = t.mode == ThemeMode::Dark;
        Self {
            dark,
            canvas: c(t.terminal.background),
            header: c(t.surface.pane_header),
            elevated: c(t.surface.elevated),
            hover: c(t.surface.hover),
            hairline: c(t.hairline),
            hairline_strong: c(t.hairline_strong),
            text: c(t.text.primary),
            text_secondary: c(t.text.secondary),
            muted: c(t.text.muted),
            accent: c(t.focus_ring),
            on_accent: c(t.text.on_accent),
            link: c(t.text.link),
            success: c(t.semantic.success),
            warning: c(t.semantic.warning),
            error: c(t.semantic.error),
            warning_bg: c(t.semantic.warning_bg),
            error_bg: c(t.semantic.error_bg),
            success_bg: c(t.semantic.success_bg),
            on_warning: c(if dark { t.semantic.warning } else { t.text.primary }),
            selection: c(t.terminal.selection),
            cursor: c(t.terminal.cursor),
            match_bg: c(t.semantic.warning.alpha(if dark { 0.24 } else { 0.20 })),
            match_current: c(t.semantic.warning.alpha(if dark { 0.55 } else { 0.42 })),
            shadow: c(t.surface.scrim.alpha(if dark { 0.5 } else { 0.18 })),
            reduce_motion: reduce_motion.unwrap_or(t.motion.reduce_motion),
            mono: t.typography.mono_family.clone().into(),
            ui: t.typography.ui_family.clone().into(),
            tokens: Arc::new(tokens),
        }
    }

    /// Terminal font (`font.mono.family`).
    pub fn mono_font(&self, bold: bool, italic: bool) -> Font {
        Font {
            family: self.mono.clone(),
            features: FontFeatures::default(),
            fallbacks: None,
            weight: if bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            },
            style: if italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
        }
    }

    /// UI font with `tabular-nums` (canon §8: every changing number).
    pub fn ui_tnum(&self) -> Font {
        Font {
            family: self.ui.clone(),
            features: tnum(),
            fallbacks: None,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        }
    }

    /// Monospace font with `tabular-nums`.
    pub fn mono_tnum(&self) -> Font {
        Font {
            features: tnum(),
            ..self.mono_font(false, false)
        }
    }

    /// `font.mono.size`.
    pub fn mono_size(&self) -> Pixels {
        px(self.tokens.typography.mono_size)
    }

    /// Cell height: `mono_size × 1.2`, rounded to whole pixels (canon: ≈ 16 px).
    pub fn line_height(&self) -> Pixels {
        let t = &self.tokens.typography;
        px((t.mono_size * t.mono_line_height).round())
    }

    /// `font.ui.size.small` (12 px).
    pub fn small(&self) -> Pixels {
        px(self.tokens.typography.ui_size_small)
    }

    /// `font.ui.size.base` (13 px).
    pub fn base(&self) -> Pixels {
        px(self.tokens.typography.ui_size)
    }

    /// Pane header height (24 px).
    pub fn header_height(&self) -> Pixels {
        px(self.tokens.geometry.pane_header_height)
    }

    /// Prompt tick width (2 px).
    pub fn tick_width(&self) -> Pixels {
        px(self.tokens.geometry.gutter_tick_width)
    }

    /// Motion duration honouring Reduce Motion.
    pub fn motion_ms(&self, ms: u32) -> u32 {
        if self.reduce_motion { 0 } else { ms }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_follow_tokens() {
        let t = Theme::new(DesignTokens::dark(), Some(true));
        assert_eq!(t.line_height(), px(16.0));
        assert_eq!(t.tick_width(), px(2.0));
        assert_eq!(t.motion_ms(120), 0);
        assert!(t.dark);
        assert_eq!(TEXT_LEFT, INSET + GUTTER + 6.0);
        let l = Theme::new(DesignTokens::light(), None);
        assert!(!l.dark && !l.reduce_motion);
        assert_eq!(l.on_warning, c(DesignTokens::light().text.primary));
    }
}
