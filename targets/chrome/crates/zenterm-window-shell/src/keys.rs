//! Keyboard routing policy on top of the tabbar's [`route_keystroke`] grammar.
//!
//! Terminal supremacy: every chord the grammar routes to [`ChromeRoute::Terminal`] (all
//! plain `Ctrl+*`, bare `Opt+*`, unbound `Cmd+*`) reaches the focused block untouched,
//! and so do the block-owned pane routes (`Cmd+F` search, `Cmd+Up/Down` prompt jumps).

use zenterm_two_layer_tabbar::{ChromeRoute, KeyChord, L2Action, PaneAction, route_keystroke};

/// What the shell does with a key chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyPlan {
    /// Deliver to the focused block untouched.
    PassThrough,
    /// A Layer-1 / Layer-2 route handled by the tab bar.
    Bar(ChromeRoute),
    /// `Cmd+W` with more than one pane (or an overlay): close the focused pane first.
    ClosePane,
    /// `Cmd+D` / `Cmd+Shift+D`: split, inheriting the hot CWD.
    Split {
        /// `true` for split down.
        down: bool,
    },
    /// `Cmd+M`.
    Magnify,
    /// `Cmd+E`: focus or open the hot-CWD files view.
    OpenFiles,
}

/// Plan a chord for a tab showing `panes` tree panes and maybe an ephemeral overlay.
pub fn plan_chord(chord: &KeyChord, panes: usize, has_overlay: bool) -> KeyPlan {
    plan_route(route_keystroke(chord), panes, has_overlay)
}

/// Plan an already-routed chord (see [`plan_chord`]).
pub fn plan_route(route: ChromeRoute, panes: usize, has_overlay: bool) -> KeyPlan {
    match route {
        ChromeRoute::Terminal => KeyPlan::PassThrough,
        ChromeRoute::L2(L2Action::CloseActive) if panes > 1 || has_overlay => KeyPlan::ClosePane,
        r @ (ChromeRoute::L1(_) | ChromeRoute::L2(_)) => KeyPlan::Bar(r),
        ChromeRoute::Pane(p) => match p {
            PaneAction::SplitRight => KeyPlan::Split { down: false },
            PaneAction::SplitDown => KeyPlan::Split { down: true },
            PaneAction::Magnify => KeyPlan::Magnify,
            PaneAction::OpenFiles => KeyPlan::OpenFiles,
            PaneAction::Search | PaneAction::PromptPrev | PaneAction::PromptNext => KeyPlan::PassThrough,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_two_layer_tabbar::L1Action;

    fn k(cmd: bool, opt: bool, ctrl: bool, shift: bool, key: &str) -> KeyChord {
        KeyChord::new(cmd, opt, ctrl, shift, key)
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
    fn cmd_w_closes_panes_before_the_tab() {
        let w = k(true, false, false, false, "w");
        assert_eq!(plan_chord(&w, 2, false), KeyPlan::ClosePane);
        assert_eq!(plan_chord(&w, 1, true), KeyPlan::ClosePane);
        assert_eq!(
            plan_chord(&w, 1, false),
            KeyPlan::Bar(ChromeRoute::L2(L2Action::CloseActive))
        );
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
    }
}
