//! Shared Dark/Light design tokens ("做漂亮点", DEC-04).
//!
//! One versioned contract consumed by `term`, `chrome` and `files` so visual
//! harmony never requires a `leaf -> leaf` import. Canon:
//! `blueprints/learn/canon/zenterm_visual_craft_tokens.md`.
use serde::{Deserialize, Serialize};

/// 8-bit sRGB color with alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    /// Opaque color from `0xRRGGBB`.
    pub const fn hex(rgb: u32) -> Self {
        Self {
            r: (rgb >> 16) as u8,
            g: (rgb >> 8) as u8,
            b: rgb as u8,
            a: 255,
        }
    }
    /// Same color with alpha in `0..=1`.
    pub fn alpha(self, a: f32) -> Self {
        Self {
            a: (a.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }
    /// `#rrggbb` (alpha ignored) or `#rrggbbaa`.
    pub fn to_hex_string(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
    /// WCAG relative luminance.
    pub fn luminance(self) -> f64 {
        fn ch(c: u8) -> f64 {
            let c = c as f64 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * ch(self.r) + 0.7152 * ch(self.g) + 0.0722 * ch(self.b)
    }
    /// WCAG contrast ratio between two opaque colors.
    pub fn contrast(self, other: Rgba) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }
    /// Alpha-composite `self` over opaque `bg`.
    pub fn over(self, bg: Rgba) -> Rgba {
        let a = self.a as f32 / 255.0;
        let mix = |f: u8, b: u8| (f as f32 * a + b as f32 * (1.0 - a)).round() as u8;
        Rgba {
            r: mix(self.r, bg.r),
            g: mix(self.g, bg.g),
            b: mix(self.b, bg.b),
            a: 255,
        }
    }
}

/// Perceptual OKLCH color (L in 0..1, C chroma, h degrees).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

impl Oklch {
    pub const fn new(l: f64, c: f64, h: f64) -> Self {
        Self { l, c, h }
    }

    /// Linear sRGB components (may fall outside 0..1 when out of gamut).
    pub fn to_linear_srgb(self) -> [f64; 3] {
        let (a, b) = (
            self.c * self.h.to_radians().cos(),
            self.c * self.h.to_radians().sin(),
        );
        let l_ = self.l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
        let m_ = self.l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
        let s_ = self.l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
        let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
        ]
    }

    /// `true` if representable in sRGB without clipping (1e-4 tolerance).
    pub fn in_srgb_gamut(self) -> bool {
        self.to_linear_srgb()
            .iter()
            .all(|v| (-1e-4..=1.0 + 1e-4).contains(v))
    }

    /// Gamma-encoded, clipped sRGB.
    pub fn to_rgba(self) -> Rgba {
        let enc = |v: f64| {
            let v = v.clamp(0.0, 1.0);
            let e = if v <= 0.003_130_8 {
                12.92 * v
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (e * 255.0).round() as u8
        };
        let [r, g, b] = self.to_linear_srgb();
        Rgba {
            r: enc(r),
            g: enc(g),
            b: enc(b),
            a: 255,
        }
    }
}

/// Curated Layer-1 workspace accent tokens (perceptually uniform lightness).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentToken {
    Sage,
    Cobalt,
    Amber,
    Orchid,
    Teal,
    Coral,
}

impl AccentToken {
    pub const ALL: [AccentToken; 6] = [
        AccentToken::Sage,
        AccentToken::Cobalt,
        AccentToken::Amber,
        AccentToken::Orchid,
        AccentToken::Teal,
        AccentToken::Coral,
    ];
    /// Hue in degrees.
    pub const fn hue(self) -> f64 {
        match self {
            AccentToken::Sage => 145.0,
            AccentToken::Cobalt => 255.0,
            AccentToken::Amber => 75.0,
            AccentToken::Orchid => 320.0,
            AccentToken::Teal => 195.0,
            AccentToken::Coral => 30.0,
        }
    }
    /// Chroma per canon (`zenterm_visual_craft_tokens.md` accents table).
    pub const fn chroma(self) -> f64 {
        match self {
            AccentToken::Sage | AccentToken::Teal => 0.090,
            AccentToken::Cobalt | AccentToken::Amber | AccentToken::Orchid => 0.110,
            AccentToken::Coral => 0.120,
        }
    }
    /// Deterministic assignment for the n-th workspace.
    pub fn nth(n: usize) -> Self {
        Self::ALL[n % Self::ALL.len()]
    }
    pub fn name(self) -> &'static str {
        match self {
            AccentToken::Sage => "sage",
            AccentToken::Cobalt => "cobalt",
            AccentToken::Amber => "amber",
            AccentToken::Orchid => "orchid",
            AccentToken::Teal => "teal",
            AccentToken::Coral => "coral",
        }
    }
}

