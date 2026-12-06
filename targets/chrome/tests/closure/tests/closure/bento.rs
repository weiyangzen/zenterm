//! CHR-009: bento-box panes in the window shell (`blueprints/V13_BENTO_REORDER_SPEC.md` §2.2),
//! driven headlessly: the real `WindowShell` on the GPUI test platform, pointer and key input
//! through the platform event path (no real window, no focus stealing).
use crate::open_new;
use crate::reorder::{Bar, open_bar};
use gpui::{Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, point, px, size};
use zenterm_chrome_closure::memory_store;
use zenterm_core::new_id;
use zenterm_cwd::HotCwdBus;
use zenterm_layout::{Axis, LayoutState, NodeId, Rect};
use zenterm_view_api::{BlockId, BlockSpec, view_kind};
use zenterm_window_shell::ShellCore;
use zenterm_window_shell::geometry::pane_area;
use zenterm_workspace_model::WorkspaceModel;

const ALT: Modifiers = Modifiers {
    control: false,
    alt: true,
    shift: false,
    platform: false,
    function: false,
};

impl Bar {
    fn layout(&mut self) -> LayoutState {
        self.handle
            .update(&mut self.cx, |s, _, _| {
                s.core().active_panes().expect("panes").1.layout.clone()
            })
            .expect("window alive")
    }
    fn focused(&mut self) -> Option<BlockId> {
        self.layout().focused().cloned()
    }
    fn persisted(&mut self) -> LayoutState {
        let tab = self
            .handle
            .update(&mut self.cx, |s, _, _| s.core().active_tab_id())
            .expect("window alive")
            .expect("active tab");
        let rec = self.store.get_layout(&tab).expect("read").expect("layout row");
        LayoutState::from_json(&rec.tree).expect("layout json")
    }
    fn canvas(&mut self) -> Bounds<Pixels> {
        self.cx.debug_bounds("tiling-canvas").expect("canvas is rendered")
    }
    /// The pane area in canvas coordinates, as the shell computes it.
    fn area(&mut self) -> Rect {
        let c = self.canvas();
        let tokens = self
            .handle
            .update(&mut self.cx, |s, _, _| s.tokens().clone())
            .expect("window alive");
        pane_area(f32::from(c.size.width), f32::from(c.size.height), &tokens)
    }
    fn gap(&mut self) -> f32 {
        self.handle
            .update(&mut self.cx, |s, _, _| s.tokens().geometry.pane_gap)
            .expect("window alive")
    }
    /// Pane rects in canvas coordinates, left to right / top to bottom.
    fn rects(&mut self) -> Vec<(BlockId, Rect)> {
        let (area, gap) = (self.area(), self.gap());
        let mut r = self.layout().compute_rects(area, gap);
        r.sort_by(|a, b| (a.1.y, a.1.x).partial_cmp(&(b.1.y, b.1.x)).expect("finite"));
        r
    }
    fn widths(&mut self) -> Vec<f32> {
        self.rects().into_iter().map(|(_, r)| r.w).collect()
    }
    /// Split nodes of the active layout with their axis, in divider order.
    fn dividers(&mut self) -> Vec<(NodeId, Axis, Rect)> {
        let (area, gap) = (self.area(), self.gap());
        self.layout()
            .dividers(area, gap)
            .into_iter()
            .map(|d| (d.node, d.axis, d.gutter))
            .collect()
    }
    fn divider_centre(&mut self, node: NodeId) -> Point<Pixels> {
        let sel: &'static str = Box::leak(format!("divider-{node}").into_boxed_str());
        self.cx
            .debug_bounds(sel)
            .unwrap_or_else(|| panic!("divider {node} is not rendered"))
            .center()
    }
    fn keys(&mut self, k: &str) {
        self.cx.simulate_keystrokes(k);
        self.cx.run_until_parked();
    }
    /// Drag divider `node` by `delta` along its axis with `mods`; `mid` runs before release.
    fn drag_divider(
        &mut self,
        node: NodeId,
        axis: Axis,
        delta: f32,
        mods: Modifiers,
        mid: impl FnOnce(&mut Self),
    ) {
        let from = self.divider_centre(node);
        let at = |t: f32| match axis {
            Axis::Horizontal => point(from.x + px(delta * t), from.y),
            Axis::Vertical => point(from.x, from.y + px(delta * t)),
        };
        self.cx.simulate_mouse_down(from, MouseButton::Left, mods);
        self.cx.run_until_parked();
        for i in 1..=8 {
            self.cx
                .simulate_mouse_move(at(i as f32 / 8.0), MouseButton::Left, mods);
            self.cx.run_until_parked();
        }
        mid(self);
        self.cx.simulate_mouse_up(at(1.0), MouseButton::Left, mods);
        self.cx.run_until_parked();
    }
    fn first_divider(&mut self) -> (NodeId, Axis, Rect) {
        self.dividers().into_iter().next().expect("a divider")
    }
    /// Gutter centre of `node` along its axis, in canvas coordinates.
    fn gutter_centre(&mut self, node: NodeId) -> f32 {
        let (_, axis, g) = self
            .dividers()
            .into_iter()
            .find(|d| d.0 == node)
            .expect("divider");
        match axis {
            Axis::Horizontal => g.x + g.w / 2.0,
            Axis::Vertical => g.y + g.h / 2.0,
        }
    }
}

