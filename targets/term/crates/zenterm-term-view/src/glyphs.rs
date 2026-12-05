//! Geometric glyphs: box drawing (U+2500–257F), block elements (U+2580–259F) and Powerline
//! separators (U+E0B0–E0BF) are drawn as quads and paths at exact cell bounds instead of font
//! glyphs, so TUI borders never gap or detach at any font size or DPI.
//!
//! [`shapes`] is pure: it returns cell-local geometry (origin = cell top-left, logical px)
//! snapped to the device-pixel grid; the renderer only translates and fills it.
use smallvec::SmallVec;

/// One filled primitive in cell-local logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Axis-aligned filled rectangle; `alpha` scales the glyph colour (shades).
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        alpha: f32,
    },
    /// Filled convex polygon.
    Polygon(Vec<(f32, f32)>),
    /// Stroked open polyline of `width`.
    Stroke { points: Vec<(f32, f32)>, width: f32 },
}

/// Shapes for one glyph.
pub type Shapes = SmallVec<[Shape; 6]>;

/// Cell size and device scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellGeom {
    pub w: f32,
    pub h: f32,
    pub scale: f32,
}

impl CellGeom {
    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }
    /// Light stroke: one logical pixel per ~16 px of cell height, at least one device pixel.
    pub fn light(&self) -> f32 {
        ((self.h / 16.0).round() * self.scale).max(1.0) / self.scale
    }
    fn heavy(&self) -> f32 {
        self.light() * 2.0
    }
    /// Snapped centre lines.
    fn center(&self) -> (f32, f32) {
        (self.snap(self.w / 2.0), self.snap(self.h / 2.0))
    }
}

/// `true` if `c` is drawn geometrically.
pub fn is_geometric(c: char) -> bool {
    matches!(c as u32, 0x2500..=0x259F | 0xE0B0..=0xE0BF)
}

/// Arm weights (left, right, up, down): 0 none, 1 light, 2 heavy, 3 double.
fn arms(c: char) -> Option<[u8; 4]> {
    // Each entry encodes L R U D as decimal digits, for U+2500 + index.
    const LINES: [u16; 76] = [
        1100, 2200, 11, 22, 0, 0, 0, 0, 0, 0, 0, 0, // 2500–250B (dashes handled separately)
        101, 201, 102, 202, 1001, 2001, 1002, 2002, // 250C–2513
        110, 210, 120, 220, 1010, 2010, 1020, 2020, // 2514–251B
        111, 211, 121, 112, 122, 221, 212, 222, // 251C–2523
        1011, 2011, 1021, 1012, 1022, 2021, 2012, 2022, // 2524–252B
        1101, 2101, 1201, 2201, 1102, 2102, 1202, 2202, // 252C–2533
        1110, 2110, 1210, 2210, 1120, 2120, 1220, 2220, // 2534–253B
        1111, 2111, 1211, 2211, 1121, 1112, 1122, 2121, // 253C–2543
        1221, 2112, 1212, 2221, 2212, 2122, 1222, 2222, // 2544–254B
    ];
    const DOUBLE: [u16; 29] = [
        3300, 33, 301, 103, 303, 3001, 1003, 3003, 310, 130, 330, 3010, 1030, 3030, 311, 133, 333, 3011,
        1033, 3033, 3301, 1103, 3303, 3310, 1130, 3330, 3311, 1133, 3333, // 2550–256C
    ];
    const HALF: [u16; 12] = [1000, 10, 100, 1, 2000, 20, 200, 2, 1200, 12, 2100, 21]; // 2574–257F
    let cp = c as u32;
    let code = match cp {
        0x2500..=0x254B => LINES[(cp - 0x2500) as usize],
        0x2550..=0x256C => DOUBLE[(cp - 0x2550) as usize],
        0x2574..=0x257F => HALF[(cp - 0x2574) as usize],
        _ => return None,
    };
    if code == 0 {
        return None;
    }
    let d = |div: u16| (code / div % 10) as u8;
    Some([d(1000), d(100), d(10), d(1)])
}

/// Geometry for `c` in a cell of `g`, or `None` if `c` is not geometric.
pub fn shapes(c: char, g: CellGeom) -> Option<Shapes> {
    let cp = c as u32;
    let mut out = Shapes::new();
    match cp {
        0x2504..=0x250B | 0x254C..=0x254F => dashes(cp, g, &mut out),
        0x256D..=0x2570 => arc(cp, g, &mut out),
        0x2571..=0x2573 => diagonals(cp, g, &mut out),
        0x2580..=0x259F => block(cp, g, &mut out),
        0xE0B0..=0xE0BF => powerline(cp, g, &mut out)?,
        _ => lines(arms(c)?, g, &mut out),
    }
    Some(out)
}

