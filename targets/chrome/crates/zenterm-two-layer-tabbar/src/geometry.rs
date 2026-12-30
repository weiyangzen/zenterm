//! Headless tab-strip geometry: sizing, overflow, scroll reveal, drag targets, easing.
//!
//! Everything here is pure `f32` math in logical pixels so it can be unit-tested and
//! reused by both strips (canon R-02: one strip, per-layer token sets).

/// Horizontal placement of one tab inside its strip (strip-local, before scrolling).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabGeom {
    /// Leading edge.
    pub x: f32,
    /// Width.
    pub w: f32,
}

impl TabGeom {
    /// Trailing edge.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// Horizontal centre.
    pub fn center(&self) -> f32 {
        self.x + self.w / 2.0
    }
}

/// Lay out tabs left to right.
///
/// Each tab gets its natural width (`label_widths[i]`, the full intrinsic content width)
/// clamped to `[min_w, max_w]`; tabs are separated by `gap`. Tabs never shrink below
/// `min_w`: when the total exceeds `available` the strip scrolls instead (canon R-05), and
/// the second return value is `true`.
pub fn layout_tabs(
    label_widths: &[f32],
    available: f32,
    min_w: f32,
    max_w: f32,
    gap: f32,
) -> (Vec<TabGeom>, bool) {
    let (lo, hi) = if min_w <= max_w {
        (min_w, max_w)
    } else {
        (max_w, min_w)
    };
    let mut out = Vec::with_capacity(label_widths.len());
    let mut x = 0.0_f32;
    for (i, &natural) in label_widths.iter().enumerate() {
        if i > 0 {
            x += gap;
        }
        let w = if natural.is_finite() {
            natural.clamp(lo, hi)
        } else {
            lo
        };
        out.push(TabGeom { x, w });
        x += w;
    }
    let overflow = x > available.max(0.0) + 0.01;
    (out, overflow)
}

/// Total content extent of a laid-out strip.
pub fn content_width(geoms: &[TabGeom]) -> f32 {
    geoms.last().map_or(0.0, TabGeom::right)
}

/// Clamp a scroll offset to `[0, content - viewport]`.
pub fn clamp_scroll(scroll: f32, content: f32, viewport: f32) -> f32 {
    scroll.clamp(0.0, (content - viewport).max(0.0))
}

/// Smallest scroll change that brings `g` fully into view (with `margin` breathing room,
/// e.g. the overflow fade width).
pub fn reveal_scroll(scroll: f32, g: TabGeom, viewport: f32, margin: f32) -> f32 {
    let margin = margin.min(((viewport - g.w) / 2.0).max(0.0));
    if g.x - margin < scroll {
        g.x - margin
    } else if g.right() + margin > scroll + viewport {
        g.right() + margin - viewport
    } else {
        scroll
    }
}

/// Which edges of the viewport currently hide content: `(leading, trailing)`.
pub fn overflow_edges(scroll: f32, content: f32, viewport: f32) -> (bool, bool) {
    (scroll > 0.5, scroll + viewport < content - 0.5)
}

/// Target slot for a dragged tab whose left edge is now at `drag_x` (unclamped pointer
/// position, so the ends of the strip stay reachable).
///
/// Chrome rule: moving right, the tab passes each neighbour whose centre its right edge has
/// crossed; moving left, each neighbour whose centre its left edge has crossed. `lo` clamps
/// the result (Layer 2 pins `Main` at index 0, so it passes `1`).
///
/// v1.2 compared the dragged tab's *centre* against the neighbours' centres on a position
/// clamped to the strip: at either end the centres were equal, so the last slot was
/// unreachable and two equal tabs could never swap (`V13_BENTO_REORDER_SPEC.md` §3).
pub fn drop_index(geoms: &[TabGeom], dragged: usize, drag_x: f32, lo: usize) -> usize {
    drop_index_in_range(geoms, dragged, drag_x, lo, geoms.len().saturating_sub(1))
}

