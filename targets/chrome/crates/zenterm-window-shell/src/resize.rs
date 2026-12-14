//! Client-side window resize geometry & cursor mapping (`CHR-020`, `C-ZT-V171-RENAME-RESIZE-SPEC` §2.2).
//!
//! Linux Wayland (e.g. GNOME/Mutter, floating Sway) and composited X11 sessions running
//! with `WindowDecorations::Client` strip native WM resize borders. Because zenterm renders
//! an opaque window (`WindowBackgroundAppearance::Opaque`), it mounts transparent `.occlude()`
//! perimeter hit-zones calling `window.start_window_resize(edge)` strictly when
//! `Decorations::Client { tiling }` is active and the window is neither maximized nor
//! fullscreen.
#![forbid(unsafe_code)]

use gpui::{CursorStyle, ResizeEdge, Tiling};

/// Left, right, and bottom perimeter resize strip thickness in logical pixels.
pub const RESIZE_EDGE_PX: f32 = 6.0;
/// Top perimeter resize strip thickness in logical pixels (clear of L1 icons/buttons).
pub const RESIZE_TOP_EDGE_PX: f32 = 5.0;
/// Bottom-left and bottom-right corner diagonal resize target size in logical pixels.
pub const RESIZE_CORNER_PX: f32 = 12.0;
/// Top-left corner hit width in logical pixels (clear of the `x = 12 px` `≡` menu button).
pub const RESIZE_TOP_CORNER_W: f32 = 10.0;
/// Top-right corner hit width in logical pixels (clear of the close button glyph).
pub const RESIZE_TOP_RIGHT_CORNER_W: f32 = 8.0;
/// Top-left and top-right corner hit height in logical pixels.
pub const RESIZE_TOP_CORNER_H: f32 = 6.0;

/// Which of the 8 perimeter resize edges/corners are currently active for a CSD window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResizeMask {
    /// North edge.
    pub top: bool,
    /// South edge.
    pub bottom: bool,
    /// West edge.
    pub left: bool,
    /// East edge.
    pub right: bool,
    /// North-west corner.
    pub top_left: bool,
    /// North-east corner.
    pub top_right: bool,
    /// South-west corner.
    pub bottom_left: bool,
    /// South-east corner.
    pub bottom_right: bool,
}

impl ResizeMask {
    /// `true` if at least one edge or corner is resizable.
    #[inline]
    pub const fn any(self) -> bool {
        self.top || self.bottom || self.left || self.right
    }
}

/// Compute which resize edges and corners should be mounted for a client-decorated window.
///
/// Maximized and fullscreen windows suppress all resize handles; tiled edges suppress
/// themselves and both adjacent corners so snapped windows never steal edge pixels.
#[inline]
pub const fn active_resize_edges(tiling: Tiling, maximized: bool, fullscreen: bool) -> ResizeMask {
    if maximized || fullscreen {
        return ResizeMask {
            top: false,
            bottom: false,
            left: false,
            right: false,
            top_left: false,
            top_right: false,
            bottom_left: false,
            bottom_right: false,
        };
    }
    let top = !tiling.top;
    let bottom = !tiling.bottom;
    let left = !tiling.left;
    let right = !tiling.right;
    ResizeMask {
        top,
        bottom,
        left,
        right,
        top_left: top && left,
        top_right: top && right,
        bottom_left: bottom && left,
        bottom_right: bottom && right,
    }
}

/// Classify a window-local pointer coordinate `(x, y)` inside a `(w, h)` viewport into an
/// active [`ResizeEdge`], preferring corners over edges.
pub fn resize_edge_at(
    pos: (f32, f32),
    viewport: (f32, f32),
    tiling: Tiling,
    maximized: bool,
    fullscreen: bool,
) -> Option<ResizeEdge> {
    let mask = active_resize_edges(tiling, maximized, fullscreen);
    let (x, y) = pos;
    let (w, h) = viewport;
    if !mask.any() || w <= 0.0 || h <= 0.0 || x < 0.0 || y < 0.0 || x > w || y > h {
        return None;
    }
    if mask.top_left && x < RESIZE_TOP_CORNER_W && y < RESIZE_TOP_CORNER_H {
        return Some(ResizeEdge::TopLeft);
    }
    if mask.top_right && x >= w - RESIZE_TOP_RIGHT_CORNER_W && y < RESIZE_TOP_CORNER_H {
        return Some(ResizeEdge::TopRight);
    }
    if mask.bottom_left && x < RESIZE_CORNER_PX && y >= h - RESIZE_CORNER_PX {
        return Some(ResizeEdge::BottomLeft);
    }
    if mask.bottom_right && x >= w - RESIZE_CORNER_PX && y >= h - RESIZE_CORNER_PX {
        return Some(ResizeEdge::BottomRight);
    }
    if mask.top && y < RESIZE_TOP_EDGE_PX {
        return Some(ResizeEdge::Top);
    }
    if mask.bottom && y >= h - RESIZE_EDGE_PX {
        return Some(ResizeEdge::Bottom);
    }
    if mask.left && x < RESIZE_EDGE_PX {
        return Some(ResizeEdge::Left);
    }
    if mask.right && x >= w - RESIZE_EDGE_PX {
        return Some(ResizeEdge::Right);
    }
    None
}

