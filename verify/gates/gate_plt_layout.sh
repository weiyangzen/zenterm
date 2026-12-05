#!/usr/bin/env bash
# PLT-004 oracle: zenterm-layout binary tiling tree + focus stack + deterministic replay.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f platform/crates/zenterm-layout/Cargo.toml ] || zt_fail "missing crate zenterm-layout"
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
fn b(s: &str) -> BlockId { BlockId::from(s) }
const B: Rect = Rect { x: 0.0, y: 0.0, w: 1200.0, h: 800.0 };

fn check_tiling(st: &LayoutState, gap: f32) {
    st.validate().unwrap();
    if st.magnified.is_some() || st.ephemeral.is_some() { return; }
    let rs = st.compute_rects(B, gap);
    assert_eq!(rs.len(), st.blocks().len());
    for (i, (_, a)) in rs.iter().enumerate() {
        assert!(a.w > 0.0 && a.h > 0.0);
        assert!(a.x >= -0.01 && a.y >= -0.01 && a.x + a.w <= B.w + 0.01 && a.y + a.h <= B.h + 0.01, "inside bounds");
        for (_, c) in rs.iter().skip(i + 1) {
            let ox = (a.x + a.w).min(c.x + c.w) - a.x.max(c.x);
            let oy = (a.y + a.h).min(c.y + c.h) - a.y.max(c.y);
            assert!(ox <= 0.01 || oy <= 0.01, "no overlap");
        }
    }
    if gap == 0.0 && !rs.is_empty() {
        let area: f32 = rs.iter().map(|(_, r)| r.w * r.h).sum();
        assert!((area - B.w * B.h).abs() < 1.0, "exact tiling without gaps");
    }
}

#[test]
fn insert_split_focus_remove() {
    let mut s = LayoutState::new();
    s.apply(&LayoutAction::Insert { block: b("t1"), target: None, dir: Direction::Right }).unwrap();
    s.apply(&LayoutAction::Insert { block: b("t2"), target: None, dir: Direction::Right }).unwrap();
    s.apply(&LayoutAction::Insert { block: b("f1"), target: Some(b("t2")), dir: Direction::Down }).unwrap();
    assert_eq!(s.blocks(), vec![b("t1"), b("t2"), b("f1")]);
    s.apply(&LayoutAction::Focus { block: b("t2") }).unwrap();
    s.apply(&LayoutAction::Focus { block: b("f1") }).unwrap();
    assert_eq!(s.focused(), Some(&b("f1")));
    assert_eq!(s.focus_stack[1], b("t2"), "MRU keeps previous focus");
    s.apply(&LayoutAction::Remove { block: b("f1") }).unwrap();
    assert_eq!(s.focused(), Some(&b("t2")), "removing focused falls back to MRU");
    check_tiling(&s, 0.0); check_tiling(&s, 4.0);
    let rs = s.compute_rects(B, 0.0);
    assert!(rs[0].1.x < rs[1].1.x, "Right split puts new block on the right");
}

#[test]
fn errors_are_atomic() {
    let mut s = LayoutState::new();
    s.apply(&LayoutAction::Insert { block: b("a"), target: None, dir: Direction::Right }).unwrap();
    let before = s.clone();
    assert!(s.apply(&LayoutAction::Insert { block: b("a"), target: None, dir: Direction::Right }).is_err(), "duplicate");
    assert!(s.apply(&LayoutAction::Remove { block: b("zz") }).is_err());
    assert!(s.apply(&LayoutAction::Focus { block: b("zz") }).is_err());
    assert_eq!(s, before);
}

#[test]
fn magnify_ephemeral_swap_move() {
    let mut s = replay(&[
        LayoutAction::Insert { block: b("a"), target: None, dir: Direction::Right },
        LayoutAction::Insert { block: b("b"), target: None, dir: Direction::Right },
        LayoutAction::Insert { block: b("c"), target: Some(b("a")), dir: Direction::Down },
    ]).unwrap();
    s.apply(&LayoutAction::ToggleMagnify { block: b("b") }).unwrap();
    let rs = s.compute_rects(B, 4.0);
    let (_, r) = rs.iter().find(|(id, _)| *id == b("b")).unwrap();
    assert!((r.w - B.w).abs() < 0.5 && (r.h - B.h).abs() < 0.5, "magnified fills bounds");
    s.apply(&LayoutAction::ToggleMagnify { block: b("b") }).unwrap();
    assert!(s.magnified.is_none());
    s.apply(&LayoutAction::Swap { a: b("a"), b: b("b") }).unwrap();
    assert_eq!(s.blocks()[0], b("b"));
    s.apply(&LayoutAction::SetEphemeral { block: b("e") }).unwrap();
    let rs = s.compute_rects(B, 4.0);
    assert_eq!(rs.last().unwrap().0, b("e"), "ephemeral overlay drawn last");
    s.apply(&LayoutAction::PromoteEphemeral { dir: Direction::Right }).unwrap();
    assert!(s.ephemeral.is_none() && s.blocks().contains(&b("e")));
    s.apply(&LayoutAction::Move { block: b("e"), target: b("c"), zone: DropZone::Left }).unwrap();
    check_tiling(&s, 0.0);
}