/// Target slot for a dragged tab clamped to the inclusive tier range `[lo, hi]` (`CHR-025`).
pub fn drop_index_in_range(
    geoms: &[TabGeom],
    dragged: usize,
    drag_x: f32,
    lo: usize,
    hi: usize,
) -> usize {
    let Some(d) = geoms.get(dragged) else {
        return dragged;
    };
    let target = if drag_x > d.x {
        dragged
            + geoms
                .iter()
                .skip(dragged + 1)
                .take_while(|g| drag_x + d.w > g.center())
                .count()
    } else {
        dragged
            - geoms[..dragged]
                .iter()
                .rev()
                .take_while(|g| drag_x < g.center())
                .count()
    };
    let max_idx = geoms.len().saturating_sub(1);
    let lo = lo.min(max_idx);
    let hi = hi.min(max_idx).max(lo);
    target.clamp(lo, hi)
}

/// `order` with the element at `from` moved to `to` (both clamped).
pub fn moved<T: Clone>(order: &[T], from: usize, to: usize) -> Vec<T> {
    let mut v = order.to_vec();
    if v.is_empty() {
        return v;
    }
    let from = from.min(v.len() - 1);
    let to = to.min(v.len() - 1);
    let item = v.remove(from);
    v.insert(to, item);
    v
}

/// Index after moving `cur` one step left/right with wrap-around inside `[lo, len)`.
pub fn wrap_step(cur: usize, len: usize, forward: bool, lo: usize) -> usize {
    wrap_step_in_range(cur, lo, len, forward)
}

/// Index after moving `cur` one step left/right with wrap-around inside `[lo, hi_excl)` (`CHR-025`).
pub fn wrap_step_in_range(cur: usize, lo: usize, hi_excl: usize, forward: bool) -> usize {
    if hi_excl <= lo + 1 || cur < lo || cur >= hi_excl {
        return cur;
    }
    let span = hi_excl - lo;
    let rel = cur - lo;
    lo + if forward {
        (rel + 1) % span
    } else {
        (rel + span - 1) % span
    }
}

