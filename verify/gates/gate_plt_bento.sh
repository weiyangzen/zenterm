#!/usr/bin/env bash
# PLT-009 oracle: bento-box sizing engine in zenterm-layout (blueprints/V13_BENTO_REORDER_SPEC.md §2.2).
# Pure data; no window. Randomized trees from a fixed-seed LCG (deterministic).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
zt_crate_checks zenterm-layout
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-layout
if grep -q 'gpui' platform/crates/zenterm-layout/Cargo.toml; then zt_fail "layout must be pure data (no gpui)"; fi
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-layout = { path = "@ROOT@/platform/crates/zenterm-layout" }
serde_json = "1"
EOF
cat > "$T/t.rs" <<'EOF'
use zenterm_layout::*;
const B: Rect = Rect { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 };
const GAP: f32 = 4.0;
struct Lcg(u64);
impl Lcg { fn next(&mut self, n: u64) -> u64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (self.0 >> 33) % n } }
fn dirs() -> [Direction; 4] { [Direction::Left, Direction::Right, Direction::Up, Direction::Down] }

/// A random layout of `n` panes with random hand-sized ratios.
fn random_tree(rng: &mut Lcg, n: usize) -> LayoutState {
    let mut st = LayoutState::new();
    st.apply(&LayoutAction::Insert { block: BlockId::from("p0"), target: None, dir: Direction::Right }).unwrap();
    for i in 1..n {
        let blocks = st.blocks();
        let t = blocks[rng.next(blocks.len() as u64) as usize].clone();
        let d = dirs()[rng.next(4) as usize];
        st.apply(&LayoutAction::Insert { block: BlockId::from(format!("p{i}").as_str()), target: Some(t), dir: d }).unwrap();
    }
    for d in st.dividers(B, GAP) {
        let r = 0.2 + rng.next(60) as f32 / 100.0;
        st.apply(&LayoutAction::Resize { node: d.node, ratio: r }).unwrap();
    }
    st
}

/// Cells of every chain have equal pixel extent (gap-aware geometry: equal shares are equal pixels).
fn assert_chains_equal(st: &LayoutState) {
    let root = st.root.as_ref().unwrap();
    fn cells<'a>(n: &'a LayoutNode, axis: Axis, out: &mut Vec<&'a LayoutNode>) {
        match n { LayoutNode::Split { axis: a, first, second, .. } if *a == axis => { cells(first, axis, out); cells(second, axis, out); } _ => out.push(n) }
    }
    // Measured through the public geometry only: a leaf's pane rect, a split's divider span.
    let panes = st.compute_rects(B, GAP);
    let spans = st.dividers(B, GAP);
    let rect_of = |n: &LayoutNode| -> Rect {
        match n {
            LayoutNode::Leaf { block, .. } => panes.iter().find(|(b, _)| b == block).unwrap().1,
            LayoutNode::Split { id, .. } => spans.iter().find(|d| d.node == *id).unwrap().span,
        }
    };
    let mut chain_roots = Vec::new();
    fn find_roots<'a>(n: &'a LayoutNode, parent: Option<Axis>, out: &mut Vec<&'a LayoutNode>) {
        if let LayoutNode::Split { axis, first, second, .. } = n {
            if parent != Some(*axis) { out.push(n); }
            find_roots(first, Some(*axis), out); find_roots(second, Some(*axis), out);
        }
    }
    find_roots(root, None, &mut chain_roots);
    for cr in chain_roots {
        let LayoutNode::Split { axis, .. } = cr else { unreachable!() };
        let mut cs = Vec::new(); cells(cr, *axis, &mut cs);
        if cs.len() > 9 { continue; } // the 10 % ratio clamp binds beyond 9 cells
        let ext: Vec<f32> = cs.iter().map(|c| { let r = rect_of(c); if *axis == Axis::Horizontal { r.w } else { r.h } }).collect();
        let (lo, hi) = (ext.iter().copied().fold(f32::MAX, f32::min), ext.iter().copied().fold(0.0, f32::max));
        assert!(hi - lo <= 0.01, "chain {} not pixel-balanced: {ext:?}", cr.id());
    }
}

#[test]
fn balance_all_equalises_every_chain_and_is_idempotent() {
    let mut rng = Lcg(0x5eed);
    for round in 0..300 {
        let n = 1 + rng.next(9) as usize;
        let mut st = random_tree(&mut rng, n);
        st.apply(&LayoutAction::Balance { node: None }).unwrap();
        st.validate().unwrap();
        if n > 1 { assert_chains_equal(&st); }
        let once = st.clone();
        st.apply(&LayoutAction::Balance { node: None }).unwrap();
        assert_eq!(st, once, "round {round}: not idempotent");
        assert_eq!(st.blocks(), once.blocks());
    }
}

