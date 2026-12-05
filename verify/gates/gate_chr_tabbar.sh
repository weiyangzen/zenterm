#!/usr/bin/env bash
# CHR-002 oracle: zenterm-two-layer-tabbar (34+30 px chrome, non-colliding shortcut router, tab geometry).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f targets/chrome/crates/zenterm-two-layer-tabbar/Cargo.toml ] || zt_fail "missing crate"
zt_crate_checks zenterm-two-layer-tabbar
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-two-layer-tabbar
if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' targets/chrome/crates/zenterm-two-layer-tabbar/src | grep -v '^\s*//' | grep -v test; then zt_fail "hard-coded colors (use DesignTokens)"; fi
grep -rq 'l1_height' targets/chrome/crates/zenterm-two-layer-tabbar/src || zt_fail "tabbar must size rows from tokens.geometry.l1_height/l2_height"
zt_ok "token-driven styling"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-two-layer-tabbar = { path = "@ROOT@/targets/chrome/crates/zenterm-two-layer-tabbar" }
EOF
cat > "$T/t.rs" <<'EOF'
use zenterm_two_layer_tabbar::*;
fn k(cmd: bool, opt: bool, ctrl: bool, shift: bool, key: &str) -> KeyChord { KeyChord { cmd, opt, ctrl, shift, key: key.into() } }
#[test]
fn grammar() {
    assert!(matches!(route_keystroke(&k(true, true, false, false, "1")), ChromeRoute::L1(L1Action::Jump(0))));
    assert!(matches!(route_keystroke(&k(true, true, false, false, "9")), ChromeRoute::L1(L1Action::Jump(8))));
    assert!(matches!(route_keystroke(&k(true, true, false, false, "]")), ChromeRoute::L1(L1Action::Next)));
    assert!(matches!(route_keystroke(&k(true, false, false, true, "o")), ChromeRoute::L1(L1Action::OpenFolder)));
    assert!(matches!(route_keystroke(&k(true, true, false, true, "left")), ChromeRoute::L1(L1Action::MoveLeft)));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "1")), ChromeRoute::L2(L2Action::Jump(0))));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "t")), ChromeRoute::L2(L2Action::NewTermTab)));
    assert!(matches!(route_keystroke(&k(true, false, false, true, "t")), ChromeRoute::L2(L2Action::NewWorktreeTab)));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "w")), ChromeRoute::L2(L2Action::CloseActive)));
    assert!(matches!(route_keystroke(&k(true, false, false, true, "]")), ChromeRoute::L2(L2Action::Next)));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "d")), ChromeRoute::Pane(PaneAction::SplitRight)));
    assert!(matches!(route_keystroke(&k(true, false, false, true, "d")), ChromeRoute::Pane(PaneAction::SplitDown)));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "m")), ChromeRoute::Pane(PaneAction::Magnify)));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "e")), ChromeRoute::Pane(PaneAction::OpenFiles)));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "f")), ChromeRoute::Pane(PaneAction::Search)));
    assert!(matches!(route_keystroke(&k(true, false, false, false, "up")), ChromeRoute::Pane(PaneAction::PromptPrev)));
}
#[test]
fn terminal_supremacy() {
    for key in "abcdefghijklmnopqrstuvwxyz[]\\/1234567890".chars() {
        for shift in [false, true] {
            assert!(matches!(route_keystroke(&k(false, false, true, shift, &key.to_string())), ChromeRoute::Terminal), "ctrl+{key} must reach the PTY");
            assert!(matches!(route_keystroke(&k(false, true, false, shift, &key.to_string())), ChromeRoute::Terminal), "opt+{key} must reach the PTY");
            assert!(matches!(route_keystroke(&k(false, false, false, shift, &key.to_string())), ChromeRoute::Terminal));
        }
    }
    for key in ["up", "down", "left", "right", "tab", "escape", "enter", "backspace"] {
        assert!(matches!(route_keystroke(&k(false, false, true, false, key)), ChromeRoute::Terminal));
    }
}
#[test]
fn zero_collisions() {
    let b = bindings();
    assert!(b.len() >= 30);
    let mut seen = std::collections::HashSet::new();
    for (chord, route) in &b {
        assert!(chord.cmd, "every chrome binding uses Cmd: {chord:?}");
        assert!(seen.insert(chord.clone()), "duplicate chord {chord:?}");
        assert_eq!(std::mem::discriminant(&route_keystroke(chord)), std::mem::discriminant(route), "bindings() and route_keystroke disagree for {chord:?}");
    }
    let l1 = b.iter().filter(|(_, r)| matches!(r, ChromeRoute::L1(_))).count();
    let l2 = b.iter().filter(|(_, r)| matches!(r, ChromeRoute::L2(_))).count();
    assert!(l1 >= 13 && l2 >= 13);
}
#[test]
fn tab_geometry() {
    let (g, of) = layout_tabs(&[50.0, 400.0, 120.0], 1000.0, 96.0, 220.0, 2.0);
    assert!(!of);
    assert_eq!(g.len(), 3);
    assert!((g[0].w - 96.0).abs() < 0.01 && (g[1].w - 220.0).abs() < 0.01 && (g[2].w - 120.0).abs() < 0.01);
    assert!((g[1].x - (g[0].x + g[0].w + 2.0)).abs() < 0.01);
    let (_, of) = layout_tabs(&[200.0; 12], 1000.0, 96.0, 220.0, 2.0);
    assert!(of, "12 tabs overflow 1000 px");
}
EOF
zt_blackbox chr_tabbar "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_chr_tabbar"
