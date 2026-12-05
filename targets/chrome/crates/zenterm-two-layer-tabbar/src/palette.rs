//! Token → GPUI colour resolution. Every colour the bar paints comes from
//! [`DesignTokens`]; the only constants here are the canon's opacity steps
//! (`zenterm_visual_craft_tokens.md` §3, §4, §7), applied to token colours.

use gpui::Hsla;
use zenterm_view_api::{AccentToken, DesignTokens, Rgba, ThemeMode};

/// `hairline.subtle` opacity (L1/L2 tab separators), canon §3.
const HAIRLINE_SUBTLE_ALPHA: f32 = 0.06;
/// `badge.attention.bg`: warn over `surface.l1` at 20 % (Dark) / 16 % (Light), canon §7.
const BADGE_ALPHA_DARK: f32 = 0.20;
const BADGE_ALPHA_LIGHT: f32 = 0.16;
/// `└` connector tint: workspace accent at 50 %, canon §4.
const CONNECTOR_ALPHA: f32 = 0.50;

/// Convert a token colour to GPUI.
pub fn hsla(c: Rgba) -> Hsla {
    gpui::Rgba {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
    .into()
}

/// Resolved colours for one theme.
#[derive(Clone, Debug)]
pub struct Palette {
    /// Layer-1 rail (vibrancy tint alpha applied when `vibrancy` is on).
    pub rail: Hsla,
    /// Opaque rail colour (for edge fades).
    pub rail_opaque: Hsla,
    /// Layer-2 strip and active L1 card fill.
    pub l2: Hsla,
    /// Canvas and active L2 tab fill.
    pub canvas: Hsla,
    /// Inactive tab hover.
    pub hover: Hsla,
    /// Hover on top of an active L1 card (a step above `surface.l2`).
    pub hover_on_l2: Hsla,
    /// `hairline.subtle` (separators).
    pub hairline_subtle: Hsla,
    /// `hairline.default` (L2 bottom, pills).
    pub hairline: Hsla,
    /// `hairline.strong` (active tab top accent).
    pub hairline_strong: Hsla,
    /// `text.primary`.
    pub text: Hsla,
    /// `text.secondary`.
    pub text_secondary: Hsla,
    /// `text.muted`.
    pub text_muted: Hsla,
    /// Focus ring / running dot.
    pub accent: Hsla,
    /// `semantic.warn`.
    pub warn: Hsla,
    /// `semantic.error`.
    pub error: Hsla,
    /// `badge.attention.bg`.
    pub badge_bg: Hsla,
    /// `semantic.error.pill_bg` (close-button destructive hover).
    pub error_bg: Hsla,
    accents: [Hsla; 6],
    connectors: [Hsla; 6],
}

impl Palette {
    /// Resolve `tokens`. `vibrancy` draws the rail as a tint over the native material.
    pub fn new(tokens: &DesignTokens, vibrancy: bool) -> Self {
        let s = &tokens.surface;
        let rail = if vibrancy && tokens.vibrancy.enabled {
            s.l1_rail.alpha(tokens.vibrancy.l1_tint_alpha)
        } else {
            s.l1_rail
        };
        let badge_alpha = match tokens.mode {
            ThemeMode::Dark => BADGE_ALPHA_DARK,
            ThemeMode::Light => BADGE_ALPHA_LIGHT,
        };
        let accents = AccentToken::ALL.map(|a| hsla(tokens.accent(a)));
        let connectors = AccentToken::ALL.map(|a| hsla(tokens.accent(a).alpha(CONNECTOR_ALPHA)));
        Self {
            rail: hsla(rail),
            rail_opaque: hsla(s.l1_rail),
            l2: hsla(s.l2_strip),
            canvas: hsla(s.canvas),
            hover: hsla(s.hover),
            hover_on_l2: hsla(tokens.surface.selected.over(s.l2_strip)),
            hairline_subtle: hsla(tokens.hairline.alpha(HAIRLINE_SUBTLE_ALPHA)),
            hairline: hsla(tokens.hairline),
            hairline_strong: hsla(tokens.hairline_strong),
            text: hsla(tokens.text.primary),
            text_secondary: hsla(tokens.text.secondary),
            text_muted: hsla(tokens.text.muted),
            accent: hsla(tokens.focus_ring),
            warn: hsla(tokens.semantic.warning),
            error: hsla(tokens.semantic.error),
            badge_bg: hsla(tokens.semantic.warning.alpha(badge_alpha).over(s.l1_rail)),
            error_bg: hsla(tokens.semantic.error_bg),
            accents,
            connectors,
        }
    }

    /// Workspace accent (dot, active underline).
    pub fn accent_of(&self, t: AccentToken) -> Hsla {
        self.accents[Self::index(t)]
    }

    /// `└` connector tint for a workspace accent.
    pub fn connector_of(&self, t: AccentToken) -> Hsla {
        self.connectors[Self::index(t)]
    }

    fn index(t: AccentToken) -> usize {
        AccentToken::ALL.iter().position(|a| *a == t).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_bg_matches_canon_hex() {
        // Canon §7: Dark #3D3423, Light #DED6C8 (±2 per channel).
        let d = DesignTokens::dark();
        let l = DesignTokens::light();
        let near = |a: Rgba, want: u32| {
            let w = Rgba::hex(want);
            (a.r as i32 - w.r as i32).abs() <= 2
                && (a.g as i32 - w.g as i32).abs() <= 2
                && (a.b as i32 - w.b as i32).abs() <= 2
        };
        assert!(near(
            d.semantic.warning.alpha(BADGE_ALPHA_DARK).over(d.surface.l1_rail),
            0x3d3423
        ));
        assert!(near(
            l.semantic
                .warning
                .alpha(BADGE_ALPHA_LIGHT)
                .over(l.surface.l1_rail),
            0xded6c8
        ));
    }

    #[test]
    fn vibrancy_only_changes_rail_alpha() {
        let t = DesignTokens::dark();
        let solid = Palette::new(&t, false);
        let glass = Palette::new(&t, true);
        assert_eq!(solid.rail.a, 1.0);
        assert!((glass.rail.a - t.vibrancy.l1_tint_alpha).abs() < 0.01);
        assert_eq!(solid.l2, glass.l2);
    }

    #[test]
    fn accents_are_distinct_and_connectors_half_opacity() {
        let p = Palette::new(&DesignTokens::light(), false);
        for (i, a) in AccentToken::ALL.iter().enumerate() {
            for b in &AccentToken::ALL[i + 1..] {
                assert_ne!(p.accent_of(*a), p.accent_of(*b));
            }
            assert!((p.connector_of(*a).a - 0.5).abs() < 0.01);
        }
    }
}
