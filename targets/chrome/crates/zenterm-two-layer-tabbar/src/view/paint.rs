//! Vector painting: the connected active-tab silhouette, the `└` connector, and the small
//! glyphs (close, plus, chevron, kind icons) drawn as strokes for pixel exactness instead
//! of font glyphs.

use gpui::{Bounds, Hsla, Path, PathBuilder, Pixels, Window, point, px};

/// Paint a path, logging (never panicking) if tessellation fails.
fn paint(window: &mut Window, path: Result<Path<Pixels>, impl std::fmt::Display>, color: Hsla) {
    match path {
        Ok(p) => window.paint_path(p, color),
        Err(e) => tracing::debug!(error = %e, "tabbar path tessellation failed"),
    }
}

/// The Chrome active-tab silhouette: `radius` top corners, square sides, and an inverse
/// `flare` foot on both sides that melts into the surface below.
///
/// `b` is the tab body (without flares); the foot sits on `b.bottom()`.
pub fn silhouette(window: &mut Window, b: Bounds<Pixels>, radius: f32, flare: f32, color: Hsla) {
    let path = silhouette_path(b, radius, flare, PathBuilder::fill());
    paint(window, path, color);
}

/// Stroke along the silhouette's top and sides (stops above the flares), used for the
/// `hairline.strong` accent that defines the active tab against a light rail.
pub fn silhouette_outline(
    window: &mut Window,
    b: Bounds<Pixels>,
    radius: f32,
    flare: f32,
    width: f32,
    color: Hsla,
) {
    let (x0, x1, y0, yb) = edges(b);
    let half = width / 2.0;
    let (x0, x1, y0) = (x0 + half, x1 - half, y0 + half);
    let r = radius.min((x1 - x0) / 2.0).max(0.0);
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(x0 - flare), px(yb - half)));
    pb.arc_to(
        point(px(flare), px(flare)),
        px(0.0),
        false,
        false,
        point(px(x0), px(yb - flare)),
    );
    pb.line_to(point(px(x0), px(y0 + r)));
    pb.arc_to(
        point(px(r), px(r)),
        px(0.0),
        false,
        true,
        point(px(x0 + r), px(y0)),
    );
    pb.line_to(point(px(x1 - r), px(y0)));
    pb.arc_to(
        point(px(r), px(r)),
        px(0.0),
        false,
        true,
        point(px(x1), px(y0 + r)),
    );
    pb.line_to(point(px(x1), px(yb - flare)));
    pb.arc_to(
        point(px(flare), px(flare)),
        px(0.0),
        false,
        false,
        point(px(x1 + flare), px(yb - half)),
    );
    paint(window, pb.build(), color);
}

fn edges(b: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (
        f32::from(b.origin.x),
        f32::from(b.origin.x + b.size.width),
        f32::from(b.origin.y),
        f32::from(b.origin.y + b.size.height),
    )
}

fn silhouette_path(
    b: Bounds<Pixels>,
    radius: f32,
    flare: f32,
    mut pb: PathBuilder,
) -> Result<Path<Pixels>, impl std::fmt::Display> {
    let (x0, x1, y0, yb) = edges(b);
    let r = radius.min((x1 - x0) / 2.0).max(0.0);
    pb.move_to(point(px(x0 - flare), px(yb)));
    // Left flare: concave quarter circle up into the tab side.
    pb.arc_to(
        point(px(flare), px(flare)),
        px(0.0),
        false,
        false,
        point(px(x0), px(yb - flare)),
    );
    pb.line_to(point(px(x0), px(y0 + r)));
    pb.arc_to(
        point(px(r), px(r)),
        px(0.0),
        false,
        true,
        point(px(x0 + r), px(y0)),
    );
    pb.line_to(point(px(x1 - r), px(y0)));
    pb.arc_to(
        point(px(r), px(r)),
        px(0.0),
        false,
        true,
        point(px(x1), px(y0 + r)),
    );
    pb.line_to(point(px(x1), px(yb - flare)));
    pb.arc_to(
        point(px(flare), px(flare)),
        px(0.0),
        false,
        false,
        point(px(x1 + flare), px(yb)),
    );
    pb.close();
    pb.build()
}

/// `└` connector: a vertical stroke from the strip top at `x` down to `mid_y`, a 4 px
/// rounded elbow, and a short arm to `x + arm`.
pub fn connector(
    window: &mut Window,
    origin: gpui::Point<Pixels>,
    x: f32,
    mid_y: f32,
    arm: f32,
    width: f32,
    color: Hsla,
) {
    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let x = ox + x;
    let r = 4.0_f32.min(arm).min(mid_y);
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(x), px(oy)));
    pb.line_to(point(px(x), px(oy + mid_y - r)));
    pb.arc_to(
        point(px(r), px(r)),
        px(0.0),
        false,
        false,
        point(px(x + r), px(oy + mid_y)),
    );
    pb.line_to(point(px(x + arm), px(oy + mid_y)));
    paint(window, pb.build(), color);
}