fn rect(out: &mut Shapes, x0: f32, y0: f32, x1: f32, y1: f32) {
    out.push(Shape::Rect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0.0),
        h: (y1 - y0).max(0.0),
        alpha: 1.0,
    });
}

/// Straight light/heavy/double arms meeting at the cell centre.
fn lines([l, r, u, d]: [u8; 4], g: CellGeom, out: &mut Shapes) {
    let (cx, cy) = g.center();
    let t1 = g.light();
    let gap = t1; // centre-to-centre half distance of a double line's two strokes
    let thick = |w: u8| match w {
        1 => t1,
        2 => g.heavy(),
        _ => 0.0,
    };
    let dbl_v = u == 3 || d == 3;
    let dbl_h = l == 3 || r == 3;
    // Horizontal arms.
    for (weight, left) in [(l, true), (r, false)] {
        match weight {
            1 | 2 => {
                let t = thick(weight);
                // Reach across the perpendicular stroke so joints fill; stop at the nearer
                // stroke of a double vertical.
                let reach = if dbl_v {
                    -gap + t1 / 2.0
                } else {
                    thick(u).max(thick(d)).max(t) / 2.0
                };
                let (x0, x1) = if left {
                    (0.0, cx + reach)
                } else {
                    (cx - reach, g.w)
                };
                let y0 = g.snap(cy - t / 2.0);
                rect(out, x0, y0, x1, y0 + t);
            }
            3 => {
                for (dy, side) in [(-gap, u), (gap, d)] {
                    let off = if side == 3 {
                        gap
                    } else if dbl_v {
                        -gap
                    } else {
                        0.0
                    };
                    let (x0, x1) = if left {
                        (0.0, cx - off + t1 / 2.0)
                    } else {
                        (cx + off - t1 / 2.0, g.w)
                    };
                    let y0 = g.snap(cy + dy - t1 / 2.0);
                    rect(out, x0, y0, x1, y0 + t1);
                }
            }
            _ => {}
        }
    }
    // Vertical arms.
    for (weight, up) in [(u, true), (d, false)] {
        match weight {
            1 | 2 => {
                let t = thick(weight);
                let reach = if dbl_h {
                    -gap + t1 / 2.0
                } else {
                    thick(l).max(thick(r)).max(t) / 2.0
                };
                let (y0, y1) = if up { (0.0, cy + reach) } else { (cy - reach, g.h) };
                let x0 = g.snap(cx - t / 2.0);
                rect(out, x0, y0, x0 + t, y1);
            }
            3 => {
                for (dx, side) in [(-gap, l), (gap, r)] {
                    let off = if side == 3 {
                        gap
                    } else if dbl_h {
                        -gap
                    } else {
                        0.0
                    };
                    let (y0, y1) = if up {
                        (0.0, cy - off + t1 / 2.0)
                    } else {
                        (cy + off - t1 / 2.0, g.h)
                    };
                    let x0 = g.snap(cx + dx - t1 / 2.0);
                    rect(out, x0, y0, x0 + t1, y1);
                }
            }
            _ => {}
        }
    }
}

/// Dashed lines: triple (2504–250B), quadruple, and double (254C–254F) dashes.
fn dashes(cp: u32, g: CellGeom, out: &mut Shapes) {
    let (count, heavy, vertical) = match cp {
        0x2504..=0x2507 => (3, cp % 2 == 1, cp >= 0x2506),
        0x2508..=0x250B => (4, cp % 2 == 1, cp >= 0x250A),
        _ => (2, cp % 2 == 1, cp >= 0x254E),
    };
    let t = if heavy { g.heavy() } else { g.light() };
    let (cx, cy) = g.center();
    let len = if vertical { g.h } else { g.w };
    let step = len / count as f32;
    for i in 0..count {
        let a = g.snap(i as f32 * step + step * 0.15);
        let b = g.snap((i + 1) as f32 * step - step * 0.15);
        if vertical {
            let x0 = g.snap(cx - t / 2.0);
            rect(out, x0, a, x0 + t, b);
        } else {
            let y0 = g.snap(cy - t / 2.0);
            rect(out, a, y0, b, y0 + t);
        }
    }
}

