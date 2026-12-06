//! Stroked vector glyphs for the Settings page (no icon font), drawn in a square box.

use gpui::{Bounds, Canvas, Hsla, Path, PathBuilder, Pixels, Point, Styled, Window, canvas, point, px};

/// Glyph shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glyph {
    /// Secret toggle (closed lock).
    Lock,
    /// Secret toggle off (open lock).
    Unlock,
    /// Reveal-on-hover.
    Eye,
    /// Delete row.
    Close,
    /// Add row.
    Plus,
    /// Op selector.
    ChevronDown,
    /// External link.
    ArrowOut,
    /// Copy to clipboard.
    Copy,
    /// Copied / saved.
    Check,
    /// Footer note.
    Info,
    /// Open a file.
    Document,
}

/// An element painting `g` at `size` px in `color`.
pub(crate) fn glyph(g: Glyph, size: f32, color: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| paint_glyph(window, g, b, color),
    )
    .size(px(size))
    .flex_shrink_0()
}

fn paint(window: &mut Window, path: Result<Path<Pixels>, impl std::fmt::Display>, color: Hsla) {
    match path {
        Ok(p) => window.paint_path(p, color),
        Err(e) => tracing::debug!(error = %e, "glyph tessellation failed"),
    }
}

fn paint_glyph(window: &mut Window, g: Glyph, b: Bounds<Pixels>, color: Hsla) {
    let s = f32::from(b.size.width.min(b.size.height));
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let p = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
    let w = (s / 10.0).clamp(1.0, 1.5);
    let line = |window: &mut Window, pts: &[(f32, f32)]| {
        let mut pb = PathBuilder::stroke(px(w));
        for (i, (x, y)) in pts.iter().enumerate() {
            if i == 0 {
                pb.move_to(p(*x, *y));
            } else {
                pb.line_to(p(*x, *y));
            }
        }
        paint(window, pb.build(), color);
    };
    match g {
        Glyph::Lock | Glyph::Unlock => {
            rect(window, p(0.2, 0.46), p(0.8, 0.9), 0.08 * s, w, color);
            let mut pb = PathBuilder::stroke(px(w));
            // The open lock's shackle stops short of the body.
            pb.move_to(p(0.32, 0.46));
            pb.line_to(p(0.32, 0.32));
            pb.arc_to(
                point(px(0.18 * s), px(0.18 * s)),
                px(0.0),
                false,
                true,
                p(0.68, 0.32),
            );
            pb.line_to(p(0.68, if g == Glyph::Lock { 0.46 } else { 0.36 }));
            paint(window, pb.build(), color);
            dot(window, p(0.5, 0.66), 0.06 * s, color);
        }
        Glyph::Eye => {
            let mut pb = PathBuilder::stroke(px(w));
            let r = point(px(0.62 * s), px(0.62 * s));
            pb.move_to(p(0.06, 0.5));
            pb.arc_to(r, px(0.0), false, true, p(0.94, 0.5));
            pb.arc_to(r, px(0.0), false, true, p(0.06, 0.5));
            pb.close();
            paint(window, pb.build(), color);
            dot(window, p(0.5, 0.5), 0.13 * s, color);
        }
        Glyph::Close => {
            line(window, &[(0.28, 0.28), (0.72, 0.72)]);
            line(window, &[(0.72, 0.28), (0.28, 0.72)]);
        }
        Glyph::Plus => {
            line(window, &[(0.5, 0.2), (0.5, 0.8)]);
            line(window, &[(0.2, 0.5), (0.8, 0.5)]);
        }
        Glyph::ChevronDown => line(window, &[(0.26, 0.4), (0.5, 0.64), (0.74, 0.4)]),
        Glyph::ArrowOut => {
            line(window, &[(0.3, 0.7), (0.72, 0.28)]);
            line(window, &[(0.4, 0.28), (0.72, 0.28), (0.72, 0.6)]);
        }
        Glyph::Copy => {
            rect(window, p(0.34, 0.34), p(0.86, 0.86), 0.08 * s, w, color);
            line(
                window,
                &[(0.66, 0.2), (0.66, 0.14), (0.14, 0.14), (0.14, 0.66), (0.2, 0.66)],
            );
        }
        Glyph::Check => line(window, &[(0.2, 0.52), (0.42, 0.72), (0.8, 0.3)]),
        Glyph::Info => {
            let r = 0.42 * s;
            let mut pb = PathBuilder::stroke(px(w));
            let rr = point(px(r), px(r));
            pb.move_to(p(0.08, 0.5));
            pb.arc_to(rr, px(0.0), false, true, p(0.92, 0.5));
            pb.arc_to(rr, px(0.0), false, true, p(0.08, 0.5));
            pb.close();
            paint(window, pb.build(), color);
            line(window, &[(0.5, 0.46), (0.5, 0.72)]);
            dot(window, p(0.5, 0.31), 0.06 * s, color);
        }
        Glyph::Document => line(
            window,
            &[
                (0.22, 0.08),
                (0.6, 0.08),
                (0.8, 0.28),
                (0.8, 0.92),
                (0.22, 0.92),
                (0.22, 0.08),
            ],
        ),
    }
}

/// The app mark: a rounded tile with a `>_` prompt, painted from token colours.
pub(crate) fn logo(size: f32, tile: Hsla, edge: Hsla, mark: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let s = f32::from(b.size.width);
            let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
            let p = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
            window.paint_quad(
                gpui::fill(b, tile)
                    .corner_radii(px(0.22 * s))
                    .border_widths(px(1.0))
                    .border_color(edge),
            );
            let mut pb = PathBuilder::stroke(px((s / 14.0).max(1.5)));
            pb.move_to(p(0.26, 0.34));
            pb.line_to(p(0.44, 0.5));
            pb.line_to(p(0.26, 0.66));
            paint(window, pb.build(), mark);
            let mut pb = PathBuilder::stroke(px((s / 14.0).max(1.5)));
            pb.move_to(p(0.52, 0.68));
            pb.line_to(p(0.74, 0.68));
            paint(window, pb.build(), mark);
        },
    )
    .size(px(size))
    .flex_shrink_0()
}

fn rect(window: &mut Window, a: Point<Pixels>, b: Point<Pixels>, r: f32, w: f32, color: Hsla) {
    let (x0, y0, x1, y1) = (f32::from(a.x), f32::from(a.y), f32::from(b.x), f32::from(b.y));
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
    let rr = point(px(r), px(r));
    let mut pb = PathBuilder::stroke(px(w));
    pb.move_to(point(px(x0 + r), px(y0)));
    pb.line_to(point(px(x1 - r), px(y0)));
    pb.arc_to(rr, px(0.0), false, true, point(px(x1), px(y0 + r)));
    pb.line_to(point(px(x1), px(y1 - r)));
    pb.arc_to(rr, px(0.0), false, true, point(px(x1 - r), px(y1)));
    pb.line_to(point(px(x0 + r), px(y1)));
    pb.arc_to(rr, px(0.0), false, true, point(px(x0), px(y1 - r)));
    pb.line_to(point(px(x0), px(y0 + r)));
    pb.arc_to(rr, px(0.0), false, true, point(px(x0 + r), px(y0)));
    pb.close();
    paint(window, pb.build(), color);
}

fn dot(window: &mut Window, c: Point<Pixels>, r: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let rr = point(px(r), px(r));
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(cx - r), px(cy)));
    pb.arc_to(rr, px(0.0), false, true, point(px(cx + r), px(cy)));
    pb.arc_to(rr, px(0.0), false, true, point(px(cx - r), px(cy)));
    pb.close();
    paint(window, pb.build(), color);
}
