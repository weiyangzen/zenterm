//! Token → GPUI bridge for the pane. Every colour, size and radius comes from
//! [`DesignTokens`] (canon `zenterm_visual_craft_tokens.md`); the only literals are the canon's
//! optical radii and the pane's 4 px-grid insets.
use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{
    Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Hsla, Pixels, SharedString, TextSystem, px,
};
use zenterm_view_api::{DesignTokens, Rgba, ThemeMode};

use crate::fonts::resolve_mono_font;
use crate::keys::Zoom;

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

/// Block spec meta key holding the pane's zoomed font size in points (`⌘=`/`⌘-`/`⌘0`).
pub const META_FONT_SIZE: &str = "term:fontsize";
/// Smallest pane font size (pt).
pub const FONT_SIZE_MIN: f32 = 8.0;
/// Largest pane font size (pt).
pub const FONT_SIZE_MAX: f32 = 32.0;

/// The pane font size persisted in `meta` ([`META_FONT_SIZE`]), clamped to
/// [`FONT_SIZE_MIN`]..=[`FONT_SIZE_MAX`]; `None` when absent or not a finite number.
pub fn font_size_from_meta(meta: &BTreeMap<String, serde_json::Value>) -> Option<f32> {
    let v = meta.get(META_FONT_SIZE)?;
    let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())? as f32;
    n.is_finite().then(|| n.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX))
}

/// Write (`Some`) or clear (`None`: the theme size) the pane font size in `meta`.
pub fn set_font_size_meta(meta: &mut BTreeMap<String, serde_json::Value>, size: Option<f32>) {
    match size {
        Some(s) => {
            meta.insert(META_FONT_SIZE.to_owned(), serde_json::json!(s));
        }
        None => {
            meta.remove(META_FONT_SIZE);
        }
    }
}

/// The font size after a zoom step from `current`: 1 pt steps clamped to
/// [`FONT_SIZE_MIN`]..=[`FONT_SIZE_MAX`]; `Reset` returns `None` (the theme size).
pub fn zoom_font_size(current: f32, z: Zoom) -> Option<f32> {
    let step = match z {
        Zoom::In => 1.0,
        Zoom::Out => -1.0,
        Zoom::Reset => return None,
    };
    Some((current + step).clamp(FONT_SIZE_MIN, FONT_SIZE_MAX))
}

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
    pub mono_fallbacks: Option<FontFallbacks>,
    pub(crate) fonts_resolved: bool,
    pub ui: SharedString,
    /// Per-pane font size override (pt); `None` follows `font.mono.size`.
    pub font_size: Option<f32>,
}