fn all_close(a: &[f32], tol: f32) -> bool {
    a.iter().all(|w| (w - a[0]).abs() <= tol)
}

#[test]
fn cmd_d_three_times_gives_equal_quarters_and_focuses_each_new_pane() {
    let mut bar = open_bar(0);
    for n in 2..=4 {
        let before = bar.layout().blocks();
        bar.keys("cmd-d");
        let after = bar.layout().blocks();
        assert_eq!(after.len(), n);
        let new: Vec<_> = after.iter().filter(|b| !before.contains(b)).collect();
        assert_eq!(bar.focused().as_ref(), Some(new[0]), "new pane takes focus");
    }
    let w = bar.widths();
    assert!(all_close(&w, 1.0), "equal quarters: {w:?}");
}

#[test]
fn hand_sized_row_keeps_its_proportions_through_add_and_close() {
    let mut bar = open_bar(0);
    bar.keys("cmd-d");
    let (node, axis, _) = bar.first_divider();
    bar.drag_divider(node, axis, 200.0, ALT, |_| {});
    let sized = bar.widths();
    assert!(sized[0] > sized[1] + 300.0, "hand-sized: {sized:?}");
    let right = bar.focused();
    bar.keys("cmd-d");
    let three = bar.widths();
    assert_eq!(three.len(), 3);
    let (r0, r3) = (sized[0] / sized[1], three[0] / three[1]);
    assert!(
        (r0 - r3).abs() < 0.02,
        "add keeps proportions: {sized:?} -> {three:?}"
    );
    // The new pane gets an equal share of the row (1/3 of the cell extent).
    let total: f32 = three.iter().sum();
    assert!(
        (three[2] - total / 3.0).abs() <= 1.0,
        "new pane is 1/3: {three:?}"
    );
    bar.keys("cmd-w");
    let back = bar.widths();
    for (a, b) in back.iter().zip(&sized) {
        assert!(
            (a - b).abs() <= 1.0,
            "close shares space back: {sized:?} -> {back:?}"
        );
    }
    assert_eq!(bar.focused(), right, "focus returns to the MRU pane");
}

#[test]
fn closing_the_last_pane_of_main_closes_the_tab() {
    let mut bar = open_bar(0);
    let before = bar.workspaces();
    assert_eq!(bar.layout().blocks().len(), 1);
    bar.keys("cmd-w");
    let after = bar.workspaces();
    assert_eq!(after.len(), before.len() - 1, "the TAB closed: {after:?}");
    assert!(!after.contains(&before[0]));
}

#[test]
fn closing_the_last_pane_of_a_page_closes_the_page() {
    let mut bar = open_bar(1);
    bar.keys("cmd-2");
    let pages = bar.pages();
    bar.keys("cmd-w");
    assert_eq!(bar.pages().len(), pages.len() - 1);
    assert_eq!(bar.workspaces().len(), 3, "the TAB stays");
}

