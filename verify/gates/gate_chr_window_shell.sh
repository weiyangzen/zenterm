#!/usr/bin/env bash
# CHR-003 oracle: zenterm-window-shell (GPUI window, tiling canvas, rail, ShellHostApi) + golden scenes.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/golden.sh
C=targets/chrome/crates/zenterm-window-shell
[ -f $C/Cargo.toml ] || zt_fail "missing crate zenterm-window-shell"
[ -f $C/examples/golden.rs ] || zt_fail "missing examples/golden.rs (golden scene protocol)"
zt_crate_checks zenterm-window-shell
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-window-shell
for dep in zenterm-layout zenterm-cwd zenterm-store zenterm-workspace-model zenterm-two-layer-tabbar zenterm-view-api gpui; do
  grep -q "^$dep" $C/Cargo.toml || zt_fail "zenterm-window-shell must depend on $dep"
done
for sym in 'pub struct WindowShell' 'pub struct ShellDeps' 'pub fn open_main_window' 'impl ShellHostApi for' 'compute_rects' 'set_focus' 'set_context' 'drop_target\|on_drop'; do
  grep -rq "$sym" $C/src || zt_fail "contract symbol/wiring missing: $sym"
done
zt_ok "contract surface present"
if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' $C/src | grep -v '^\s*//' | grep -vi test; then zt_fail "hard-coded colors (use DesignTokens)"; fi
grep -rq 'focus_ring\|ring_width' $C/src || zt_fail "focus ring must come from tokens.geometry"
grep -rq 'inactive' $C/src || zt_fail "inactive header opacity must come from tokens"
zt_ok "token-driven styling"
for t in focus_sets_hot_cwd_focus context_follows_active_tab layout_persist_roundtrip unknown_view_kind_placeholder magnify_toggle reduce_motion_disables_animation; do
  out="$(cargo test -q -p zenterm-window-shell "$t" 2>&1 || true)"
  echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required test '$t' missing or failing"; }
done
zt_ok "required behaviour tests present + passing"
mkdir -p target/golden/window-shell
for scene in ws1 ws4 ws12 worktree split zoom; do for theme in dark light; do
  out="target/golden/window-shell/$scene-$theme.png"
  zt_step "golden render $scene/$theme" zt_golden_scene zenterm-window-shell "$scene" "$theme" "$out"
  zt_step "golden sanity $scene/$theme" zt_golden_sanity "$out" "$theme" 40
done; done
G="$(zt_golden_tool)"; D=target/golden/window-shell
for pair in "ws1 ws12" "split zoom" "ws4 worktree"; do set -- $pair
  if "$G" compare "$D/$1-dark.png" "$D/$2-dark.png" 0.0005 >/dev/null; then zt_fail "scenes $1 and $2 render identically"; fi
done
zt_ok "scenes visually distinct"
zt_validate_stack
echo "PASS gate_chr_window_shell"