/// Theme mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Stepped surfaces: L1 rail < L2 strip < canvas in perceived elevation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Surfaces {
    pub window_bg: Rgba,
    /// Layer-1 rail (drawn over native vibrancy with this alpha).
    pub l1_rail: Rgba,
    /// Layer-2 strip.
    pub l2_strip: Rgba,
    /// Active tab / pane canvas (connects to the active Layer-2 tab).
    pub canvas: Rgba,
    pub pane_header: Rgba,
    pub hover: Rgba,
    pub selected: Rgba,
    pub elevated: Rgba,
    pub scrim: Rgba,
}

/// Text colors.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextColors {
    pub primary: Rgba,
    pub secondary: Rgba,
    pub muted: Rgba,
    pub on_accent: Rgba,
    pub link: Rgba,
}

/// Semantic colors.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Semantic {
    /// Emerald: following, success, exit 0.
    pub success: Rgba,
    /// Amber: pinned, warning.
    pub warning: Rgba,
    /// Coral: error, exit != 0.
    pub error: Rgba,
    pub info: Rgba,
    /// Pill backgrounds (translucent tints of the above).
    pub success_bg: Rgba,
    pub warning_bg: Rgba,
    pub error_bg: Rgba,
}

/// Native vibrancy hints for the window shell.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vibrancy {
    /// Use macOS under-window frosted material behind Layer 1.
    pub enabled: bool,
    /// Opacity of `l1_rail` drawn on top of the material.
    pub l1_tint_alpha: f32,
}

/// Fixed chrome geometry in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    pub l1_height: f32,
    pub l2_height: f32,
    /// Left inset reserving the macOS traffic lights on Layer 1.
    pub traffic_light_inset: f32,
    pub tab_radius: f32,
    pub l1_tab_min_width: f32,
    pub l1_tab_max_width: f32,
    pub l2_tab_min_width: f32,
    pub l2_tab_max_width: f32,
    pub accent_dot: f32,
    pub hairline: f32,
    pub focus_ring_width: f32,
    pub pane_header_height: f32,
    pub pane_gap: f32,
    pub gutter_tick_width: f32,
    pub widget_rail_width: f32,
    pub files_row_height: f32,
    pub alias_max_chars: usize,
}

/// 4 px spacing grid.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spacing {
    pub xxs: f32,
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

/// Typography.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Typography {
    pub ui_family: String,
    pub ui_size: f32,
    pub ui_size_small: f32,
    pub ui_weight_active: u16,
    pub mono_family: String,
    pub mono_size: f32,
    pub mono_line_height: f32,
    /// Optional explicit fallback font families for terminal text (`V141` §2.1).
    #[serde(default)]
    pub mono_fallbacks: Vec<String>,
    /// Badges, sizes, timestamps use tabular numerals.
    pub tabular_nums: bool,
}

/// Motion (respects OS Reduce Motion).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    pub reorder_ms: u32,
    pub hover_ms: u32,
    pub pulse_ms: u32,
    pub reduce_motion: bool,
}

impl Motion {
    /// Effective duration: 0 when Reduce Motion is on.
    pub fn effective(&self, ms: u32) -> u32 {
        if self.reduce_motion { 0 } else { ms }
    }
}

/// Terminal palette.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TerminalPalette {
    pub foreground: Rgba,
    pub background: Rgba,
    pub cursor: Rgba,
    pub selection: Rgba,
    pub ansi: [Rgba; 16],
}

/// The full token set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignTokens {
    pub version: u32,
    pub mode: ThemeMode,
    pub surface: Surfaces,
    pub text: TextColors,
    pub semantic: Semantic,
    pub hairline: Rgba,
    pub hairline_strong: Rgba,
    pub focus_ring: Rgba,
    /// Opacity applied to inactive pane headers.
    pub inactive_header_opacity: f32,
    pub vibrancy: Vibrancy,
    pub geometry: Geometry,
    pub spacing: Spacing,
    pub typography: Typography,
    pub motion: Motion,
    pub terminal: TerminalPalette,
    /// OKLCH lightness shared by all accents in this mode.
    pub accent_lightness: f64,
}

