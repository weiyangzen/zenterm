#!/usr/bin/env bash
# CHR-004 oracle: chrome leaf closure — sub-gates, closure suite with mock factories, LRN-006 worktree-name corpus,
# zero shortcut collision, golden baselines (Dark/Light x ws1/ws4/ws12/worktree/split/zoom).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh; . verify/lib/golden.sh
for g in chr_workspace_model chr_tabbar chr_window_shell; do zt_step "sub-gate $g" bash verify/gates/gate_$g.sh; done
CL=targets/chrome/tests/closure
[ -f $CL/Cargo.toml ] || zt_fail "missing $CL (closure test crate, standalone [workspace])"
for t in layer1_crud_duplicate_select layer1_last_workspace_guard layer2_term_and_worktree_lifecycle worktree_name_injection_rejected worktree_dirty_refuse_close zero_shortcut_collision split_magnify_focus_stack_invariance mock_factory_mounting; do
  grep -rq "fn $t" $CL || zt_fail "closure crate lacks test '$t'"
done
grep -rq 'BlockViewFactory' $CL || zt_fail "closure suite must use mock BlockViewFactory stubs"
zt_step "closure tests" env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path $CL/Cargo.toml -- --test-threads=1
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-workspace-model = { path = "@ROOT@/targets/chrome/crates/zenterm-workspace-model" }
zenterm-two-layer-tabbar = { path = "@ROOT@/targets/chrome/crates/zenterm-two-layer-tabbar" }
serde_json = "1"
EOF
cat > "$T/t.rs" <<'EOF'
use serde_json::Value;
fn walk(p: &std::path::Path, v: &mut Vec<Value>) {
    for e in std::fs::read_dir(p).unwrap() { let e = e.unwrap().path();
        if e.is_dir() { walk(&e, v) } else if e.extension().is_some_and(|x| x == "json") {
            match serde_json::from_str(&std::fs::read_to_string(&e).unwrap()).unwrap() { Value::Array(a) => v.extend(a), o => v.push(o) } } }
}
#[test]
fn worktree_name_corpus_rejected() {
    let mut v = vec![]; walk(std::path::Path::new("@ROOT@/platform/learn_fixtures/security"), &mut v);
    let mut n = 0;
    for c in v.iter().filter(|c| c["surface"] == "worktree_name") {
        let p = c["payload"].as_str().unwrap();
        assert!(zenterm_workspace_model::validate_worktree_name(p).is_err(), "{}: accepted {p:?}", c["id"]);
        n += 1;
    }
    assert!(n >= 2, "worktree_name corpus too small ({n})");
    for ok in ["feat-x", "fix_1.2", "a"] { assert!(zenterm_workspace_model::validate_worktree_name(ok).is_ok(), "{ok}"); }
}
#[test]
fn bindings_unique_and_ctrl_passthrough() {
    use zenterm_two_layer_tabbar::*;
    let b = bindings();
    let mut seen = std::collections::HashSet::new();
    for (k, _) in &b { assert!(seen.insert(k.clone()), "duplicate chord {k:?}"); assert!(k.cmd, "binding without Cmd: {k:?}"); }
    for key in "abcdefghijklmnopqrstuvwxyz[]\\".chars() {
        for shift in [false, true] { for opt in [false, true] {
            let k = KeyChord { cmd: false, opt, ctrl: true, shift, key: key.to_string() };
            assert!(matches!(route_keystroke(&k), ChromeRoute::Terminal), "Ctrl chord stolen: {k:?}");
        } }
    }
}
EOF
zt_blackbox chr_closure "$T/deps.toml" "$T/t.rs"
APP=verify/golden_approved/chrome.sha256
[ -s "$APP" ] || zt_fail "no master-approved chrome golden baselines ($APP)"
(cd targets/chrome/tests/golden && shasum -a 256 -c "$ZT_ROOT/$APP" >/dev/null) || zt_fail "golden baselines differ from master approval"
for scene in ws1 ws4 ws12 worktree split zoom; do for theme in dark light; do
  grep -q " $scene-$theme.png$" "$APP" || zt_fail "approved baselines lack $scene-$theme.png"
done; done
while read -r _ f; do scene="${f%-*}"; theme="${f##*-}"; theme="${theme%.png}"
  out="target/golden/window-shell/fresh-$f"
  zt_step "re-render $f" zt_golden_scene zenterm-window-shell "$scene" "$theme" "$out"
  zt_step "compare $f" zt_golden_compare "$out" "targets/chrome/tests/golden/$f" 0.03
done < "$APP"
zt_step "unsafe audit (whole chrome leaf)" python3 verify/lib/unsafe_audit.py zenterm-workspace-model zenterm-two-layer-tabbar zenterm-window-shell
zt_validate_stack
echo "PASS gate_chr_closure"