#[test]
fn chain_balance_touches_only_its_chain() {
    let mut rng = Lcg(0xbe70);
    for _ in 0..300 {
        let n = 2 + rng.next(8) as usize;
        let st = random_tree(&mut rng, n);
        let ds = st.dividers(B, GAP);
        let pick = ds[rng.next(ds.len() as u64) as usize].node;
        let mut after = st.clone();
        after.apply(&LayoutAction::Balance { node: Some(pick) }).unwrap();
        // Splits whose rect did not contain the picked split and are on another chain keep their ratio.
        let mut before_r = std::collections::HashMap::new();
        st.root.as_ref().unwrap().for_each_node(&mut |x| if let LayoutNode::Split { id, ratio, .. } = x { before_r.insert(*id, *ratio); });
        let mut changed = Vec::new();
        after.root.as_ref().unwrap().for_each_node(&mut |x| if let LayoutNode::Split { id, ratio, axis, .. } = x { if (before_r[id] - ratio).abs() > 1e-6 { changed.push((*id, *axis)); } });
        let pick_axis = ds.iter().find(|d| d.node == pick).unwrap().axis;
        assert!(changed.iter().all(|(_, a)| *a == pick_axis), "a split on the other axis changed");
        assert_eq!(after.blocks(), st.blocks());
    }
}

#[test]
fn dividers_ratio_at_and_snap_lines_agree_with_rects() {
    let mut rng = Lcg(0xd1d);
    for _ in 0..200 {
        let n = 2 + rng.next(7) as usize;
        let st = random_tree(&mut rng, n);
        let ds = st.dividers(B, GAP);
        assert_eq!(ds.len(), n - 1, "one divider per split");
        for d in &ds {
            let c = if d.axis == Axis::Horizontal { d.gutter.x + d.gutter.w / 2.0 } else { d.gutter.y + d.gutter.h / 2.0 };
            let r = st.ratio_at(d.node, c, B, GAP, (0.0, 0.0)).unwrap();
            let mut moved = st.clone();
            moved.apply(&LayoutAction::Resize { node: d.node, ratio: r }).unwrap();
            for ((ba, ra), (bb, rb)) in moved.compute_rects(B, GAP).iter().zip(st.compute_rects(B, GAP).iter()) {
                assert_eq!(ba, bb);
                let close = (ra.x - rb.x).abs() < 0.01 && (ra.y - rb.y).abs() < 0.01 && (ra.w - rb.w).abs() < 0.01 && (ra.h - rb.h).abs() < 0.01;
                assert!(close, "ratio_at(centre) is the current ratio: {ra:?} vs {rb:?}");
            }
            let lines = st.snap_lines(d.node, B, GAP);
            assert!(!lines.is_empty());
            let (s0, se) = if d.axis == Axis::Horizontal { (d.span.x, d.span.w) } else { (d.span.y, d.span.h) };
            assert!(lines.iter().all(|l| *l > s0 && *l < s0 + se), "snap lines inside the split");
            assert!(lines.windows(2).all(|w| w[0] < w[1]), "sorted, deduplicated");
            // Snapping onto a line and resizing puts the gutter centre on that line.
            for l in &lines {
                let r = st.ratio_at(d.node, *l, B, GAP, (0.0, 0.0)).unwrap();
                if !(MIN_RATIO + 1e-4..=MAX_RATIO - 1e-4).contains(&r) { continue; }
                let mut m = st.clone();
                m.apply(&LayoutAction::Resize { node: d.node, ratio: r }).unwrap();
                let g = m.dividers(B, GAP).into_iter().find(|x| x.node == d.node).unwrap();
                let gc = if d.axis == Axis::Horizontal { g.gutter.x + g.gutter.w / 2.0 } else { g.gutter.y + g.gutter.h / 2.0 };
                assert!((gc - l).abs() < 0.05, "gutter at {gc}, line {l}");
            }
        }
    }
}