/// Canon motion curve `cubic-bezier(0.2, 0.0, 0.0, 1.0)` evaluated at time `t` in `[0, 1]`.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    // Control points P1 = (0.2, 0.0), P2 = (0.0, 1.0).
    let (x1, y1, x2, y2) = (0.2_f32, 0.0_f32, 0.0_f32, 1.0_f32);
    let bez = |a: f32, b: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    };
    let dbez = |a: f32, b: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * a + 6.0 * u * s * (b - a) + 3.0 * s * s * (1.0 - b)
    };
    // Newton iterations on x(s) = t, falling back to bisection when the slope is flat.
    let mut s = t;
    for _ in 0..8 {
        let err = bez(x1, x2, s) - t;
        if err.abs() < 1e-5 {
            return bez(y1, y2, s);
        }
        let d = dbez(x1, x2, s);
        if d.abs() < 1e-6 {
            break;
        }
        s = (s - err / d).clamp(0.0, 1.0);
    }
    let (mut a, mut b) = (0.0_f32, 1.0_f32);
    for _ in 0..30 {
        s = (a + b) / 2.0;
        if bez(x1, x2, s) < t {
            a = s;
        } else {
            b = s;
        }
    }
    bez(y1, y2, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_clamp_and_gap_accumulates() {
        let (g, of) = layout_tabs(&[50.0, 400.0, 120.0], 1000.0, 96.0, 220.0, 2.0);
        assert!(!of);
        assert_eq!(g[0], TabGeom { x: 0.0, w: 96.0 });
        assert_eq!(g[1], TabGeom { x: 98.0, w: 220.0 });
        assert_eq!(g[2], TabGeom { x: 320.0, w: 120.0 });
        assert_eq!(content_width(&g), 440.0);
    }

    #[test]
    fn overflow_is_reported_not_squeezed() {
        let (g, of) = layout_tabs(&[200.0; 12], 1000.0, 96.0, 220.0, 2.0);
        assert!(of);
        assert!(g.iter().all(|t| t.w == 200.0));
        let (_, of) = layout_tabs(&[100.0, 100.0], 202.0, 96.0, 220.0, 2.0);
        assert!(!of, "exact fit does not overflow");
        let (g, of) = layout_tabs(&[], 10.0, 96.0, 220.0, 2.0);
        assert!(g.is_empty() && !of);
    }

    #[test]
    fn non_finite_widths_fall_back_to_min() {
        let (g, _) = layout_tabs(&[f32::NAN, f32::INFINITY], 1000.0, 96.0, 220.0, 2.0);
        assert_eq!(g[0].w, 96.0);
        assert_eq!(g[1].w, 96.0);
    }

    #[test]
    fn scroll_clamps_and_reveals() {
        assert_eq!(clamp_scroll(-5.0, 500.0, 300.0), 0.0);
        assert_eq!(clamp_scroll(900.0, 500.0, 300.0), 200.0);
        assert_eq!(clamp_scroll(50.0, 200.0, 300.0), 0.0);
        let g = TabGeom { x: 400.0, w: 100.0 };
        assert_eq!(reveal_scroll(0.0, g, 300.0, 24.0), 224.0);
        assert_eq!(reveal_scroll(450.0, g, 300.0, 24.0), 376.0);
        assert_eq!(reveal_scroll(300.0, g, 300.0, 24.0), 300.0, "already visible");
    }

    #[test]
    fn edges_report_hidden_content() {
        assert_eq!(overflow_edges(0.0, 500.0, 300.0), (false, true));
        assert_eq!(overflow_edges(100.0, 500.0, 300.0), (true, true));
        assert_eq!(overflow_edges(200.0, 500.0, 300.0), (true, false));
    }

    #[test]
    fn drop_index_swaps_past_neighbour_centres() {
        let (g, _) = layout_tabs(&[100.0; 4], 1000.0, 96.0, 220.0, 2.0);
        assert_eq!(drop_index(&g, 0, 0.0, 0), 0);
        assert_eq!(drop_index(&g, 0, 40.0, 0), 0, "centre not yet past the neighbour");
        assert_eq!(drop_index(&g, 0, 110.0, 0), 1);
        assert_eq!(drop_index(&g, 0, 400.0, 0), 3);
        assert_eq!(drop_index(&g, 3, -50.0, 0), 0);
        assert_eq!(drop_index(&g, 3, -50.0, 1), 1, "Main stays pinned");
        assert_eq!(drop_index(&g, 9, 0.0, 0), 9, "unknown index is a no-op");
        // Leading edge rule: half a neighbour is enough.
        assert_eq!(
            drop_index(&g, 0, 60.0, 0),
            1,
            "right edge passed the neighbour's centre"
        );
        assert_eq!(
            drop_index(&g, 2, 150.0, 0),
            1,
            "left edge passed the neighbour's centre"
        );
    }

    #[test]
    fn strip_ends_are_reachable_and_two_equal_tabs_swap() {
        let (g, _) = layout_tabs(&[120.0; 2], 1000.0, 96.0, 220.0, 2.0);
        let content = content_width(&g);
        // The farthest a clamped tab can go: v1.2 returned the original index here.
        assert_eq!(drop_index(&g, 0, content - g[0].w, 0), 1);
        assert_eq!(drop_index(&g, 1, 0.0, 0), 0);
        let (g3, _) = layout_tabs(&[113.0; 3], 1000.0, 96.0, 220.0, 2.0);
        let c3 = content_width(&g3);
        assert_eq!(drop_index(&g3, 1, c3 - g3[1].w, 1), 2, "PAGE to the last slot");
        assert_eq!(drop_index(&g3, 2, g3[1].x, 1), 1, "PAGE left, Main pinned");
    }

    #[test]
    fn moved_and_wrap_step() {
        assert_eq!(moved(&[1, 2, 3, 4], 0, 2), vec![2, 3, 1, 4]);
        assert_eq!(moved(&[1, 2, 3, 4], 3, 0), vec![4, 1, 2, 3]);
        assert_eq!(moved::<i32>(&[], 0, 1), Vec::<i32>::new());
        assert_eq!(wrap_step(0, 4, false, 0), 3);
        assert_eq!(wrap_step(3, 4, true, 0), 0);
        assert_eq!(wrap_step(1, 4, false, 1), 3, "L2 wraps inside [1, len)");
        assert_eq!(wrap_step(0, 4, true, 1), 0, "Main never moves");
        assert_eq!(wrap_step(1, 2, true, 1), 1);
    }

    #[test]
    fn easing_is_monotone_ease_out() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        let mut prev = 0.0;
        for i in 1..=20 {
            let v = ease_out(i as f32 / 20.0);
            assert!(v >= prev - 1e-4, "monotone");
            prev = v;
        }
        assert!(
            ease_out(0.25) > 0.5,
            "ease-out front-loads motion: {}",
            ease_out(0.25)
        );
    }
}
