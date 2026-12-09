//! Keyboard routing policy on top of the tabbar's [`route_chrome`] grammar.
//!
//! Terminal supremacy: every chord the grammar routes to [`ChromeRoute::Terminal`] (all
//! plain `Ctrl+*` except the `Ctrl+Tab` / `Ctrl+Shift+Tab` PAGE exception, bare `Opt+*`,
//! unbound `Cmd+*`) reaches the focused block untouched, and so do the block-owned pane
//! routes (`Cmd+F` search, `Cmd+Up/Down` prompt jumps).

use zenterm_layout::Rect;
use zenterm_two_layer_tabbar::keys::{PaneDir, route_chrome};
use zenterm_two_layer_tabbar::{ChromeRoute, KeyChord, L2Action, PaneAction};
use zenterm_view_api::BlockId;

/// What the shell does with a key chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyPlan {
    /// Deliver to the focused block untouched.
    PassThrough,
    /// A Layer-1 / Layer-2 route handled by the tab bar.
    Bar(ChromeRoute),
    /// `Cmd+W` with more than one pane (or an overlay): close the focused pane first.
    ClosePane,
    /// `Cmd+Shift+W`: close the active PAGE (Layer-2 tab) with all its panes.
    ClosePage,
    /// `Cmd+D` / `Cmd+Shift+D`: split, inheriting the hot CWD.
    Split {
        /// `true` for split down.
        down: bool,
    },
    /// `Cmd+M` / `Cmd+Shift+Enter`.
    Magnify,
    /// `Cmd+E`: focus or open the hot-CWD files view.
    OpenFiles,
    /// `Cmd+]` / `Cmd+[`: focus the next / previous pane in layout order (wraps).
    FocusCycle {
        /// `true` for the next pane.
        forward: bool,
    },
    /// `Cmd+Opt+Arrows`: focus the neighbouring pane in a direction.
    FocusDir(PaneDir),
    /// `Shift+Cmd+E`: balance every row / column of the active PAGE (V13 §2.2).
    Balance,
    /// `Shift+Cmd+K`: open Quick Connect / Command Palette (V15 §2.4).
    CommandPalette,
}

/// Plan a chord for a tab showing `panes` tree panes and maybe an ephemeral overlay.
pub fn plan_chord(chord: &KeyChord, panes: usize, has_overlay: bool) -> KeyPlan {
    plan_route(route_chrome(chord), panes, has_overlay)
}

/// Plan an already-routed chord (see [`plan_chord`]).
pub fn plan_route(route: ChromeRoute, panes: usize, has_overlay: bool) -> KeyPlan {
    match route {
        ChromeRoute::Terminal => KeyPlan::PassThrough,
        // Every pane close goes through the pane path: the last pane closes its PAGE, and the
        // last pane of `Main` closes the TAB (V13 §2.2); only an empty PAGE goes to the bar.
        ChromeRoute::L2(L2Action::CloseActive) if panes > 0 || has_overlay => KeyPlan::ClosePane,
        ChromeRoute::L2(L2Action::ClosePage) => KeyPlan::ClosePage,
        r @ (ChromeRoute::L1(_) | ChromeRoute::L2(_)) => KeyPlan::Bar(r),
        ChromeRoute::Pane(p) => match p {
            PaneAction::SplitRight => KeyPlan::Split { down: false },
            PaneAction::SplitDown => KeyPlan::Split { down: true },
            PaneAction::Magnify => KeyPlan::Magnify,
            PaneAction::OpenFiles => KeyPlan::OpenFiles,
            PaneAction::FocusNext => KeyPlan::FocusCycle { forward: true },
            PaneAction::FocusPrev => KeyPlan::FocusCycle { forward: false },
            PaneAction::FocusDir(d) => KeyPlan::FocusDir(d),
            PaneAction::Balance => KeyPlan::Balance,
            PaneAction::CommandPalette => KeyPlan::CommandPalette,
            PaneAction::Search | PaneAction::PromptPrev | PaneAction::PromptNext => KeyPlan::PassThrough,
        },
    }
}

