//! Small value types: axes, directions, rectangles and drop zones.
use serde::{Deserialize, Serialize};

/// Identifier of a node (leaf or split) inside one [`crate::LayoutState`].
pub type NodeId = u64;

/// Smallest share the first child of a split may take.
pub const MIN_RATIO: f32 = 0.1;
/// Largest share the first child of a split may take.
pub const MAX_RATIO: f32 = 0.9;

/// Orientation of a split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Children are laid out left | right.
    Horizontal,
    /// Children are laid out top / bottom.
    Vertical,
}

/// A side of a pane, used for inserting and for directional focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Towards smaller x.
    Left,
    /// Towards larger x.
    Right,
    /// Towards smaller y.
    Up,
    /// Towards larger y.
    Down,
}

impl Direction {
    /// The split axis that places a new pane on this side.
    pub fn axis(self) -> Axis {
        match self {
            Direction::Left | Direction::Right => Axis::Horizontal,
            Direction::Up | Direction::Down => Axis::Vertical,
        }
    }

    /// `true` if a pane inserted on this side becomes the split's first child.
    pub fn is_leading(self) -> bool {
        matches!(self, Direction::Left | Direction::Up)
    }
}

/// Where a dragged pane is dropped relative to a target pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DropZone {
    /// Split the target and place the dragged pane on its left.
    Left,
    /// Split the target and place the dragged pane on its right.
    Right,
    /// Split the target and place the dragged pane above it.
    Top,
    /// Split the target and place the dragged pane below it.
    Bottom,
    /// Swap the dragged pane with the target.
    Center,
}

impl DropZone {
    /// The insertion side for a side zone; `None` for [`DropZone::Center`].
    pub fn direction(self) -> Option<Direction> {
        match self {
            DropZone::Left => Some(Direction::Left),
            DropZone::Right => Some(Direction::Right),
            DropZone::Top => Some(Direction::Up),
            DropZone::Bottom => Some(Direction::Down),
            DropZone::Center => None,
        }
    }
}

/// Axis-aligned rectangle in logical pixels (origin top-left).
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// Construct a rectangle.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Horizontal center.
    pub fn center_x(&self) -> f32 {
        self.x + self.w * 0.5
    }

    /// Vertical center.
    pub fn center_y(&self) -> f32 {
        self.y + self.h * 0.5
    }

    /// `true` if `(x, y)` lies inside the rectangle (edges inclusive).
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    /// Split along `axis`: the first part takes `ratio` of the space left after
    /// removing `gap`; the second part takes the remainder, so both parts plus
    /// the gap cover `self` exactly.
    pub fn split(&self, axis: Axis, ratio: f32, gap: f32) -> (Rect, Rect) {
        let gap = gap.max(0.0);
        match axis {
            Axis::Horizontal => {
                let gap = gap.min(self.w);
                let avail = self.w - gap;
                let first = avail * ratio;
                let second = avail - first;
                (
                    Rect::new(self.x, self.y, first, self.h),
                    Rect::new(self.x + first + gap, self.y, second, self.h),
                )
            }
            Axis::Vertical => {
                let gap = gap.min(self.h);
                let avail = self.h - gap;
                let first = avail * ratio;
                let second = avail - first;
                (
                    Rect::new(self.x, self.y, self.w, first),
                    Rect::new(self.x, self.y + first + gap, self.w, second),
                )
            }
        }
    }

    /// A rectangle `scale` times the size of `self`, centered inside it.
    pub fn centered(&self, scale: f32) -> Rect {
        let w = self.w * scale;
        let h = self.h * scale;
        Rect::new(self.x + (self.w - w) * 0.5, self.y + (self.h - h) * 0.5, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_covers_rect_exactly() {
        let r = Rect::new(10.0, 20.0, 300.0, 200.0);
        let (a, b) = r.split(Axis::Horizontal, 0.25, 0.0);
        assert_eq!(a, Rect::new(10.0, 20.0, 75.0, 200.0));
        assert_eq!(b, Rect::new(85.0, 20.0, 225.0, 200.0));
        let (a, b) = r.split(Axis::Vertical, 0.5, 10.0);
        assert_eq!(a, Rect::new(10.0, 20.0, 300.0, 95.0));
        assert_eq!(b, Rect::new(10.0, 125.0, 300.0, 95.0));
    }

    #[test]
    fn split_clamps_oversized_and_negative_gap() {
        let r = Rect::new(0.0, 0.0, 4.0, 4.0);
        let (a, b) = r.split(Axis::Horizontal, 0.5, 100.0);
        assert_eq!((a.w, b.w), (0.0, 0.0));
        let (a, b) = r.split(Axis::Horizontal, 0.5, -3.0);
        assert_eq!((a.w, b.x, b.w), (2.0, 2.0, 2.0));
    }

    #[test]
    fn centered_overlay() {
        let r = Rect::new(0.0, 0.0, 1000.0, 500.0).centered(0.7);
        assert!((r.x - 150.0).abs() < 1e-3 && (r.y - 75.0).abs() < 1e-3);
        assert!((r.w - 700.0).abs() < 1e-3 && (r.h - 350.0).abs() < 1e-3);
    }

    #[test]
    fn direction_and_zone_mapping() {
        assert_eq!(Direction::Up.axis(), Axis::Vertical);
        assert!(Direction::Left.is_leading() && !Direction::Down.is_leading());
        assert_eq!(DropZone::Top.direction(), Some(Direction::Up));
        assert_eq!(DropZone::Center.direction(), None);
    }
}