impl Theme {
    /// Resolve `tokens`; `reduce_motion` overrides the token when `Some`.
    pub fn new(tokens: DesignTokens, reduce_motion: Option<bool>) -> Self {
        let t = &tokens;
        let dark = t.mode == ThemeMode::Dark;
        let mono_fallbacks = (!t.typography.mono_fallbacks.is_empty())
            .then(|| FontFallbacks::from_fonts(t.typography.mono_fallbacks.clone()));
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
            mono_fallbacks,
            fonts_resolved: false,
            ui: t.typography.ui_family.clone().into(),
            font_size: None,
            tokens: Arc::new(tokens),
        }
    }

    /// Resolve installed primary monospace family and explicit Nerd Font fallbacks once against
    /// the live [`TextSystem`].
    pub fn resolve_system_fonts(&mut self, ts: &TextSystem) {
        let resolved = resolve_mono_font(
            ts,
            &self.tokens.typography.mono_family,
            &self.tokens.typography.mono_fallbacks,
        );
        self.mono = resolved.primary.into();
        self.mono_fallbacks = resolved.fallbacks;
        self.fonts_resolved = true;
    }

    /// Terminal font (`font.mono.family`) with explicit Nerd Font / PUA cascade list.
    pub fn mono_font(&self, bold: bool, italic: bool) -> Font {
        Font {
            family: self.mono.clone(),
            features: FontFeatures::default(),
            fallbacks: self.mono_fallbacks.clone(),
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

    /// The same theme with the pane font size `size` (`None`: the token size).
    pub fn with_font_size(mut self, size: Option<f32>) -> Self {
        self.font_size = size.map(|s| s.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX));
        self
    }

    /// Terminal font size: the pane override, else `font.mono.size`.
    pub fn mono_size(&self) -> Pixels {
        px(self.font_size.unwrap_or(self.tokens.typography.mono_size))
    }

    /// Cell height: `mono_size × 1.2`, rounded to whole pixels (canon: ≈ 16 px).
    pub fn line_height(&self) -> Pixels {
        let ratio = self.tokens.typography.mono_line_height;
        px((f32::from(self.mono_size()) * ratio).round())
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

    #[test]
    fn font_zoom_steps_clamps_and_resets() {
        assert_eq!(zoom_font_size(13.0, Zoom::In), Some(14.0));
        assert_eq!(zoom_font_size(13.0, Zoom::Out), Some(12.0));
        assert_eq!(zoom_font_size(13.0, Zoom::Reset), None);
        assert_eq!(zoom_font_size(FONT_SIZE_MAX, Zoom::In), Some(FONT_SIZE_MAX));
        assert_eq!(zoom_font_size(FONT_SIZE_MIN, Zoom::Out), Some(FONT_SIZE_MIN));
        let mut size = 13.0;
        for _ in 0..40 {
            size = zoom_font_size(size, Zoom::In).expect("step");
        }
        assert_eq!(size, 32.0);
        for _ in 0..40 {
            size = zoom_font_size(size, Zoom::Out).expect("step");
        }
        assert_eq!(size, 8.0);
    }

    #[test]
    fn font_size_persists_in_spec_meta() {
        let mut meta = BTreeMap::new();
        assert_eq!(font_size_from_meta(&meta), None);
        set_font_size_meta(&mut meta, Some(15.0));
        assert_eq!(meta.get(META_FONT_SIZE), Some(&serde_json::json!(15.0)));
        assert_eq!(font_size_from_meta(&meta), Some(15.0));
        set_font_size_meta(&mut meta, None);
        assert!(!meta.contains_key(META_FONT_SIZE), "reset clears the key");
        meta.insert(META_FONT_SIZE.into(), serde_json::json!(99));
        assert_eq!(font_size_from_meta(&meta), Some(FONT_SIZE_MAX), "clamped on read");
        meta.insert(META_FONT_SIZE.into(), serde_json::json!("10"));
        assert_eq!(font_size_from_meta(&meta), Some(10.0));
        meta.insert(META_FONT_SIZE.into(), serde_json::json!("big"));
        assert_eq!(font_size_from_meta(&meta), None);
    }

    #[test]
    fn font_override_drives_cell_metrics() {
        let t = Theme::new(DesignTokens::dark(), Some(true));
        let ty = t.tokens.typography.clone();
        assert_eq!(t.mono_size(), px(ty.mono_size));
        let z = t.clone().with_font_size(Some(20.0));
        assert_eq!(z.mono_size(), px(20.0));
        assert_eq!(z.line_height(), px((20.0 * ty.mono_line_height).round()));
        assert!(z.line_height() > t.line_height());
        assert_eq!(t.with_font_size(Some(2.0)).mono_size(), px(FONT_SIZE_MIN));
    }

    #[test]
    fn mono_font_carries_fallbacks_across_styles() {
        let mut tokens = DesignTokens::dark();
        tokens.typography.mono_fallbacks = vec!["Symbols Nerd Font Mono".into()];
        let t = Theme::new(tokens, Some(true));
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            let f = t.mono_font(bold, italic);
            assert_eq!(
                f.fallbacks.as_ref().map(|fb| fb.fallback_list()),
                Some(&["Symbols Nerd Font Mono".to_owned()][..]),
                "bold={bold} italic={italic}"
            );
        }
    }
}