/// Token schema version.
pub const TOKENS_VERSION: u32 = 1;

const GEOMETRY: Geometry = Geometry {
    l1_height: 34.0,
    l2_height: 30.0,
    traffic_light_inset: 78.0,
    tab_radius: 6.0,
    l1_tab_min_width: 96.0,
    l1_tab_max_width: 220.0,
    l2_tab_min_width: 88.0,
    l2_tab_max_width: 240.0,
    accent_dot: 8.0,
    hairline: 1.0,
    focus_ring_width: 1.5,
    pane_header_height: 24.0,
    pane_gap: 4.0,
    gutter_tick_width: 2.0,
    widget_rail_width: 40.0,
    files_row_height: 22.0,
    alias_max_chars: 32,
};

const SPACING: Spacing = Spacing {
    xxs: 2.0,
    xs: 4.0,
    sm: 8.0,
    md: 12.0,
    lg: 16.0,
    xl: 24.0,
};

fn typography() -> Typography {
    Typography {
        ui_family: if cfg!(target_os = "macos") {
            ".SystemUIFont".into()
        } else if cfg!(target_os = "windows") {
            "Segoe UI".into()
        } else {
            "Ubuntu".into()
        },
        ui_size: 13.0,
        ui_size_small: 12.0,
        ui_weight_active: 500,
        mono_family: if cfg!(target_os = "macos") {
            "Menlo".into()
        } else if cfg!(target_os = "windows") {
            "Cascadia Mono".into()
        } else {
            "DejaVu Sans Mono".into()
        },
        mono_size: 13.0,
        mono_line_height: 1.2,
        mono_fallbacks: Vec::new(),
        tabular_nums: true,
    }
}

impl DesignTokens {
    /// Tokens for `mode`.
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    /// Dark theme.
    pub fn dark() -> Self {
        let success = Rgba::hex(0x5aca94);
        let warning = Rgba::hex(0xe9b452);
        let error = Rgba::hex(0xed7668);
        let info = Rgba::hex(0x6aa7f4);
        Self {
            version: TOKENS_VERSION,
            mode: ThemeMode::Dark,
            surface: Surfaces {
                window_bg: Rgba::hex(0x0d0e11),
                l1_rail: Rgba::hex(0x121417),
                l2_strip: Rgba::hex(0x18191d),
                canvas: Rgba::hex(0x1d1e21),
                pane_header: Rgba::hex(0x212326),
                hover: Rgba::hex(0x282a2e),
                selected: Rgba::hex(0xffffff).alpha(0.09),
                elevated: Rgba::hex(0x2a2e36),
                scrim: Rgba::hex(0x000000).alpha(0.45),
            },
            text: TextColors {
                primary: Rgba::hex(0xe6e8ec),
                secondary: Rgba::hex(0xb4b7be),
                muted: Rgba::hex(0x83868e),
                on_accent: Rgba::hex(0x101214),
                link: info,
            },
            semantic: Semantic {
                success,
                warning,
                error,
                info,
                success_bg: success.alpha(0.16),
                warning_bg: warning.alpha(0.16),
                error_bg: error.alpha(0.16),
            },
            hairline: Rgba::hex(0xffffff).alpha(0.08),
            hairline_strong: Rgba::hex(0xffffff).alpha(0.10),
            focus_ring: info,
            inactive_header_opacity: 0.6,
            vibrancy: Vibrancy {
                enabled: true,
                l1_tint_alpha: 0.72,
            },
            geometry: GEOMETRY,
            spacing: SPACING,
            typography: typography(),
            motion: Motion {
                reorder_ms: 120,
                hover_ms: 120,
                pulse_ms: 1600,
                reduce_motion: false,
            },
            terminal: TerminalPalette {
                foreground: Rgba::hex(0xe6e8ec),
                background: Rgba::hex(0x1d1e21),
                cursor: Rgba::hex(0xe6e8eb),
                selection: info.alpha(0.30),
                ansi: [
                    Rgba::hex(0x2b2f37),
                    Rgba::hex(0xe8796f),
                    Rgba::hex(0x8fc78a),
                    Rgba::hex(0xe3b96b),
                    Rgba::hex(0x74a7e8),
                    Rgba::hex(0xc394e0),
                    Rgba::hex(0x6cc3c7),
                    Rgba::hex(0xc9ced6),
                    Rgba::hex(0x5c6370),
                    Rgba::hex(0xf19389),
                    Rgba::hex(0xa8d9a2),
                    Rgba::hex(0xf0cc85),
                    Rgba::hex(0x93bcf2),
                    Rgba::hex(0xd5aeec),
                    Rgba::hex(0x8ed6d9),
                    Rgba::hex(0xf1f3f6),
                ],
            },
            accent_lightness: 0.72,
        }
    }

