//! CHR-021 headless GPUI closure tests (`C-ZT-V180-ZENPI-SYNERGY-SPEC` §2):
//! 1. Same-frame `MouseDown + MouseUp` (no intermediate render, matching macOS Tap-to-Click)
//!    followed by `MouseMove` with NO button held MUST NOT arm or drag L1 or L2 tabs.
//! 2. Clicking an inactive L1/L2 tab without holding the button MUST select it without dragging.
//! 3. Small click jitter (`dx = 5 px <= 8 px`) and diagonal downward exits into the canvas
//!    (`dx = 10 px, dy = 24 px`) MUST NOT start drag visuals.
//! 4. Genuine horizontal drag (`pressed_button: Some(Left), dx = 400 px, dy = 2 px`) MUST still
//!    reorder cleanly.
use crate::reorder::open_bar;
use gpui::{Modifiers, MouseButton, Pixels, Point, VisualTestContext, point, px};

fn centre(cx: &mut VisualTestContext, sel: &'static str) -> Point<Pixels> {
    cx.debug_bounds(sel)
        .unwrap_or_else(|| panic!("{sel} is not rendered"))
        .center()
}

fn is_dragging(bar: &mut crate::reorder::Bar) -> bool {
    bar.handle
        .update(&mut bar.cx, |s, _, cx| s.tabbar().read(cx).is_dragging())
        .expect("window alive")
}

#[test]
fn same_frame_l1_click_then_hover_does_not_drag() {
    let mut bar = open_bar(2);
    let before = bar.workspaces();
    let from = centre(&mut bar.cx, "l1-tab-1");
    // Same-frame down+up with NO run_until_parked() between them (macOS Tap-to-Click).
    bar.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    bar.cx
        .simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
    bar.cx.run_until_parked();

    // Casual hover away with NO button pressed must NOT trigger drag.
    for i in 1..=6 {
        let p = point(from.x + px(20.0 * i as f32), from.y + px(2.0));
        bar.cx.simulate_mouse_move(p, None, Modifiers::none());
        bar.cx.run_until_parked();
        assert!(
            !is_dragging(&mut bar),
            "L1 single click triggered drag at step {i}"
        );
    }
    assert_eq!(
        bar.workspaces(),
        before,
        "L1 order must not change on single click"
    );
}

#[test]
fn same_frame_l2_click_then_hover_does_not_drag() {
    let mut bar = open_bar(2);
    let before = bar.pages();
    let from = centre(&mut bar.cx, "l2-tab-2");
    bar.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    bar.cx
        .simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
    bar.cx.run_until_parked();

    for i in 1..=6 {
        let p = point(from.x - px(20.0 * i as f32), from.y + px(1.0));
        bar.cx.simulate_mouse_move(p, None, Modifiers::none());
        bar.cx.run_until_parked();
        assert!(
            !is_dragging(&mut bar),
            "L2 single click triggered drag at step {i}"
        );
    }
    assert_eq!(bar.pages(), before, "L2 order must not change on single click");
}

#[test]
fn jitter_and_diagonal_exit_do_not_start_tab_drag() {
    let mut bar = open_bar(2);
    let from = centre(&mut bar.cx, "l1-tab-0");
    bar.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    bar.cx.run_until_parked();

    // Micro-jitter (5 px <= 8 px threshold).
    bar.cx.simulate_mouse_move(
        point(from.x + px(5.0), from.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    bar.cx.run_until_parked();
    assert!(!is_dragging(&mut bar), "5 px micro-jitter must not start drag");

    // Diagonal exit down toward terminal (|dx| = 10 < |dy| = 24).
    bar.cx.simulate_mouse_move(
        point(from.x + px(10.0), from.y + px(24.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    bar.cx.run_until_parked();
    assert!(
        !is_dragging(&mut bar),
        "diagonal exit toward canvas must not start drag"
    );

    // Release cleanly.
    bar.cx.simulate_mouse_up(
        point(from.x + px(10.0), from.y + px(24.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    bar.cx.run_until_parked();
    assert!(!is_dragging(&mut bar));
}

#[test]
fn horizontal_held_drag_still_reorders_tabs() {
    let mut bar = open_bar(2);
    let before = bar.workspaces();
    bar.drag("l1-tab-0".into(), 400.0, 12);
    let after = bar.workspaces();
    assert_ne!(after, before, "genuine horizontal drag must still reorder");
    assert_eq!(after.last(), before.first());
}
