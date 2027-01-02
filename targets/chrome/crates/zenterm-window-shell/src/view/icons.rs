//! Small vector icons for the widget rail and pane headers, stroked as paths for pixel
//! exactness (no icon font). Every icon is drawn in a square box of side `s`.

use gpui::{Bounds, Canvas, Hsla, Path, PathBuilder, Pixels, Styled, Window, canvas, point, px};
use zenterm_view_api::view_kind;

/// Icon shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Terminal,
    Folder,
    Document,
    Gauge,
    List,
    Gear,
    Unknown,
    ChevronLeft,
    ChevronRight,
    Close,
    Pin,
    /// AGY-style pane thumbtack pin (`CHR-026`).
    Thumbtack,
    /// Pane minimize dash (`CHR-026`).
    Minimize,
    /// Pane archive box (`v1.8.4-fix`): move pane to the minimized `Archived` TAB.
    Archive,
    /// Right-rail Call-for-Grid `#` icon (`CHR-026`).
    GridCall,
    /// Right-rail One-Click Optimize Bento Grid icon (`CHR-026`).
    LayoutGrid,
    /// Light theme (shown in dark mode: "switch to light").
    Sun,
    /// Dark theme (shown in light mode: "switch to dark").
    Moon,
    /// Vault Hosts rack icon (`V15` §2.4).
    Server,
    /// Port Forwarding tunnels icon (`V15` §2.4).
    Arrows,
    /// Snippets & Multi-Host runner icon (`V15` §3.3).
    Code,
    /// Broadcast Input active indicator (`V15` §3.3).
    Radio,
}

impl Icon {
    /// Icon for a widget `icon` name from `widgets.toml`, falling back to the view kind.
    pub fn for_widget(icon: &str, view: &str) -> Self {
        match icon {
            "terminal" => Icon::Terminal,
            "folder" | "files" => Icon::Folder,
            "gauge" | "sysinfo" => Icon::Gauge,
            "list" | "processes" => Icon::List,
            "gear" | "settings" => Icon::Gear,
            "document" | "file" => Icon::Document,
            "server" | "hosts" => Icon::Server,
            "arrows" | "tunnels" => Icon::Arrows,
            "code" | "snippets" => Icon::Code,
            "radio" | "broadcast" => Icon::Radio,
            _ => Icon::for_kind(view),
        }
    }

    /// Icon for a block view kind.
    pub fn for_kind(kind: &str) -> Self {
        match kind {
            view_kind::TERM => Icon::Terminal,
            view_kind::FILES => Icon::Folder,
            view_kind::PREVIEW => Icon::Document,
            view_kind::SYSINFO => Icon::Gauge,
            view_kind::PROCESSES => Icon::List,
            view_kind::HOSTS => Icon::Server,
            view_kind::TUNNELS => Icon::Arrows,
            view_kind::SNIPPETS => Icon::Code,
            crate::view::SETTINGS_KIND => Icon::Gear,
            _ => Icon::Unknown,
        }
    }
}

/// An element painting `icon` at `size` px in `color`.
pub(crate) fn icon(icon: Icon, size: f32, color: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| paint_icon(window, icon, b, color),
    )
    .size(px(size))
    .flex_shrink_0()
}

fn paint(window: &mut Window, path: Result<Path<Pixels>, impl std::fmt::Display>, color: Hsla) {
    match path {
        Ok(p) => window.paint_path(p, color),
        Err(e) => tracing::debug!(error = %e, "icon tessellation failed"),
    }
}

