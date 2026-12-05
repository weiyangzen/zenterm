#!/usr/bin/env bash
# TRM-004 oracle: zenterm-term-view GPUI terminal pane (BlockViewFactory "term") + golden scenes.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh; . verify/lib/golden.sh
C=targets/term/crates/zenterm-term-view
[ -f $C/Cargo.toml ] || zt_fail "missing crate zenterm-term-view"
[ -f $C/examples/golden.rs ] || zt_fail "missing examples/golden.rs (golden scene protocol)"
zt_crate_checks zenterm-term-view
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-term-view
for dep in zenterm-vt zenterm-pty zenterm-shell-integration zenterm-view-api gpui; do
  grep -q "^$dep" $C/Cargo.toml || zt_fail "zenterm-term-view must depend on $dep"
done
if grep -rnE 'rgb\(0x|rgba\(0x|hsla\([0-9]' $C/src | grep -v '^\s*//' | grep -vi test; then zt_fail "hard-coded colors (use DesignTokens / theme palette)"; fi
zt_ok "token-driven styling"
# Required behaviours must be covered by named crate tests (they ran above in cargo test; prove they exist and pass).
for t in cd_refused_when_busy cd_quoted_when_ready paste_needs_confirm box_drawing_geometry ime_marked_text link_click_verdict prompt_tick_colors; do
  out="$(cargo test -q -p zenterm-term-view "$t" 2>&1 || true)"
  echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required test '$t' missing or failing"; }
done
zt_ok "required behaviour tests present + passing"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
EOF
cat > "$T/t.rs" <<'EOF'
use zenterm_view_api::host::BlockViewFactory;
#[test]
fn factory_kind_is_term() {
    let f = zenterm_term_view::TermViewFactory::default();
    assert_eq!(f.kind(), zenterm_view_api::block::view_kind::TERM);
}
EOF
zt_blackbox trm_view "$T/deps.toml" "$T/t.rs"
mkdir -p target/golden/term-view
for scene in prompt search paste-confirm ime; do for theme in dark light; do
  out="target/golden/term-view/$scene-$theme.png"
  zt_step "golden render $scene/$theme" zt_golden_scene zenterm-term-view "$scene" "$theme" "$out"
  zt_step "golden sanity $scene/$theme" zt_golden_sanity "$out" "$theme" 60
done; done
if (cd target/golden/term-view && "$(zt_golden_tool)" compare prompt-dark.png search-dark.png 0.0005 >/dev/null); then zt_fail "search scene identical to prompt scene (pill not rendered)"; fi
if (cd target/golden/term-view && "$(zt_golden_tool)" compare prompt-dark.png paste-confirm-dark.png 0.0005 >/dev/null); then zt_fail "paste-confirm identical to prompt (toast not rendered)"; fi
zt_ok "scenes visually distinct"
zt_validate_stack
echo "PASS gate_trm_view"