    /// Light theme.
    pub fn light() -> Self {
        let success = Rgba::hex(0x21895d);
        let warning = Rgba::hex(0xb77610);
        let error = Rgba::hex(0xc0453b);
        let info = Rgba::hex(0x2971c6);
        Self {
            version: TOKENS_VERSION,
            mode: ThemeMode::Light,
            surface: Surfaces {
                window_bg: Rgba::hex(0xebedef),
                l1_rail: Rgba::hex(0xe6e8eb),
                l2_strip: Rgba::hex(0xf0f2f4),
                canvas: Rgba::hex(0xfbfcfd),
                pane_header: Rgba::hex(0xf5f6f8),
                hover: Rgba::hex(0xdee0e4),
                selected: Rgba::hex(0x000000).alpha(0.07),
                elevated: Rgba::hex(0xffffff),
                scrim: Rgba::hex(0x000000).alpha(0.25),
            },
            text: TextColors {
                primary: Rgba::hex(0x1f2227),
                secondary: Rgba::hex(0x4d5057),
                muted: Rgba::hex(0x6b6f76),
                on_accent: Rgba::hex(0xffffff),
                link: info,
            },
            semantic: Semantic {
                success,
                warning,
                error,
                info,
                success_bg: success.alpha(0.14),
                warning_bg: warning.alpha(0.14),
                error_bg: error.alpha(0.14),
            },
            hairline: Rgba::hex(0x000000).alpha(0.08),
            hairline_strong: Rgba::hex(0x000000).alpha(0.10),
            focus_ring: info,
            inactive_header_opacity: 0.6,
            vibrancy: Vibrancy {
                enabled: true,
                l1_tint_alpha: 0.64,
            },
            geometry: GEOMETRY,
            spacing: SPACING,
            typography: typography(),
            motion: Motion {
                reorder_ms: 120,
                hover_ms: 120,
                pulse_ms: 1600,
                reduce_motion: false,
            },
            terminal: TerminalPalette {
                foreground: Rgba::hex(0x1f2227),
                background: Rgba::hex(0xfbfcfd),
                cursor: Rgba::hex(0x1c1f23),
                selection: info.alpha(0.22),
                ansi: [
                    Rgba::hex(0x2a2e35),
                    Rgba::hex(0xc4473a),
                    Rgba::hex(0x3f8a45),
                    Rgba::hex(0x9a6a12),
                    Rgba::hex(0x2f63b8),
                    Rgba::hex(0x8a4bb0),
                    Rgba::hex(0x1d7f86),
                    Rgba::hex(0xb9bec6),
                    Rgba::hex(0x6b717c),
                    Rgba::hex(0xd65a4d),
                    Rgba::hex(0x4f9e55),
                    Rgba::hex(0xb07d1c),
                    Rgba::hex(0x4277cc),
                    Rgba::hex(0x9d5ec4),
                    Rgba::hex(0x2a929a),
                    Rgba::hex(0x8d939c),
                ],
            },
            accent_lightness: 0.58,
        }
    }

    /// Accent color for a workspace dot.
    pub fn accent(&self, t: AccentToken) -> Rgba {
        self.accent_oklch(t).to_rgba()
    }

    /// Accent in OKLCH (equal lightness across all tokens).
    pub fn accent_oklch(&self, t: AccentToken) -> Oklch {
        Oklch::new(self.accent_lightness, t.chroma(), t.hue())
    }

