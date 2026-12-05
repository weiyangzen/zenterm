//! Crisp vector file-type glyphs, painted with GPUI paths on the pixel grid (no icon
//! font, no assets). Colours come from the token palette via [`Theme`].
use crate::theme::Theme;
use gpui::{
    App, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Styled, Window, canvas, fill, point, px, size,
};

/// Visual family of a directory entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    Folder,
    Rust,
    Code,
    Markdown,
    Image,
    Data,
    Config,
    Shell,
    Archive,
    Text,
    Binary,
}

/// Lower-cased extension of `name` (`""` when none).
fn ext(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() => e.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Classify an entry by name.
pub fn glyph_for(name: &str, is_dir: bool) -> Glyph {
    if is_dir {
        return Glyph::Folder;
    }
    let lower = name.to_ascii_lowercase();
    if matches!(lower.as_str(), "makefile" | "dockerfile" | "justfile") {
        return Glyph::Config;
    }
    if lower == "license" || lower.starts_with("license.") {
        return Glyph::Text;
    }
    match ext(name).as_str() {
        "rs" => Glyph::Rust,
        "md" | "markdown" | "mdx" => Glyph::Markdown,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "svgz" | "ico" | "bmp" => Glyph::Image,
        "json" | "csv" | "tsv" | "yaml" | "yml" | "xml" | "sql" | "parquet" => Glyph::Data,
        "toml" | "ini" | "cfg" | "conf" | "env" | "lock" | "gitignore" | "editorconfig" => Glyph::Config,
        "sh" | "bash" | "zsh" | "fish" | "ps1" => Glyph::Shell,
        "zip" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "tar" | "7z" | "dmg" => Glyph::Archive,
        "txt" | "log" | "rst" | "adoc" => Glyph::Text,
        "exe" | "bin" | "so" | "dylib" | "dll" | "o" | "a" | "wasm" | "class" => Glyph::Binary,
        "" => Glyph::Text,
        _ => Glyph::Code,
    }
}

/// Human kind label for the Kind column.
pub fn kind_label(name: &str, is_dir: bool) -> &'static str {
    match glyph_for(name, is_dir) {
        Glyph::Folder => "Folder",
        Glyph::Rust => "Rust",
        Glyph::Markdown => "Markdown",
        Glyph::Image => "Image",
        Glyph::Data => "Data",
        Glyph::Config => "Config",
        Glyph::Shell => "Shell script",
        Glyph::Archive => "Archive",
        Glyph::Text => "Text",
        Glyph::Binary => "Binary",
        Glyph::Code => "Source",
    }
}

/// Token colour of a glyph.
pub fn tint(g: Glyph, th: &Theme) -> Hsla {
    match g {
        Glyph::Folder => th.info,
        Glyph::Rust => th.ansi(1),
        Glyph::Code => th.ansi(4),
        Glyph::Markdown => th.ansi(12),
        Glyph::Image => th.ansi(5),
        Glyph::Data => th.ansi(3),
        Glyph::Config => th.muted,
        Glyph::Shell => th.ansi(2),
        Glyph::Archive => th.ansi(11),
        Glyph::Text => th.text_secondary,
        Glyph::Binary => th.muted,
    }
}

/// A 16×16 icon element.
pub fn icon(g: Glyph, th: &Theme) -> impl IntoElement {
    let color = tint(g, th);
    canvas(
        |_, _, _| {},
        move |b, (), window, _cx: &mut App| paint_glyph(g, color, b, window),
    )
    .size(px(16.0))
    .flex_none()
}

/// A 14×14 magnifier glyph (filter / search).
pub fn search_icon(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, (), window, _cx: &mut App| {
            let mut ring = PathBuilder::stroke(px(1.5));
            let (cx0, cy0, r) = (6.0_f32, 6.0_f32, 4.25_f32);
            let pts: Vec<_> = (0..24)
                .map(|k| {
                    let a = k as f32 / 24.0 * std::f32::consts::TAU;
                    at(&b, cx0 + r * a.cos(), cy0 + r * a.sin())
                })
                .collect();
            ring.add_polygon(&pts, true);
            if let Ok(p) = ring.build() {
                window.paint_path(p, color);
            }
            let mut handle = PathBuilder::stroke(px(1.75));
            handle.move_to(at(&b, 9.2, 9.2));
            handle.line_to(at(&b, 12.5, 12.5));
            if let Ok(p) = handle.build() {
                window.paint_path(p, color);
            }
        },
    )
    .size(px(14.0))
    .flex_none()
}

fn at(b: &Bounds<Pixels>, x: f32, y: f32) -> gpui::Point<Pixels> {
    point(b.origin.x + px(x), b.origin.y + px(y))
}

fn rect(b: &Bounds<Pixels>, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(at(b, x, y), size(px(w), px(h)))
}

