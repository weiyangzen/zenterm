#!/usr/bin/env bash
# FIL-003 oracle: zenterm-files-view (files/preview BlockViewFactory) + zenterm-side-widgets + golden scenes.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh; . verify/lib/golden.sh
V=targets/files/crates/zenterm-files-view; W=targets/files/crates/zenterm-side-widgets
[ -f $V/Cargo.toml ] || zt_fail "missing crate zenterm-files-view"
[ -f $W/Cargo.toml ] || zt_fail "missing crate zenterm-side-widgets"
[ -f $V/examples/golden.rs ] || zt_fail "missing examples/golden.rs (golden scene protocol)"
zt_crate_checks zenterm-files-view zenterm-side-widgets
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-files-view zenterm-side-widgets
for dep in zenterm-files-model zenterm-file-preview zenterm-view-api gpui; do
  grep -q "^$dep" $V/Cargo.toml || zt_fail "zenterm-files-view must depend on $dep"
done
grep -rq 'uniform_list' $V/src || zt_fail "directory table must be virtualized (uniform_list)"
grep -rq 'Following' $V/src && grep -rq 'Pinned' $V/src || zt_fail "Following/Pinned header pill missing"
if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' $V/src $W/src | grep -v '^\s*//' | grep -vi test; then zt_fail "hard-coded colors (use DesignTokens)"; fi
if grep -rnE '\.focus\(|focus_handle\(\)\.focus' $V/src | grep -i 'hot_cwd\|on_hot'; then zt_fail "hot-CWD update path must never take focus"; fi
zt_ok "static craft/security checks"
for t in hot_cwd_update_never_focuses cd_here_disabled_when_busy quick_edit_dirty_and_save visible_rows_only signal_requires_confirm pid_reuse_check; do
  out="$(cargo test -q -p zenterm-files-view -p zenterm-side-widgets "$t" 2>&1 || true)"
  echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required test '$t' missing or failing"; }
done
zt_ok "required behaviour tests present + passing"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-files-view = { path = "@ROOT@/targets/files/crates/zenterm-files-view" }
zenterm-side-widgets = { path = "@ROOT@/targets/files/crates/zenterm-side-widgets" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
EOF
cat > "$T/t.rs" <<'EOF'
use zenterm_view_api::block::view_kind;
use zenterm_view_api::host::BlockViewFactory;
#[test]
fn factory_kinds() {
    assert_eq!(zenterm_files_view::FilesViewFactory::default().kind(), view_kind::FILES);
    assert_eq!(zenterm_files_view::PreviewViewFactory::default().kind(), view_kind::PREVIEW);
    assert_eq!(zenterm_side_widgets::SysinfoFactory::default().kind(), view_kind::SYSINFO);
    assert_eq!(zenterm_side_widgets::ProcessesFactory::default().kind(), view_kind::PROCESSES);
}
EOF
zt_blackbox fil_view "$T/deps.toml" "$T/t.rs"
mkdir -p target/golden/files-view
for scene in following pinned preview-md preview-code big; do for theme in dark light; do
  out="target/golden/files-view/$scene-$theme.png"
  zt_step "golden render $scene/$theme" zt_golden_scene zenterm-files-view "$scene" "$theme" "$out"
  zt_step "golden sanity $scene/$theme" zt_golden_sanity "$out" "$theme" 40
done; done
G="$(zt_golden_tool)"; D=target/golden/files-view
for pair in "following pinned" "preview-md preview-code" "following big"; do set -- $pair
  if "$G" compare "$D/$1-dark.png" "$D/$2-dark.png" 0.0005 >/dev/null; then zt_fail "scenes $1 and $2 render identically"; fi
done
zt_ok "scenes visually distinct"
zt_validate_stack
echo "PASS gate_fil_view"
