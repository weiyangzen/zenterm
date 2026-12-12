#!/usr/bin/env bash
# CHR-018 oracle: Bounded LRU mount/hibernation pool, Virtualized 206+ Canvas Viewport,
# O(1) ShellCore active-tab-only refresh + bounded tab cache, HostsView visibility pause,
# and bento non-regression.
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-window-shell zenterm-hosts-view
zt_step "unsafe audit (window-shell + hosts-view)" python3 verify/lib/unsafe_audit.py zenterm-window-shell zenterm-hosts-view

# Static CHR-018 invariants
grep -q "compute_virtual_grid" targets/chrome/crates/zenterm-window-shell/src/view/render.rs \
  || zt_fail "render.rs must implement virtualized canvas grid viewport"
grep -q "evict_lru_views" targets/chrome/crates/zenterm-window-shell/src/view/mod.rs \
  || zt_fail "WindowShell must implement bounded LRU view hibernation"
grep -q "load_with_limits" targets/chrome/crates/zenterm-window-shell/src/window.rs \
  || zt_fail "window.rs must load WorkspaceModel with ScaleSettings limits"
grep -q "load_with_limits" targets/chrome/crates/zenterm-window-shell/src/view/mod.rs \
  || zt_fail "reload_model must load WorkspaceModel with ScaleSettings limits"
! grep -q "self.ensure_workspace(&ws)" targets/chrome/crates/zenterm-window-shell/src/state.rs \
  || zt_fail "ShellCore::refresh must NOT eagerly hydrate every tab of a workspace"
grep -q "fn set_visible" targets/chrome/crates/zenterm-hosts-view/src/view.rs \
  || zt_fail "HostsBlock must implement BlockView::set_visible"
zt_ok "static CHR-018 invariants (virtual canvas, LRU hibernation, active-tab refresh, hosts visibility)"

CL=targets/chrome/tests/closure
zt_step "closure: v170 extreme-scale 206-block + 64-tab hibernation suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1 v170_scale

zt_step "closure: full chrome non-regression suite" \
  env CARGO_TARGET_DIR="$ZT_ROOT/target/closure-chrome" cargo test --manifest-path "$CL/Cargo.toml" -- --test-threads=1

zt_validate_stack
echo "PASS gate_chr_v170_shell_canvas"