/// A crisp `×` of side `size` centred in `b`.
pub fn cross(window: &mut Window, b: Bounds<Pixels>, size: f32, width: f32, color: Hsla) {
    let c = b.center();
    let (cx, cy, h) = (f32::from(c.x), f32::from(c.y), size / 2.0);
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(cx - h), px(cy - h)));
    pb.line_to(point(px(cx + h), px(cy + h)));
    pb.move_to(point(px(cx + h), px(cy - h)));
    pb.line_to(point(px(cx - h), px(cy + h)));
    paint(window, pb.build(), color);
}

/// A `+` of side `size` centred in `b`.
pub fn plus(window: &mut Window, b: Bounds<Pixels>, size: f32, width: f32, color: Hsla) {
    let c = b.center();
    let (cx, cy, h) = (f32::from(c.x), f32::from(c.y), size / 2.0);
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(cx - h), px(cy)));
    pb.line_to(point(px(cx + h), px(cy)));
    pb.move_to(point(px(cx), px(cy - h)));
    pb.line_to(point(px(cx), px(cy + h)));
    paint(window, pb.build(), color);
}

/// A small downward chevron `▾` of width `size` centred in `b`.
pub fn chevron_down(window: &mut Window, b: Bounds<Pixels>, size: f32, width: f32, color: Hsla) {
    let c = b.center();
    let (cx, cy, h) = (f32::from(c.x), f32::from(c.y), size / 2.0);
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(cx - h), px(cy - h / 2.0)));
    pb.line_to(point(px(cx), px(cy + h / 2.0)));
    pb.line_to(point(px(cx + h), px(cy - h / 2.0)));
    paint(window, pb.build(), color);
}

/// Layer-2 kind icons on a 12 px grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// `Main`: a small house (the workspace root).
    Home,
    /// `TermTab`: a `>_` prompt.
    Prompt,
    /// A branch fork (available for pills / menus).
    Branch,
    /// `GitWorktree`: a folder (the worktree checkout; the `⎇` pill names its branch).
    Folder,
}

/// Paint `icon` scaled into `b` (designed on a 12 × 12 grid).
pub fn icon(window: &mut Window, b: Bounds<Pixels>, icon: Icon, width: f32, color: Hsla) {
    let ox = f32::from(b.origin.x);
    let oy = f32::from(b.origin.y);
    let s = f32::from(b.size.width.min(b.size.height)) / 12.0;
    let p = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
    let mut pb = PathBuilder::stroke(px(width));
    match icon {
        Icon::Home => {
            pb.move_to(p(1.5, 6.0));
            pb.line_to(p(6.0, 2.0));
            pb.line_to(p(10.5, 6.0));
            pb.move_to(p(3.0, 5.0));
            pb.line_to(p(3.0, 10.5));
            pb.line_to(p(9.0, 10.5));
            pb.line_to(p(9.0, 5.0));
        }
        Icon::Prompt => {
            pb.move_to(p(2.0, 3.0));
            pb.line_to(p(5.5, 6.25));
            pb.line_to(p(2.0, 9.5));
            pb.move_to(p(6.5, 9.75));
            pb.line_to(p(10.5, 9.75));
        }
        Icon::Folder => {
            pb.move_to(p(1.5, 3.0));
            pb.line_to(p(4.75, 3.0));
            pb.line_to(p(6.0, 4.5));
            pb.line_to(p(10.5, 4.5));
            pb.line_to(p(10.5, 10.0));
            pb.line_to(p(1.5, 10.0));
            pb.close();
        }
        Icon::Branch => {
            pb.move_to(p(3.5, 1.5));
            pb.line_to(p(3.5, 10.5));
            pb.move_to(p(3.5, 8.5));
            pb.curve_to(p(8.5, 5.0), p(8.5, 8.0));
            pb.line_to(p(8.5, 3.5));
        }
    }
    paint(window, pb.build(), color);
    if icon == Icon::Branch {
        // Node dots at the branch tips.
        for (x, y) in [(3.5, 1.75), (3.5, 10.25), (8.5, 2.75)] {
            dot(window, p(x, y), 1.4 * s, color);
        }
    }
}

/// A filled circle of radius `r` centred at `c`.
pub fn dot(window: &mut Window, c: gpui::Point<Pixels>, r: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(cx + r), px(cy)));
    pb.arc_to(
        point(px(r), px(r)),
        px(0.0),
        false,
        true,
        point(px(cx - r), px(cy)),
    );
    pb.arc_to(
        point(px(r), px(r)),
        px(0.0),
        false,
        true,
        point(px(cx + r), px(cy)),
    );
    pb.close();
    paint(window, pb.build(), color);
}