/// Paint `icon` into `b` (a square).
pub(crate) fn paint_icon(window: &mut Window, icon: Icon, b: Bounds<Pixels>, color: Hsla) {
    let s = f32::from(b.size.width.min(b.size.height));
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    // Unit coordinates (0..1) → pixels.
    let p = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
    let w = (s / 11.0).clamp(1.0, 1.6);
    let stroke = || PathBuilder::stroke(px(w));
    match icon {
        Icon::Terminal => {
            rounded_rect(window, p(0.06, 0.14), p(0.94, 0.86), 0.14 * s, w, color);
            let mut pb = stroke();
            pb.move_to(p(0.25, 0.36));
            pb.line_to(p(0.42, 0.5));
            pb.line_to(p(0.25, 0.64));
            paint(window, pb.build(), color);
            let mut pb = stroke();
            pb.move_to(p(0.5, 0.66));
            pb.line_to(p(0.74, 0.66));
            paint(window, pb.build(), color);
        }
        Icon::Folder => {
            let mut pb = stroke();
            pb.move_to(p(0.06, 0.82));
            pb.line_to(p(0.06, 0.2));
            pb.line_to(p(0.38, 0.2));
            pb.line_to(p(0.48, 0.32));
            pb.line_to(p(0.94, 0.32));
            pb.line_to(p(0.94, 0.82));
            pb.close();
            paint(window, pb.build(), color);
            let mut pb = stroke();
            pb.move_to(p(0.06, 0.44));
            pb.line_to(p(0.94, 0.44));
            paint(window, pb.build(), color);
        }
        Icon::Document => {
            let mut pb = stroke();
            pb.move_to(p(0.2, 0.06));
            pb.line_to(p(0.6, 0.06));
            pb.line_to(p(0.82, 0.28));
            pb.line_to(p(0.82, 0.94));
            pb.line_to(p(0.2, 0.94));
            pb.close();
            paint(window, pb.build(), color);
            for y in [0.5, 0.68] {
                let mut pb = stroke();
                pb.move_to(p(0.34, y));
                pb.line_to(p(0.68, y));
                paint(window, pb.build(), color);
            }
        }
        Icon::Gauge => {
            let mut pb = stroke();
            pb.move_to(p(0.08, 0.72));
            pb.arc_to(
                point(px(0.42 * s), px(0.42 * s)),
                px(0.0),
                false,
                true,
                p(0.92, 0.72),
            );
            paint(window, pb.build(), color);
            let mut pb = stroke();
            pb.move_to(p(0.5, 0.72));
            pb.line_to(p(0.7, 0.42));
            paint(window, pb.build(), color);
            dot(window, p(0.5, 0.72), 0.08 * s, color);
        }
        Icon::List => {
            for y in [0.24, 0.5, 0.76] {
                dot(window, p(0.14, y), 0.07 * s, color);
                let mut pb = stroke();
                pb.move_to(p(0.32, y));
                pb.line_to(p(0.92, y));
                paint(window, pb.build(), color);
            }
        }
        Icon::Gear => {
            circle(window, p(0.5, 0.5), 0.17 * s, w, color);
            circle(window, p(0.5, 0.5), 0.33 * s, w, color);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (c, sn) = (a.cos(), a.sin());
                let mut pb = PathBuilder::stroke(px(w * 1.6));
                pb.move_to(p(0.5 + 0.33 * c, 0.5 + 0.33 * sn));
                pb.line_to(p(0.5 + 0.46 * c, 0.5 + 0.46 * sn));
                paint(window, pb.build(), color);
            }
        }
        Icon::Unknown => {
            let mut pb = stroke().dash_array(&[px(2.0), px(2.0)]);
            pb.move_to(p(0.1, 0.1));
            pb.line_to(p(0.9, 0.1));
            pb.line_to(p(0.9, 0.9));
            pb.line_to(p(0.1, 0.9));
            pb.close();
            paint(window, pb.build(), color);
        }
        Icon::ChevronLeft | Icon::ChevronRight => {
            let (a, b2) = if icon == Icon::ChevronLeft {
                (0.62, 0.38)
            } else {
                (0.38, 0.62)
            };
            let mut pb = stroke();
            pb.move_to(p(a, 0.22));
            pb.line_to(p(b2, 0.5));
            pb.line_to(p(a, 0.78));
            paint(window, pb.build(), color);
        }
        Icon::Sun => {
            circle(window, p(0.5, 0.5), 0.18 * s, w, color);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (c, sn) = (a.cos(), a.sin());
                let mut pb = stroke();
                pb.move_to(p(0.5 + 0.31 * c, 0.5 + 0.31 * sn));
                pb.line_to(p(0.5 + 0.44 * c, 0.5 + 0.44 * sn));
                paint(window, pb.build(), color);
            }
        }
        Icon::Moon => {
            // A crescent: the outer arc round the left side, the inner arc back.
            let mut pb = stroke();
            pb.move_to(p(0.6, 0.16));
            pb.arc_to(
                point(px(0.36 * s), px(0.36 * s)),
                px(0.0),
                true,
                false,
                p(0.6, 0.84),
            );
            pb.arc_to(
                point(px(0.4 * s), px(0.4 * s)),
                px(0.0),
                false,
                true,
                p(0.6, 0.16),
            );
            pb.close();
            paint(window, pb.build(), color);
        }
        Icon::Close => {
            for (a, b2) in [((0.25, 0.25), (0.75, 0.75)), ((0.75, 0.25), (0.25, 0.75))] {
                let mut pb = stroke();
                pb.move_to(p(a.0, a.1));
                pb.line_to(p(b2.0, b2.1));
                paint(window, pb.build(), color);
            }
        }
        Icon::Pin => {
            // A "dock into the tree" glyph: arrow into a bar on the right.
            let mut pb = stroke();
            pb.move_to(p(0.12, 0.5));
            pb.line_to(p(0.66, 0.5));
            pb.move_to(p(0.46, 0.3));
            pb.line_to(p(0.66, 0.5));
            pb.line_to(p(0.46, 0.7));
            pb.move_to(p(0.86, 0.18));
            pb.line_to(p(0.86, 0.82));
            paint(window, pb.build(), color);
        }
        Icon::Thumbtack => {
            // Slanted thumbtack head, collar, and needle (`CHR-026`).
            let mut pb = stroke();
            pb.move_to(p(0.60, 0.14));
            pb.line_to(p(0.86, 0.40));
            pb.move_to(p(0.66, 0.20));
            pb.line_to(p(0.44, 0.42));
            pb.move_to(p(0.80, 0.34));
            pb.line_to(p(0.58, 0.56));
            pb.move_to(p(0.32, 0.38));
            pb.line_to(p(0.62, 0.68));
            pb.move_to(p(0.46, 0.54));
            pb.line_to(p(0.16, 0.84));
            paint(window, pb.build(), color);
        }
        Icon::Minimize => {
            let mut pb = stroke();
            pb.move_to(p(0.20, 0.56));
            pb.line_to(p(0.80, 0.56));
            paint(window, pb.build(), color);
        }
        Icon::Archive => {
            // Crisp archive box: top lid bar + lower box + centered handle slot.
            rounded_rect(window, p(0.10, 0.14), p(0.90, 0.36), 0.06 * s, w, color);
            rounded_rect(window, p(0.16, 0.36), p(0.84, 0.86), 0.06 * s, w, color);
            let mut pb = stroke();
            pb.move_to(p(0.38, 0.56));
            pb.line_to(p(0.62, 0.56));
            paint(window, pb.build(), color);
        }
        Icon::GridCall => {
            // Crisp `#` grid-summon icon (`CHR-026`).
            let mut pb = stroke();
            pb.move_to(p(0.36, 0.16));
            pb.line_to(p(0.28, 0.84));
            pb.move_to(p(0.72, 0.16));
            pb.line_to(p(0.64, 0.84));
            pb.move_to(p(0.16, 0.36));
            pb.line_to(p(0.84, 0.36));
            pb.move_to(p(0.14, 0.64));
            pb.line_to(p(0.82, 0.64));
            paint(window, pb.build(), color);
        }
        Icon::LayoutGrid => {
            // 2x2 Bento grid optimize glyph (`CHR-026`).
            rounded_rect(window, p(0.10, 0.10), p(0.44, 0.44), 0.06 * s, w, color);
            rounded_rect(window, p(0.56, 0.10), p(0.90, 0.44), 0.06 * s, w, color);
            rounded_rect(window, p(0.10, 0.56), p(0.44, 0.90), 0.06 * s, w, color);
            rounded_rect(window, p(0.56, 0.56), p(0.90, 0.90), 0.06 * s, w, color);
        }
        Icon::Server => {
            rounded_rect(window, p(0.12, 0.14), p(0.88, 0.44), 0.08 * s, w, color);
            rounded_rect(window, p(0.12, 0.56), p(0.88, 0.86), 0.08 * s, w, color);
            dot(window, p(0.28, 0.29), 0.05 * s, color);
            dot(window, p(0.28, 0.71), 0.05 * s, color);
            for y in [0.29, 0.71] {
                let mut pb = stroke();
                pb.move_to(p(0.44, y));
                pb.line_to(p(0.74, y));
                paint(window, pb.build(), color);
            }
        }
        Icon::Arrows => {
            let mut pb = stroke();
            pb.move_to(p(0.16, 0.34));
            pb.line_to(p(0.84, 0.34));
            pb.move_to(p(0.66, 0.18));
            pb.line_to(p(0.84, 0.34));
            pb.line_to(p(0.66, 0.50));
            paint(window, pb.build(), color);
            let mut pb = stroke();
            pb.move_to(p(0.84, 0.66));
            pb.line_to(p(0.16, 0.66));
            pb.move_to(p(0.34, 0.50));
            pb.line_to(p(0.16, 0.66));
            pb.line_to(p(0.34, 0.82));
            paint(window, pb.build(), color);
        }
        Icon::Code => {
            let mut pb = stroke();
            pb.move_to(p(0.34, 0.24));
            pb.line_to(p(0.12, 0.50));
            pb.line_to(p(0.34, 0.76));
            paint(window, pb.build(), color);
            let mut pb = stroke();
            pb.move_to(p(0.66, 0.24));
            pb.line_to(p(0.88, 0.50));
            pb.line_to(p(0.66, 0.76));
            paint(window, pb.build(), color);
            let mut pb = stroke();
            pb.move_to(p(0.56, 0.20));
            pb.line_to(p(0.44, 0.80));
            paint(window, pb.build(), color);
        }
        Icon::Radio => {
            dot(window, p(0.5, 0.5), 0.11 * s, color);
            circle(window, p(0.5, 0.5), 0.26 * s, w, color);
            circle(window, p(0.5, 0.5), 0.42 * s, w, color);
        }
    }
}