/// Platform resize cursor matching `edge`.
#[inline]
pub const fn cursor_for_resize_edge(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VP: (f32, f32) = (1280.0, 800.0);

    #[test]
    fn floating_window_exposes_all_eight_resize_directions() {
        let t = Tiling::default();
        let mask = active_resize_edges(t, false, false);
        assert!(
            mask.top
                && mask.bottom
                && mask.left
                && mask.right
                && mask.top_left
                && mask.top_right
                && mask.bottom_left
                && mask.bottom_right
        );

        assert_eq!(
            resize_edge_at((2.0, 2.0), VP, t, false, false),
            Some(ResizeEdge::TopLeft)
        );
        assert_eq!(
            resize_edge_at((1276.0, 2.0), VP, t, false, false),
            Some(ResizeEdge::TopRight)
        );
        assert_eq!(
            resize_edge_at((4.0, 795.0), VP, t, false, false),
            Some(ResizeEdge::BottomLeft)
        );
        assert_eq!(
            resize_edge_at((1274.0, 795.0), VP, t, false, false),
            Some(ResizeEdge::BottomRight)
        );
        assert_eq!(
            resize_edge_at((640.0, 2.0), VP, t, false, false),
            Some(ResizeEdge::Top)
        );
        assert_eq!(
            resize_edge_at((640.0, 797.0), VP, t, false, false),
            Some(ResizeEdge::Bottom)
        );
        assert_eq!(
            resize_edge_at((2.0, 400.0), VP, t, false, false),
            Some(ResizeEdge::Left)
        );
        assert_eq!(
            resize_edge_at((1277.0, 400.0), VP, t, false, false),
            Some(ResizeEdge::Right)
        );
        assert_eq!(resize_edge_at((640.0, 400.0), VP, t, false, false), None);
        // App-menu button at (14, 14) and close button centre at (1262, 17) must not be occluded.
        assert_eq!(resize_edge_at((14.0, 14.0), VP, t, false, false), None);
        assert_eq!(resize_edge_at((1262.0, 17.0), VP, t, false, false), None);
    }

    #[test]
    fn tiled_maximized_and_fullscreen_suppress_locked_edges() {
        let tiled_left_top = Tiling {
            top: true,
            left: true,
            bottom: false,
            right: false,
        };
        let m = active_resize_edges(tiled_left_top, false, false);
        assert!(!m.top && !m.left && !m.top_left && !m.top_right && !m.bottom_left);
        assert!(m.bottom && m.right && m.bottom_right);
        assert_eq!(resize_edge_at((2.0, 2.0), VP, tiled_left_top, false, false), None);
        assert_eq!(
            resize_edge_at((1276.0, 796.0), VP, tiled_left_top, false, false),
            Some(ResizeEdge::BottomRight)
        );

        assert!(!active_resize_edges(Tiling::default(), true, false).any());
        assert!(!active_resize_edges(Tiling::default(), false, true).any());
        assert_eq!(
            resize_edge_at((1276.0, 796.0), VP, Tiling::default(), true, false),
            None
        );
        assert_eq!(
            resize_edge_at((1276.0, 796.0), VP, Tiling::default(), false, true),
            None
        );
    }

    #[test]
    fn cursor_mapping_covers_all_edges() {
        assert_eq!(cursor_for_resize_edge(ResizeEdge::Top), CursorStyle::ResizeUpDown);
        assert_eq!(
            cursor_for_resize_edge(ResizeEdge::Bottom),
            CursorStyle::ResizeUpDown
        );
        assert_eq!(
            cursor_for_resize_edge(ResizeEdge::Left),
            CursorStyle::ResizeLeftRight
        );
        assert_eq!(
            cursor_for_resize_edge(ResizeEdge::Right),
            CursorStyle::ResizeLeftRight
        );
        assert_eq!(
            cursor_for_resize_edge(ResizeEdge::TopLeft),
            CursorStyle::ResizeUpLeftDownRight
        );
        assert_eq!(
            cursor_for_resize_edge(ResizeEdge::BottomRight),
            CursorStyle::ResizeUpLeftDownRight
        );
        assert_eq!(
            cursor_for_resize_edge(ResizeEdge::TopRight),
            CursorStyle::ResizeUpRightDownLeft
        );
        assert_eq!(
            cursor_for_resize_edge(ResizeEdge::BottomLeft),
            CursorStyle::ResizeUpRightDownLeft
        );
    }
}