fn paint_glyph(g: Glyph, color: Hsla, b: Bounds<Pixels>, window: &mut Window) {
    if g == Glyph::Folder {
        // Back sheet with tab, then a brighter front flap: depth without outlines.
        window.paint_quad(fill(rect(&b, 1.5, 3.0, 6.0, 3.0), color.opacity(0.75)).corner_radii(px(1.5)));
        window.paint_quad(fill(rect(&b, 1.5, 4.5, 13.0, 9.5), color.opacity(0.55)).corner_radii(px(2.0)));
        window.paint_quad(fill(rect(&b, 1.5, 6.5, 13.0, 7.5), color.opacity(0.95)).corner_radii(px(2.0)));
        return;
    }
    // Page with folded corner.
    let mut page = PathBuilder::fill();
    page.add_polygon(
        &[
            at(&b, 3.0, 1.5),
            at(&b, 9.5, 1.5),
            at(&b, 13.0, 5.0),
            at(&b, 13.0, 14.5),
            at(&b, 3.0, 14.5),
        ],
        true,
    );
    if let Ok(p) = page.build() {
        window.paint_path(p, color.opacity(0.16));
    }
    let mut outline = PathBuilder::stroke(px(1.0));
    outline.add_polygon(
        &[
            at(&b, 3.5, 2.0),
            at(&b, 9.3, 2.0),
            at(&b, 12.5, 5.2),
            at(&b, 12.5, 14.0),
            at(&b, 3.5, 14.0),
        ],
        true,
    );
    if let Ok(p) = outline.build() {
        window.paint_path(p, color.opacity(0.9));
    }
    let mut fold = PathBuilder::fill();
    fold.add_polygon(&[at(&b, 9.0, 1.5), at(&b, 9.0, 5.5), at(&b, 13.0, 5.5)], true);
    if let Ok(p) = fold.build() {
        window.paint_path(p, color.opacity(0.9));
    }
    match g {
        Glyph::Image => {
            let mut m = PathBuilder::fill();
            m.add_polygon(&[at(&b, 5.0, 12.5), at(&b, 8.0, 8.5), at(&b, 11.0, 12.5)], true);
            if let Ok(p) = m.build() {
                window.paint_path(p, color);
            }
            window.paint_quad(fill(rect(&b, 5.0, 6.5, 2.0, 2.0), color).corner_radii(px(1.0)));
        }
        Glyph::Data => {
            for (x, y) in [(5.0, 7.5), (8.5, 7.5), (5.0, 10.5), (8.5, 10.5)] {
                window.paint_quad(fill(rect(&b, x, y, 2.5, 2.0), color.opacity(0.85)));
            }
        }
        Glyph::Archive => {
            for y in [3.0, 6.0, 9.0] {
                window.paint_quad(fill(rect(&b, 6.5, y, 2.0, 1.5), color));
            }
            window.paint_quad(fill(rect(&b, 6.0, 10.5, 3.0, 2.5), color).corner_radii(px(0.75)));
        }
        Glyph::Binary => {
            window.paint_quad(fill(rect(&b, 5.5, 8.0, 5.0, 4.0), color.opacity(0.7)).corner_radii(px(1.0)));
        }
        Glyph::Folder => {}
        _ => {
            // Text lines; code-like files get an indented second line.
            let indent = matches!(g, Glyph::Rust | Glyph::Code | Glyph::Shell | Glyph::Config);
            window.paint_quad(fill(rect(&b, 5.0, 7.0, 5.5, 1.25), color.opacity(0.85)));
            let x2 = if indent { 6.5 } else { 5.0 };
            window.paint_quad(fill(rect(&b, x2, 9.5, 5.0, 1.25), color.opacity(0.85)));
            window.paint_quad(fill(rect(&b, 5.0, 12.0, 4.0, 1.25), color.opacity(0.85)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        assert_eq!(glyph_for("src", true), Glyph::Folder);
        assert_eq!(glyph_for("main.rs", false), Glyph::Rust);
        assert_eq!(glyph_for("README.md", false), Glyph::Markdown);
        assert_eq!(glyph_for("logo.SVG", false), Glyph::Image);
        assert_eq!(glyph_for("Cargo.toml", false), Glyph::Config);
        assert_eq!(glyph_for("Makefile", false), Glyph::Config);
        assert_eq!(glyph_for("data.csv", false), Glyph::Data);
        assert_eq!(glyph_for("x.tar", false), Glyph::Archive);
        assert_eq!(glyph_for("app.tsx", false), Glyph::Code);
        assert_eq!(glyph_for("LICENSE", false), Glyph::Text);
        assert_eq!(glyph_for(".bashrc", false), Glyph::Text);
        assert_eq!(kind_label("a.sh", false), "Shell script");
    }
}