/// The pane after (`forward`) or before `from` in layout order, wrapping. `None` when there
/// is no other pane. A `from` outside `blocks` starts at the first (last) pane.
pub fn cycle_target(blocks: &[BlockId], from: Option<&BlockId>, forward: bool) -> Option<BlockId> {
    let n = blocks.len();
    let at = from.and_then(|f| blocks.iter().position(|b| b == f));
    let next = match (at, forward) {
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
        (None, true) => 0,
        (None, false) => n.checked_sub(1)?,
    };
    let to = blocks.get(next)?;
    (Some(to) != from).then(|| to.clone())
}

/// Slack for rects that share an edge across the pane gap.
const EDGE_EPS: f32 = 0.5;

/// The pane whose rect lies on side `dir` of `from`'s rect (the pane rects of
/// `zenterm-layout`). Panes overlapping `from` on the perpendicular axis win, then the
/// nearest edge, then the nearest centre on the perpendicular axis (iTerm2's rule).
pub fn neighbor(rects: &[(BlockId, Rect)], from: &BlockId, dir: PaneDir) -> Option<BlockId> {
    let f = rects.iter().find(|(b, _)| b == from)?.1;
    let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| a0.max(b0) < a1.min(b1);
    let mut best: Option<((bool, f32, f32), &BlockId)> = None;
    for (b, c) in rects {
        if b == from {
            continue;
        }
        let (gap, perp_overlap, perp_dist) = match dir {
            PaneDir::Left => (
                f.x - (c.x + c.w),
                overlap(f.y, f.y + f.h, c.y, c.y + c.h),
                (c.center_y() - f.center_y()).abs(),
            ),
            PaneDir::Right => (
                c.x - (f.x + f.w),
                overlap(f.y, f.y + f.h, c.y, c.y + c.h),
                (c.center_y() - f.center_y()).abs(),
            ),
            PaneDir::Up => (
                f.y - (c.y + c.h),
                overlap(f.x, f.x + f.w, c.x, c.x + c.w),
                (c.center_x() - f.center_x()).abs(),
            ),
            PaneDir::Down => (
                c.y - (f.y + f.h),
                overlap(f.x, f.x + f.w, c.x, c.x + c.w),
                (c.center_x() - f.center_x()).abs(),
            ),
        };
        if gap < -EDGE_EPS {
            continue;
        }
        let key = (!perp_overlap, gap.max(0.0), perp_dist);
        if best.as_ref().is_none_or(|(k, _)| key < *k) {
            best = Some((key, b));
        }
    }
    best.map(|(_, b)| b.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_two_layer_tabbar::L1Action;

    fn k(cmd: bool, opt: bool, ctrl: bool, shift: bool, key: &str) -> KeyChord {
        KeyChord::new(cmd, opt, ctrl, shift, key)
    }

    fn b(s: &str) -> BlockId {
        BlockId::new(s)
    }

    #[test]
    fn plain_ctrl_always_reaches_the_focused_block() {
        for key in ["c", "d", "w", "t", "m", "e", "1", "[", "left"] {
            assert_eq!(
                plan_chord(&k(false, false, true, false, key), 3, true),
                KeyPlan::PassThrough
            );
            assert_eq!(
                plan_chord(&k(true, false, true, false, key), 3, true),
                KeyPlan::PassThrough
            );
        }
        assert_eq!(
            plan_chord(&k(false, true, false, false, "b"), 1, false),
            KeyPlan::PassThrough
        );
    }

    #[test]
    fn ctrl_tab_switches_pages() {
        assert_eq!(
            plan_chord(&k(false, false, true, false, "tab"), 1, false),
            KeyPlan::Bar(ChromeRoute::L2(L2Action::Next))
        );
        assert_eq!(
            plan_chord(&k(false, false, true, true, "tab"), 1, false),
            KeyPlan::Bar(ChromeRoute::L2(L2Action::Prev))
        );
        assert_eq!(
            plan_chord(&k(false, false, false, false, "tab"), 1, false),
            KeyPlan::PassThrough
        );
    }

    #[test]
    fn cmd_w_closes_panes_before_the_tab() {
        let w = k(true, false, false, false, "w");
        assert_eq!(plan_chord(&w, 2, false), KeyPlan::ClosePane);
        assert_eq!(plan_chord(&w, 1, true), KeyPlan::ClosePane);
        // The last pane too: `close_block` turns it into a PAGE (or, on `Main`, TAB) close.
        assert_eq!(plan_chord(&w, 1, false), KeyPlan::ClosePane);
        assert_eq!(
            plan_chord(&w, 0, false),
            KeyPlan::Bar(ChromeRoute::L2(L2Action::CloseActive))
        );
        // Cmd+Shift+W closes the PAGE whatever the pane count.
        let sw = k(true, false, false, true, "w");
        assert_eq!(plan_chord(&sw, 3, true), KeyPlan::ClosePage);
    }

    #[test]
    fn pane_routes() {
        assert_eq!(
            plan_chord(&k(true, false, false, false, "d"), 1, false),
            KeyPlan::Split { down: false }
        );
        assert_eq!(
            plan_chord(&k(true, false, false, true, "d"), 1, false),
            KeyPlan::Split { down: true }
        );
        assert_eq!(
            plan_chord(&k(true, false, false, false, "m"), 1, false),
            KeyPlan::Magnify
        );
        assert_eq!(
            plan_chord(&k(true, false, false, true, "enter"), 1, false),
            KeyPlan::Magnify
        );
        assert_eq!(
            plan_chord(&k(true, false, false, false, "e"), 1, false),
            KeyPlan::OpenFiles
        );
        assert_eq!(
            plan_chord(&k(true, false, false, false, "f"), 1, false),
            KeyPlan::PassThrough
        );
        assert_eq!(
            plan_chord(&k(true, true, false, false, "2"), 1, false),
            KeyPlan::Bar(ChromeRoute::L1(L1Action::Jump(1)))
        );
        assert_eq!(
            plan_chord(&k(true, false, false, false, "]"), 2, false),
            KeyPlan::FocusCycle { forward: true }
        );
        assert_eq!(
            plan_chord(&k(true, false, false, false, "["), 2, false),
            KeyPlan::FocusCycle { forward: false }
        );
        assert_eq!(
            plan_chord(&k(true, true, false, false, "up"), 2, false),
            KeyPlan::FocusDir(PaneDir::Up)
        );
    }

    #[test]
    fn cycling_wraps_in_layout_order() {
        let v = [b("a"), b("b"), b("c")];
        assert_eq!(cycle_target(&v, Some(&b("a")), true), Some(b("b")));
        assert_eq!(cycle_target(&v, Some(&b("c")), true), Some(b("a")));
        assert_eq!(cycle_target(&v, Some(&b("a")), false), Some(b("c")));
        assert_eq!(cycle_target(&v, None, false), Some(b("c")));
        assert_eq!(cycle_target(&v[..1], Some(&b("a")), true), None);
        assert_eq!(cycle_target(&[], None, true), None);
    }

    #[test]
    fn neighbours_follow_the_rects() {
        // a | b
        //   +---
        //   | c
        let r = |x, y, w, h| Rect { x, y, w, h };
        let rects = vec![
            (b("a"), r(0.0, 0.0, 100.0, 200.0)),
            (b("b"), r(104.0, 0.0, 100.0, 98.0)),
            (b("c"), r(104.0, 102.0, 100.0, 98.0)),
        ];
        assert_eq!(neighbor(&rects, &b("a"), PaneDir::Right), Some(b("b")));
        assert_eq!(neighbor(&rects, &b("c"), PaneDir::Left), Some(b("a")));
        assert_eq!(neighbor(&rects, &b("b"), PaneDir::Down), Some(b("c")));
        assert_eq!(neighbor(&rects, &b("c"), PaneDir::Up), Some(b("b")));
        assert_eq!(neighbor(&rects, &b("a"), PaneDir::Left), None);
        assert_eq!(neighbor(&rects, &b("a"), PaneDir::Up), None);
        assert_eq!(neighbor(&rects, &b("zz"), PaneDir::Up), None);
    }
}
