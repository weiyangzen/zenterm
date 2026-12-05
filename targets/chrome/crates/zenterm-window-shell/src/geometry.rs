//! Canvas geometry shared by rendering and hit-testing (pure, unit tested).

use zenterm_layout::{DropZone, Rect};
use zenterm_view_api::DesignTokens;

/// Width of the collapsed widget rail (just the expand chevron), on the 4 px grid.
pub fn collapsed_rail_width(t: &DesignTokens) -> f32 {
    t.spacing.lg
}

/// Rail width for the current collapse state.
pub fn rail_width(t: &DesignTokens, collapsed: bool) -> f32 {
    if collapsed {
        collapsed_rail_width(t)
    } else {
        t.geometry.widget_rail_width
    }
}

/// Height of the two-layer chrome (`l1_height + l2_height` = 64 px).
pub fn chrome_height(t: &DesignTokens) -> f32 {
    t.geometry.l1_height + t.geometry.l2_height
}

/// The rect panes tile inside a canvas of `w × h`: inset by one pane gap on every side so
/// outer edges match the gutters between panes (canon §3: panes inset 4 px from each other).
pub fn pane_area(w: f32, h: f32, t: &DesignTokens) -> Rect {
    let pad = t.geometry.pane_gap;
    Rect::new(pad, pad, (w - 2.0 * pad).max(0.0), (h - 2.0 * pad).max(0.0))
}

/// The drop-overlay preview for dropping onto `target` in `zone`: the half the dragged pane
/// would occupy, or the whole pane for a swap. Inset by `inset` so the ring sits inside.
pub fn drop_preview(target: Rect, zone: DropZone, inset: f32) -> Rect {
    let (hw, hh) = (target.w / 2.0, target.h / 2.0);
    let r = match zone {
        DropZone::Left => Rect::new(target.x, target.y, hw, target.h),
        DropZone::Right => Rect::new(target.x + hw, target.y, hw, target.h),
        DropZone::Top => Rect::new(target.x, target.y, target.w, hh),
        DropZone::Bottom => Rect::new(target.x, target.y + hh, target.w, hh),
        DropZone::Center => target,
    };
    Rect::new(
        r.x + inset,
        r.y + inset,
        (r.w - 2.0 * inset).max(0.0),
        (r.h - 2.0 * inset).max(0.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_area_insets_by_the_gap() {
        let t = DesignTokens::dark();
        let a = pane_area(1000.0, 600.0, &t);
        assert_eq!(a, Rect::new(4.0, 4.0, 992.0, 592.0));
        assert_eq!(pane_area(2.0, 2.0, &t).w, 0.0);
        assert_eq!(chrome_height(&t), 64.0);
        assert_eq!(rail_width(&t, false), 40.0);
        assert!(rail_width(&t, true) < rail_width(&t, false));
    }

    #[test]
    fn drop_preview_halves_or_covers() {
        let r = Rect::new(0.0, 0.0, 100.0, 60.0);
        assert_eq!(
            drop_preview(r, DropZone::Left, 0.0),
            Rect::new(0.0, 0.0, 50.0, 60.0)
        );
        assert_eq!(
            drop_preview(r, DropZone::Right, 0.0),
            Rect::new(50.0, 0.0, 50.0, 60.0)
        );
        assert_eq!(
            drop_preview(r, DropZone::Top, 0.0),
            Rect::new(0.0, 0.0, 100.0, 30.0)
        );
        assert_eq!(
            drop_preview(r, DropZone::Bottom, 0.0),
            Rect::new(0.0, 30.0, 100.0, 30.0)
        );
        assert_eq!(
            drop_preview(r, DropZone::Center, 4.0),
            Rect::new(4.0, 4.0, 92.0, 52.0)
        );
    }
}