fn rounded_rect(
    window: &mut Window,
    a: gpui::Point<Pixels>,
    b: gpui::Point<Pixels>,
    r: f32,
    w: f32,
    color: Hsla,
) {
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

fn circle(window: &mut Window, c: gpui::Point<Pixels>, r: f32, w: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let rr = point(px(r), px(r));
    let mut pb = PathBuilder::stroke(px(w));
    pb.move_to(point(px(cx - r), px(cy)));
    pb.arc_to(rr, px(0.0), false, true, point(px(cx + r), px(cy)));
    pb.arc_to(rr, px(0.0), false, true, point(px(cx - r), px(cy)));
    pb.close();
    paint(window, pb.build(), color);
}

fn dot(window: &mut Window, c: gpui::Point<Pixels>, r: f32, color: Hsla) {
    let (cx, cy) = (f32::from(c.x), f32::from(c.y));
    let rr = point(px(r), px(r));
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(cx - r), px(cy)));
    pb.arc_to(rr, px(0.0), false, true, point(px(cx + r), px(cy)));
    pb.arc_to(rr, px(0.0), false, true, point(px(cx - r), px(cy)));
    pb.close();
    paint(window, pb.build(), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_icons_resolve_by_name_then_kind() {
        assert_eq!(Icon::for_widget("terminal", "x"), Icon::Terminal);
        assert_eq!(Icon::for_widget("", view_kind::FILES), Icon::Folder);
        assert_eq!(Icon::for_widget("bogus", view_kind::PROCESSES), Icon::List);
        assert_eq!(Icon::for_widget("", "nope"), Icon::Unknown);
        assert_eq!(Icon::for_kind(crate::view::SETTINGS_KIND), Icon::Gear);
    }
}