#[test]
fn divider_drag_is_live_and_persists_once_on_release() {
    let mut bar = open_bar(0);
    bar.keys("cmd-d");
    let (node, axis, _) = bar.first_divider();
    let stored = bar.persisted();
    let start = bar.widths();
    bar.drag_divider(node, axis, -150.0, ALT, |b| {
        let live = b.widths();
        assert!(
            (live[0] - (start[0] - 150.0)).abs() <= 1.0,
            "live: {start:?} -> {live:?}"
        );
        assert_eq!(b.persisted(), stored, "nothing persisted mid-drag");
    });
    let done = bar.layout();
    assert_ne!(done, stored);
    assert_eq!(bar.persisted(), done, "persisted on release");
    let w = bar.widths();
    assert!((w[0] - (start[0] - 150.0)).abs() <= 1.0, "{w:?}");
}

#[test]
fn snap_to_thirds_and_halves_within_8px_and_not_beyond() {
    let mut bar = open_bar(0);
    bar.keys("cmd-d");
    bar.keys("cmd-d");
    // A | (B | C): the outer split's divider sits on the 1/3 line.
    let (node, axis, _) = bar.first_divider();
    let third = bar.gutter_centre(node);
    bar.drag_divider(node, axis, 12.0, Modifiers::none(), |_| {});
    let off = bar.gutter_centre(node);
    assert!(
        (off - (third + 12.0)).abs() <= 0.5,
        "12 px is beyond the snap: {off}"
    );
    bar.drag_divider(node, axis, -6.0, Modifiers::none(), |_| {});
    let snapped = bar.gutter_centre(node);
    assert!(
        (snapped - third).abs() <= 0.01,
        "6 px from 1/3 snaps: {snapped} vs {third}"
    );
    // `⌥` disables snapping.
    bar.drag_divider(node, axis, 5.0, ALT, |_| {});
    let free = bar.gutter_centre(node);
    assert!(
        (free - (third + 5.0)).abs() <= 0.5,
        "⌥ drag does not snap: {free}"
    );
    // The split's midpoint (1/2 of the row) is a snap line too.
    let area = bar.area();
    let half = area.x + area.w / 2.0;
    let here = bar.gutter_centre(node);
    bar.drag_divider(node, axis, half - here + 7.0, Modifiers::none(), |_| {});
    let mid = bar.gutter_centre(node);
    assert!(
        (mid - half).abs() <= 1.0,
        "snaps to the midpoint: {mid} vs {half}"
    );
}

#[test]
fn double_click_balances_the_chain_and_shift_cmd_e_balances_all() {
    let mut bar = open_bar(0);
    bar.keys("cmd-d");
    bar.keys("cmd-d");
    let (node, axis, _) = bar.first_divider();
    bar.drag_divider(node, axis, 140.0, ALT, |_| {});
    assert!(!all_close(&bar.widths(), 1.0));
    let at = bar.divider_centre(node);
    for click_count in 1..=2 {
        bar.cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        bar.cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count,
        });
        bar.cx.run_until_parked();
    }
    let w = bar.widths();
    assert!(all_close(&w, 1.0), "double-click balanced: {w:?}");
    assert_eq!(bar.persisted(), bar.layout(), "balance persists");

    bar.drag_divider(node, axis, -160.0, ALT, |_| {});
    assert!(!all_close(&bar.widths(), 1.0));
    bar.keys("cmd-shift-e");
    let w = bar.widths();
    assert!(all_close(&w, 1.0), "⇧⌘E balanced: {w:?}");
}