#[test]
fn a_balanced_row_snaps_exactly_to_its_own_dividers_and_scales_with_the_window() {
    let mut st = LayoutState::new();
    for (i, t) in [(0, None), (1, Some("p0")), (2, Some("p1")), (3, Some("p2"))] {
        st.apply(&LayoutAction::Insert { block: BlockId::from(format!("p{i}").as_str()), target: t.map(BlockId::from), dir: Direction::Right }).unwrap();
    }
    st.apply(&LayoutAction::Balance { node: None }).unwrap();
    for w in [800.0_f32, 1440.0, 2560.0] {
        let b = Rect::new(0.0, 0.0, w, 900.0);
        let rs = st.compute_rects(b, GAP);
        let expect = (w - 3.0 * GAP) / 4.0;
        for (_, r) in &rs { assert!((r.w - expect).abs() <= 0.01, "window {w}: {} vs {expect}", r.w); }
        for d in st.dividers(b, GAP) {
            let c = d.gutter.x + d.gutter.w / 2.0;
            assert!(st.snap_lines(d.node, b, GAP).iter().any(|l| (l - c).abs() <= 0.01), "balanced divider sits exactly on a snap line");
            // Snapping to that line and converting back gives the balanced ratio again.
            let r = st.ratio_at(d.node, c, b, GAP, (0.0, 0.0)).unwrap();
            let mut again = st.clone();
            again.apply(&LayoutAction::Resize { node: d.node, ratio: r }).unwrap();
            assert_eq!(again.compute_rects(b, GAP).len(), rs.len());
            for ((_, p), (_, q)) in rs.iter().zip(again.compute_rects(b, GAP)) { assert!((p.w - q.w).abs() <= 0.01); }
        }
    }
    assert_eq!(snap(10.0, &[18.0, 30.0], 8.0), 18.0);
    assert_eq!(snap(10.0, &[18.5], 8.0), 10.0);
    assert_eq!(snap(24.0, &[18.0, 30.0], 8.0), 18.0, "ties go to the first line");
}

#[test]
fn add_close_place_keep_balanced_layouts_balanced() {
    let mut rng = Lcg(0xadd);
    for round in 0..300 {
        let mut st = LayoutState::new();
        let mut live: Vec<String> = Vec::new();
        for step in 0..14 {
            let name = format!("r{round}s{step}");
            let op = rng.next(10);
            if op < 4 && !live.is_empty() {
                let t = live[rng.next(live.len() as u64) as usize].clone();
                st.apply(&LayoutAction::Add { block: BlockId::from(name.as_str()), target: Some(BlockId::from(t.as_str())), dir: dirs()[rng.next(4) as usize] }).unwrap();
                live.push(name);
            } else if op < 7 || live.is_empty() {
                st.apply(&LayoutAction::Place { block: BlockId::from(name.as_str()) }).unwrap();
                live.push(name);
            } else if live.len() > 1 {
                let i = rng.next(live.len() as u64) as usize;
                let gone = live.remove(i);
                st.apply(&LayoutAction::Close { block: BlockId::from(gone.as_str()) }).unwrap();
            }
            st.validate().unwrap();
            assert!(st.focused().is_some(), "something is always focused");
            if live.len() > 1 { assert_chains_equal(&st); }
            let mut sorted = st.blocks().into_iter().map(|b| b.to_string()).collect::<Vec<_>>(); sorted.sort();
            let mut want = live.clone(); want.sort();
            assert_eq!(sorted, want);
        }
    }
}

#[test]
fn close_preserves_the_proportions_of_hand_sized_chains() {
    let mut rng = Lcg(0xc105e);
    for _ in 0..200 {
        let n = 3 + rng.next(6) as usize;
        let mut st = random_tree(&mut rng, n);
        let blocks = st.blocks();
        let gone = blocks[rng.next(blocks.len() as u64) as usize].clone();
        let before = st.compute_rects(B, 0.0);
        st.apply(&LayoutAction::Close { block: gone.clone() }).unwrap();
        let after = st.compute_rects(B, 0.0);
        // Every surviving pane only grows (the freed space is shared, nobody shrinks).
        for (b, r) in &after {
            let (_, o) = before.iter().find(|(x, _)| x == b).unwrap();
            assert!(r.w * r.h >= o.w * o.h * 0.999 - 1.0, "{b} shrank: {o:?} -> {r:?}");
        }
    }
}

#[test]
fn balance_round_trips_through_json_and_old_logs_replay_unchanged() {
    let a = LayoutAction::Balance { node: Some(3) };
    let v = serde_json::to_value(&a).unwrap();
    assert_eq!(v, serde_json::json!({"action": "balance", "node": 3}));
    assert_eq!(serde_json::from_value::<LayoutAction>(v).unwrap(), a);
    // v1.0 semantics of Insert / Remove are unchanged: a new split halves its target.
    let st = replay(&[
        LayoutAction::Insert { block: BlockId::from("a"), target: None, dir: Direction::Right },
        LayoutAction::Insert { block: BlockId::from("b"), target: None, dir: Direction::Right },
        LayoutAction::Insert { block: BlockId::from("c"), target: None, dir: Direction::Right },
    ]).unwrap();
    let w: Vec<f32> = st.compute_rects(B, 0.0).into_iter().map(|(_, r)| r.w).collect();
    assert_eq!(w, vec![720.0, 360.0, 360.0]);
}
EOF
zt_blackbox plt_bento "$T/deps.toml" "$T/t.rs"
zt_step "non-regression gate_plt_layout (replay fixtures)" bash verify/gates/gate_plt_layout.sh
zt_validate_stack
echo "PASS gate_plt_bento"