/// Rounded corners ╭╮╯╰: straight stubs joined by a quarter circle, stroked along the same
/// centre lines the straight box glyphs use so they join seamlessly.
fn arc(cp: u32, g: CellGeom, out: &mut Shapes) {
    let t = g.light();
    let (cx, cy) = g.center();
    let vc = g.snap(cx - t / 2.0) + t / 2.0;
    let hc = g.snap(cy - t / 2.0) + t / 2.0;
    let r = (g.w.min(g.h) / 2.0).floor();
    let (sx, sy) = match cp {
        0x256D => (1.0, 1.0),   // ╭ down and right
        0x256E => (-1.0, 1.0),  // ╮ down and left
        0x256F => (-1.0, -1.0), // ╯ up and left
        _ => (1.0, -1.0),       // ╰ up and right
    };
    let edge_x = if sx > 0.0 { g.w } else { 0.0 };
    let edge_y = if sy > 0.0 { g.h } else { 0.0 };
    let (ox, oy) = (vc + sx * r, hc + sy * r); // arc centre
    const STEPS: usize = 12;
    let mut pts = Vec::with_capacity(STEPS + 3);
    pts.push((edge_x, hc));
    for i in 0..=STEPS {
        let a = std::f32::consts::FRAC_PI_2 * (STEPS - i) as f32 / STEPS as f32;
        pts.push((ox - sx * r * a.cos(), oy - sy * r * a.sin()));
    }
    pts.push((vc, edge_y));
    out.push(Shape::Stroke {
        points: pts,
        width: t,
    });
}

fn diagonals(cp: u32, g: CellGeom, out: &mut Shapes) {
    let t = g.light();
    if cp != 0x2572 {
        out.push(Shape::Stroke {
            points: vec![(0.0, g.h), (g.w, 0.0)],
            width: t,
        });
    }
    if cp != 0x2571 {
        out.push(Shape::Stroke {
            points: vec![(0.0, 0.0), (g.w, g.h)],
            width: t,
        });
    }
}

/// Block elements: eighths, halves, shades and quadrants.
fn block(cp: u32, g: CellGeom, out: &mut Shapes) {
    let (w, h) = (g.w, g.h);
    let sx = |f: f32| g.snap(w * f);
    let sy = |f: f32| g.snap(h * f);
    let (cx, cy) = g.center();
    match cp {
        0x2580 => rect(out, 0.0, 0.0, w, cy),
        0x2581..=0x2587 => rect(out, 0.0, sy(1.0 - (cp - 0x2580) as f32 / 8.0), w, h),
        0x2588 => rect(out, 0.0, 0.0, w, h),
        0x2589..=0x258F => rect(out, 0.0, 0.0, sx((0x2590 - cp) as f32 / 8.0), h),
        0x2590 => rect(out, cx, 0.0, w, h),
        0x2591..=0x2593 => out.push(Shape::Rect {
            x: 0.0,
            y: 0.0,
            w,
            h,
            alpha: (cp - 0x2590) as f32 * 0.25,
        }),
        0x2594 => rect(out, 0.0, 0.0, w, sy(0.125)),
        0x2595 => rect(out, sx(0.875), 0.0, w, h),
        _ => {
            // Quadrants: bits UL, UR, LL, LR.
            const Q: [u8; 10] = [
                0b0010, 0b0001, 0b1000, 0b1011, 0b1001, 0b1110, 0b1101, 0b0100, 0b0110, 0b0111,
            ];
            let bits = Q[(cp - 0x2596) as usize];
            let quads = [
                (0.0, 0.0, cx, cy),
                (cx, 0.0, w, cy),
                (0.0, cy, cx, h),
                (cx, cy, w, h),
            ];
            for (i, (x0, y0, x1, y1)) in quads.into_iter().enumerate() {
                if bits & (0b1000 >> i) != 0 {
                    rect(out, x0, y0, x1, y1);
                }
            }
        }
    }
}

fn half_circle(g: CellGeom, right: bool) -> Vec<(f32, f32)> {
    const STEPS: usize = 16;
    let r = g.h / 2.0;
    let rx = g.w.min(r);
    (0..=STEPS)
        .map(|i| {
            let a = std::f32::consts::PI * i as f32 / STEPS as f32 - std::f32::consts::FRAC_PI_2;
            let x = rx * a.cos();
            (if right { x } else { g.w - x }, r + r * a.sin())
        })
        .collect()
}

