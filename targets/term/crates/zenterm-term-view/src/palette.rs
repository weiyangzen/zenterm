//! Terminal colour resolution: alacritty cell colours → token-driven sRGB.
//!
//! The 16 ANSI colours, default foreground/background, cursor and selection come from
//! [`zenterm_view_api::TerminalPalette`]; the xterm 256-colour cube and grey ramp are computed;
//! OSC 4/10/11 overrides (`Term::colors`) win over both.
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use zenterm_view_api::Rgba;
use zenterm_view_api::tokens::TerminalPalette;

/// Opacity applied to SGR 2 (dim) foregrounds.
const DIM_ALPHA: f32 = 0.66;

const fn opaque(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r, g, b, a: 255 }
}

fn from_rgb(c: Rgb) -> Rgba {
    opaque(c.r, c.g, c.b)
}

/// The xterm 256-colour value of `index` ≥ 16 (cube 16–231, grey ramp 232–255).
pub fn xterm_256(index: u8) -> Rgba {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match index {
        16..=231 => {
            let i = index - 16;
            opaque(
                LEVELS[usize::from(i / 36)],
                LEVELS[usize::from((i / 6) % 6)],
                LEVELS[usize::from(i % 6)],
            )
        }
        232..=255 => {
            let v = 8 + 10 * (index - 232);
            opaque(v, v, v)
        }
        _ => opaque(0, 0, 0),
    }
}

/// Resolves cell colours against the theme palette plus runtime overrides.
#[derive(Clone, Copy)]
pub struct Palette<'a> {
    pub theme: &'a TerminalPalette,
    pub overrides: Option<&'a Colors>,
}

impl<'a> Palette<'a> {
    /// Palette for `theme` with OSC overrides from `overrides`.
    pub fn new(theme: &'a TerminalPalette, overrides: Option<&'a Colors>) -> Self {
        Self { theme, overrides }
    }

    fn overridden(&self, index: usize) -> Option<Rgba> {
        self.overrides.and_then(|c| c[index]).map(from_rgb)
    }

    /// Indexed colour (0–255).
    pub fn indexed(&self, index: u8) -> Rgba {
        if let Some(c) = self.overridden(usize::from(index)) {
            return c;
        }
        match index {
            0..=15 => self.theme.ansi[usize::from(index)],
            _ => xterm_256(index),
        }
    }

    /// Named colour (ANSI names plus foreground/background/cursor/dim variants).
    pub fn named(&self, name: NamedColor) -> Rgba {
        if let Some(c) = self.overridden(name as usize) {
            return c;
        }
        match name {
            NamedColor::Foreground | NamedColor::BrightForeground => self.theme.foreground,
            NamedColor::DimForeground => self.theme.foreground.alpha(DIM_ALPHA),
            NamedColor::Background => self.theme.background,
            NamedColor::Cursor => self.theme.cursor,
            NamedColor::DimBlack
            | NamedColor::DimRed
            | NamedColor::DimGreen
            | NamedColor::DimYellow
            | NamedColor::DimBlue
            | NamedColor::DimMagenta
            | NamedColor::DimCyan
            | NamedColor::DimWhite => {
                let base = name as usize - NamedColor::DimBlack as usize;
                self.theme.ansi[base].alpha(DIM_ALPHA)
            }
            other => self.theme.ansi[(other as usize).min(15)],
        }
    }

    /// Any cell colour.
    pub fn resolve(&self, color: Color) -> Rgba {
        match color {
            Color::Named(n) => self.named(n),
            Color::Spec(rgb) => from_rgb(rgb),
            Color::Indexed(i) => self.indexed(i),
        }
    }

    /// Foreground with SGR 2 (dim) applied.
    pub fn foreground(&self, color: Color, dim: bool) -> Rgba {
        let c = self.resolve(color);
        if dim { c.alpha(DIM_ALPHA) } else { c }
    }

    /// The default background (cells with this background are not painted).
    pub fn background(&self) -> Rgba {
        self.named(NamedColor::Background)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::DesignTokens;

    #[test]
    fn ansi_and_cube_resolution() {
        let t = DesignTokens::dark();
        let p = Palette::new(&t.terminal, None);
        assert_eq!(p.indexed(1), t.terminal.ansi[1]);
        assert_eq!(p.named(NamedColor::BrightBlue), t.terminal.ansi[12]);
        assert_eq!(p.named(NamedColor::Foreground), t.terminal.foreground);
        assert_eq!(p.background(), t.terminal.background);
        assert_eq!(xterm_256(16), opaque(0, 0, 0));
        assert_eq!(xterm_256(196), opaque(255, 0, 0));
        assert_eq!(xterm_256(232), opaque(8, 8, 8));
        assert_eq!(xterm_256(255), opaque(238, 238, 238));
        assert_eq!(p.resolve(Color::Spec(Rgb { r: 1, g: 2, b: 3 })), opaque(1, 2, 3));
        assert!(p.foreground(Color::Named(NamedColor::Red), true).a < 255);
    }

    #[test]
    fn osc_overrides_win() {
        let t = DesignTokens::light();
        let mut colors = Colors::default();
        colors[1] = Some(Rgb { r: 9, g: 9, b: 9 });
        colors[NamedColor::Background as usize] = Some(Rgb { r: 7, g: 7, b: 7 });
        let p = Palette::new(&t.terminal, Some(&colors));
        assert_eq!(p.indexed(1), opaque(9, 9, 9));
        assert_eq!(p.background(), opaque(7, 7, 7));
    }
}