#[test]
fn window_resize_rescales_every_pane_proportionally() {
    let mut bar = open_bar(0);
    bar.keys("cmd-d");
    bar.keys("cmd-shift-d");
    let (node, axis, _) = bar.first_divider();
    bar.drag_divider(node, axis, 120.0, ALT, |_| {});
    let stored = bar.persisted();
    let (a0, r0) = (bar.area(), bar.rects());
    let c0 = bar.canvas().size;
    bar.cx
        .simulate_resize(size(c0.width + px(400.0), c0.height + px(240.0)));
    bar.cx.run_until_parked();
    let (a1, r1) = (bar.area(), bar.rects());
    assert!(a1.w > a0.w + 100.0, "the canvas grew: {a0:?} -> {a1:?}");
    assert_eq!(bar.persisted(), stored, "a resize never rewrites the ratios");
    let gap = bar.gap();
    let (sx, sy) = ((a1.w + gap) / (a0.w + gap), (a1.h + gap) / (a0.h + gap));
    for ((b0, p), (b1, q)) in r0.iter().zip(&r1) {
        assert_eq!(b0, b1);
        let ex = (p.w + gap) * sx - gap;
        let ey = (p.h + gap) * sy - gap;
        assert!(
            (q.w - ex).abs() <= 1.0 && (q.h - ey).abs() <= 1.0,
            "{p:?} -> {q:?}"
        );
    }
    // The drawn dividers follow the new geometry.
    let canvas = bar.canvas();
    for (n, ax, g) in bar.dividers() {
        let c = bar.divider_centre(n);
        let (want, got) = match ax {
            Axis::Horizontal => (g.x + g.w / 2.0, f32::from(c.x - canvas.origin.x)),
            Axis::Vertical => (g.y + g.h / 2.0, f32::from(c.y - canvas.origin.y)),
        };
        assert!((want - got).abs() <= 1.0, "divider {n}: {got} vs {want}");
    }
}

#[test]
fn panes_never_shrink_below_the_minimum() {
    let mut bar = open_bar(0);
    bar.keys("cmd-d");
    let (node, axis, _) = bar.first_divider();
    bar.drag_divider(node, axis, -3000.0, ALT, |_| {});
    let w = bar.widths();
    assert!(w[0] >= 120.0 - 0.5, "left pane kept 120 px: {w:?}");
    bar.drag_divider(node, axis, 6000.0, ALT, |_| {});
    let w = bar.widths();
    assert!(w[1] >= 120.0 - 0.5, "right pane kept 120 px: {w:?}");
    bar.keys("cmd-shift-d");
    let (node, axis, _) = bar
        .dividers()
        .into_iter()
        .find(|d| d.1 == Axis::Vertical)
        .expect("a row divider");
    bar.drag_divider(node, axis, 3000.0, ALT, |_| {});
    let h = bar.rects().iter().map(|(_, r)| r.h).fold(f32::INFINITY, f32::min);
    assert!(h >= 64.0 - 0.5, "no pane below 64 px tall: {h}");
}

#[test]
fn launchers_fill_five_columns_then_rows() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = memory_store();
    let mut model = WorkspaceModel::load(store).expect("load");
    open_new(&mut model, dir.path());
    let mut core = ShellCore::new(model, HotCwdBus::new("/home/closure"), view_kind::TERM);
    core.refresh().expect("refresh");
    let tab = core.active_tab_id().expect("tab");
    let bounds = Rect::new(0.0, 0.0, 1500.0, 900.0);
    let cols = |core: &ShellCore| {
        let mut xs: Vec<i32> = core
            .rects(bounds, 4.0)
            .iter()
            .map(|(_, r)| r.x.round() as i32)
            .collect();
        xs.sort();
        xs.dedup();
        xs.len()
    };
    for n in 2..=7 {
        let spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::FILES);
        let id = spec.block_id.clone();
        core.place_block(&tab, spec).expect("place");
        assert_eq!(core.focused(), Some(id), "placed pane takes focus");
        let want = n.min(5);
        assert_eq!(cols(&core), want, "{n} panes: {want} columns");
        if n <= 5 {
            let w: Vec<f32> = core.rects(bounds, 4.0).iter().map(|(_, r)| r.w).collect();
            assert!(all_close(&w, 1.0), "columns stay equal: {w:?}");
        }
    }
    // Panes 6 and 7 stacked under the two rightmost columns (rightmost first).
    let r = core.rects(bounds, 4.0);
    let tall = r.iter().filter(|(_, r)| r.h > 800.0).count();
    assert_eq!(tall, 3, "three columns still hold one pane");
    let xs: Vec<f32> = r.iter().filter(|(_, r)| r.h < 800.0).map(|(_, r)| r.x).collect();
    let max_x = r.iter().map(|(_, r)| r.x).fold(0.0, f32::max);
    assert!(
        xs.iter().any(|x| (x - max_x).abs() < 1.0),
        "the rightmost column split first"
    );
}