/// Powerline separators (U+E0B0–E0B7) and corner triangles (U+E0B8–E0BF, even code points).
fn powerline(cp: u32, g: CellGeom, out: &mut Shapes) -> Option<()> {
    let (w, h) = (g.w, g.h);
    let t = g.light();
    match cp {
        0xE0B0 => out.push(Shape::Polygon(vec![(0.0, 0.0), (w, h / 2.0), (0.0, h)])),
        0xE0B1 => out.push(Shape::Stroke {
            points: vec![(0.0, 0.0), (w - t, h / 2.0), (0.0, h)],
            width: t,
        }),
        0xE0B2 => out.push(Shape::Polygon(vec![(w, 0.0), (0.0, h / 2.0), (w, h)])),
        0xE0B3 => out.push(Shape::Stroke {
            points: vec![(w, 0.0), (t, h / 2.0), (w, h)],
            width: t,
        }),
        0xE0B4 => out.push(Shape::Polygon(half_circle(g, true))),
        0xE0B5 => out.push(Shape::Stroke {
            points: half_circle(g, true),
            width: t,
        }),
        0xE0B6 => out.push(Shape::Polygon(half_circle(g, false))),
        0xE0B7 => out.push(Shape::Stroke {
            points: half_circle(g, false),
            width: t,
        }),
        0xE0B8 => out.push(Shape::Polygon(vec![(0.0, 0.0), (w, h), (0.0, h)])),
        0xE0BA => out.push(Shape::Polygon(vec![(w, 0.0), (w, h), (0.0, h)])),
        0xE0BC => out.push(Shape::Polygon(vec![(0.0, 0.0), (w, 0.0), (0.0, h)])),
        0xE0BE => out.push(Shape::Polygon(vec![(0.0, 0.0), (w, 0.0), (w, h)])),
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const G1: CellGeom = CellGeom {
        w: 8.0,
        h: 16.0,
        scale: 1.0,
    };
    const G2: CellGeom = CellGeom {
        w: 7.8,
        h: 16.0,
        scale: 2.0,
    };

    fn rects(s: &Shapes) -> Vec<(f32, f32, f32, f32)> {
        s.iter()
            .filter_map(|s| match s {
                Shape::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect()
    }

    /// Union of rect extents.
    fn extent(s: &Shapes) -> (f32, f32, f32, f32) {
        rects(s)
            .iter()
            .fold((f32::MAX, f32::MAX, 0.0f32, 0.0f32), |a, r| {
                (a.0.min(r.0), a.1.min(r.1), a.2.max(r.0 + r.2), a.3.max(r.1 + r.3))
            })
    }

    #[test]
    fn box_drawing_geometry() {
        for g in [G1, G2] {
            // ─ spans the full cell width at the snapped centre, one light stroke thick.
            let h = shapes('─', g).expect("geometric");
            let (x0, _, x1, _) = extent(&h);
            assert_eq!((x0, x1), (0.0, g.w), "─ touches both cell edges");
            for (_, y, _, t) in rects(&h) {
                assert_eq!(t, g.light());
                assert_eq!((y * g.scale).fract(), 0.0, "snapped to device pixels");
            }
            // │ spans the full cell height.
            let v = shapes('│', g).expect("geometric");
            let (_, y0, _, y1) = extent(&v);
            assert_eq!((y0, y1), (0.0, g.h));
            // ┼ reaches all four edges; ┌ only right and bottom.
            assert_eq!(extent(&shapes('┼', g).expect("cross")), (0.0, 0.0, g.w, g.h));
            let (x0, y0, x1, y1) = extent(&shapes('┌', g).expect("corner"));
            assert!(x0 > 0.0 && y0 > 0.0 && x1 == g.w && y1 == g.h);
            // ━ is twice as thick as ─.
            let heavy = rects(&shapes('━', g).expect("heavy"));
            assert!(heavy.iter().all(|r| r.3 == 2.0 * g.light()));
            // ═ is two parallel strokes spanning the width.
            let dbl = rects(&shapes('═', g).expect("double"));
            assert!(dbl.len() >= 2);
            assert!(
                dbl.iter()
                    .map(|r| (r.1 * 100.0) as i64)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    == 2
            );
            // Blocks fill exact bounds.
            assert_eq!(rects(&shapes('█', g).expect("full")), vec![(0.0, 0.0, g.w, g.h)]);
            let (_, top, _, bottom) = extent(&shapes('▄', g).expect("lower half"));
            assert_eq!((top, bottom), (g.snap(g.h / 2.0), g.h));
            // Powerline arrow is a triangle on the cell bounds.
            let pl = shapes('\u{E0B0}', g).expect("powerline");
            assert_eq!(
                pl[0],
                Shape::Polygon(vec![(0.0, 0.0), (g.w, g.h / 2.0), (0.0, g.h)])
            );
            // Rounded corner ends on the cell edges.
            let Shape::Stroke { points, .. } = &shapes('╭', g).expect("arc")[0] else {
                panic!("arc is a stroke")
            };
            assert_eq!(points.first().map(|p| p.0), Some(g.w));
            assert_eq!(points.last().map(|p| p.1), Some(g.h));
        }
        assert!(shapes('a', G1).is_none());
        assert!(!is_geometric('中'));
        assert!(is_geometric('╬') && is_geometric('\u{E0B2}'));
    }

    #[test]
    fn shades_and_quadrants() {
        let s = shapes('▒', G1).expect("shade");
        assert!(matches!(s[0], Shape::Rect { alpha, .. } if (alpha - 0.5).abs() < 1e-6));
        assert_eq!(
            rects(&shapes('▚', G1).expect("quad")),
            vec![(0.0, 0.0, 4.0, 8.0), (4.0, 8.0, 4.0, 8.0)]
        );
        assert_eq!(shapes('┄', G1).expect("dash").len(), 3);
        assert_eq!(shapes('┋', G1).expect("dash").len(), 4);
    }
}