    /// Header text color for an inactive pane (opacity applied over the header surface).
    pub fn inactive_header_text(&self) -> Rgba {
        self.text
            .secondary
            .alpha(self.inactive_header_opacity)
            .over(self.surface.pane_header)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_is_the_locked_two_layer_contract() {
        for t in [DesignTokens::dark(), DesignTokens::light()] {
            assert_eq!(t.geometry.l1_height, 34.0);
            assert_eq!(t.geometry.l2_height, 30.0);
            assert_eq!(t.geometry.l1_height + t.geometry.l2_height, 64.0);
            assert_eq!(t.geometry.focus_ring_width, 1.5);
            assert_eq!(t.geometry.tab_radius, 6.0);
            assert_eq!(t.geometry.gutter_tick_width, 2.0);
            assert_eq!(t.inactive_header_opacity, 0.6);
            assert_eq!(t.motion.reorder_ms, 120);
            assert!(t.typography.tabular_nums);
        }
    }

    #[test]
    fn accents_are_perceptually_uniform_and_in_gamut() {
        for t in [DesignTokens::dark(), DesignTokens::light()] {
            for a in AccentToken::ALL {
                let o = t.accent_oklch(a);
                assert_eq!(o.l, t.accent_lightness);
                assert!(o.in_srgb_gamut(), "{a:?} out of gamut in {:?}", t.mode);
            }
            let set: std::collections::HashSet<_> = AccentToken::ALL.iter().map(|a| t.accent(*a)).collect();
            assert_eq!(set.len(), 6, "accents must be distinct");
        }
    }

    #[test]
    fn hairlines_are_6_to_10_percent() {
        for t in [DesignTokens::dark(), DesignTokens::light()] {
            let a = t.hairline.a as f32 / 255.0;
            assert!((0.06..=0.10).contains(&a), "hairline alpha {a}");
        }
    }

    #[test]
    fn surfaces_step_up_in_elevation() {
        let d = DesignTokens::dark();
        assert!(d.surface.l1_rail.luminance() < d.surface.l2_strip.luminance());
        assert!(d.surface.l2_strip.luminance() < d.surface.canvas.luminance());
        let l = DesignTokens::light();
        assert!(l.surface.l1_rail.luminance() < l.surface.l2_strip.luminance());
        assert!(l.surface.l2_strip.luminance() < l.surface.canvas.luminance());
    }

    #[test]
    fn text_contrast_meets_wcag() {
        for t in [DesignTokens::dark(), DesignTokens::light()] {
            for bg in [
                t.surface.canvas,
                t.surface.l1_rail,
                t.surface.l2_strip,
                t.surface.pane_header,
            ] {
                assert!(
                    t.text.primary.contrast(bg) >= 7.0,
                    "{:?} primary contrast",
                    t.mode
                );
                assert!(
                    t.text.secondary.contrast(bg) >= 4.5,
                    "{:?} secondary contrast",
                    t.mode
                );
            }
            assert!(t.terminal.foreground.contrast(t.terminal.background) >= 7.0);
            for c in [t.semantic.success, t.semantic.warning, t.semantic.error] {
                assert!(
                    c.contrast(t.surface.canvas) >= 3.0,
                    "{:?} semantic contrast",
                    t.mode
                );
            }
        }
    }

    #[test]
    fn oklch_reference_values() {
        // white / black / mid grey anchors
        assert_eq!(Oklch::new(1.0, 0.0, 0.0).to_rgba(), Rgba::hex(0xffffff));
        assert_eq!(Oklch::new(0.0, 0.0, 0.0).to_rgba(), Rgba::hex(0x000000));
        let g = Oklch::new(0.5999, 0.0, 0.0).to_rgba();
        assert!(g.r == g.g && g.g == g.b && (0x7f..=0x81).contains(&g.r));
    }

    #[test]
    fn accents_match_canon_hex() {
        let d = DesignTokens::dark();
        let l = DesignTokens::light();
        let want = [
            (AccentToken::Sage, 0x81b482, 0x578859),
            (AccentToken::Cobalt, 0x74a7e8, 0x4b7cba),
            (AccentToken::Amber, 0xcd9a50, 0xa07020),
            (AccentToken::Orchid, 0xc38ecf, 0x9764a3),
            (AccentToken::Teal, 0x57b6b6, 0x238b8b),
            (AccentToken::Coral, 0xe68677, 0xb65c4e),
        ];
        let close = |a: Rgba, b: Rgba| {
            (a.r as i32 - b.r as i32).abs() <= 2
                && (a.g as i32 - b.g as i32).abs() <= 2
                && (a.b as i32 - b.b as i32).abs() <= 2
        };
        for (t, dh, lh) in want {
            assert!(
                close(d.accent(t), Rgba::hex(dh)),
                "dark {t:?} {}",
                d.accent(t).to_hex_string()
            );
            assert!(
                close(l.accent(t), Rgba::hex(lh)),
                "light {t:?} {}",
                l.accent(t).to_hex_string()
            );
        }
    }

    #[test]
    fn reduce_motion_zeroes_durations() {
        let mut m = DesignTokens::dark().motion;
        assert_eq!(m.effective(120), 120);
        m.reduce_motion = true;
        assert_eq!(m.effective(120), 0);
    }
}