#[test]
fn drop_zones_and_focus_direction() {
    let s = replay(&[
        LayoutAction::Insert { block: b("l"), target: None, dir: Direction::Right },
        LayoutAction::Insert { block: b("r"), target: None, dir: Direction::Right },
    ]).unwrap();
    assert_eq!(s.drop_target(B, 0.0, 1190.0, 400.0), Some((b("r"), DropZone::Right)));
    assert_eq!(s.drop_target(B, 0.0, 900.0, 400.0), Some((b("r"), DropZone::Center)));
    assert_eq!(s.drop_target(B, 0.0, 300.0, 5.0), Some((b("l"), DropZone::Top)));
    let mut s2 = s.clone();
    s2.apply(&LayoutAction::Focus { block: b("r") }).unwrap();
    s2.apply(&LayoutAction::FocusDirection { dir: Direction::Left }).unwrap();
    assert_eq!(s2.focused(), Some(&b("l")));
}

#[test]
fn resize_clamped_and_json_roundtrip() {
    let mut s = replay(&[
        LayoutAction::Insert { block: b("a"), target: None, dir: Direction::Right },
        LayoutAction::Insert { block: b("b"), target: None, dir: Direction::Right },
    ]).unwrap();
    let id = match s.root.as_ref().unwrap() { LayoutNode::Split { id, .. } => *id, _ => panic!("split root") };
    s.apply(&LayoutAction::Resize { node: id, ratio: 0.0 }).unwrap();
    match s.root.as_ref().unwrap() { LayoutNode::Split { ratio, .. } => assert!(*ratio >= 0.1 - 1e-6), _ => unreachable!() }
    let v = s.to_json();
    assert_eq!(LayoutState::from_json(&v).unwrap(), s);
    assert!(LayoutState::from_json(&serde_json::json!({"root": 5})).is_err());
}

#[test]
fn randomized_replay_invariants() {
    // deterministic LCG; 2000 random actions over up to 12 blocks
    let mut x: u64 = 0x5eed;
    let mut rnd = |n: u64| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 33) % n };
    let mut s = LayoutState::new();
    let dirs = [Direction::Left, Direction::Right, Direction::Up, Direction::Down];
    let mut next = 0;
    for _ in 0..2000 {
        let blocks = s.blocks();
        let act = match rnd(6) {
            0 | 1 if blocks.len() < 12 => { next += 1; LayoutAction::Insert { block: b(&format!("b{next}")), target: blocks.get(rnd(blocks.len().max(1) as u64) as usize).cloned(), dir: dirs[rnd(4) as usize] } }
            2 if !blocks.is_empty() => LayoutAction::Remove { block: blocks[rnd(blocks.len() as u64) as usize].clone() },
            3 if !blocks.is_empty() => LayoutAction::Focus { block: blocks[rnd(blocks.len() as u64) as usize].clone() },
            4 if blocks.len() >= 2 => LayoutAction::Swap { a: blocks[0].clone(), b: blocks[blocks.len() - 1].clone() },
            _ if !blocks.is_empty() => LayoutAction::FocusDirection { dir: dirs[rnd(4) as usize] },
            _ => { next += 1; LayoutAction::Insert { block: b(&format!("b{next}")), target: None, dir: Direction::Right } }
        };
        let _ = s.apply(&act);
        check_tiling(&s, 0.0);
        if let Some(f) = s.focused() { assert!(s.blocks().contains(f)); }
    }
}

#[test]
fn compute_rects_is_fast() {
    let mut s = LayoutState::new();
    for i in 0..16 { s.apply(&LayoutAction::Insert { block: b(&format!("p{i}")), target: None, dir: if i % 2 == 0 { Direction::Right } else { Direction::Down } }).unwrap(); }
    let t = std::time::Instant::now();
    let mut n = 0;
    for _ in 0..20_000 { n += s.compute_rects(B, 4.0).len(); }
    assert_eq!(n, 320_000);
    let el = t.elapsed();
    assert!(el.as_millis() < 1500, "20k layouts of 16 panes took {el:?}");
}
EOF
zt_blackbox plt_layout "$T/deps.toml" "$T/t.rs" --release
zt_validate_stack
echo "PASS gate_plt_layout"
