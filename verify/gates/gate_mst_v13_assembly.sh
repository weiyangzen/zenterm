#!/usr/bin/env bash
# MST-009 oracle (headless): Zenterm v1.3 assembly (blueprints/V13_BENTO_REORDER_SPEC.md §2.3).
# Opens no windows: the reorder and bento suites run on the GPUI test platform; the release
# build packages the .app and dmg without launching them. The GUI probes are community testing
# (docs/COMMUNITY_TESTING.md, v1.3 checks).
. "$(dirname "$0")/../lib/env.sh"
python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-008", "PLT-009", "CHR-008", "CHR-009"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-008, PLT-009, CHR-008, CHR-009 accepted"
grep -q '^version = "1.3.0"' Cargo.toml || zt_fail "workspace version must be 1.3.0"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py
grep -q "v1.3 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks the v1.3 checks"
for p in "Drag the first TAB" "Drag the bar between two panes" "Double-click a bar" "Resize the window"; do
  grep -q "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.3 probe missing: $p"
done
zt_ok "v1.3 community-testing probes listed"
# The desktop app uses the shell that carries the v1.3 behaviour (no fork of the layout engine).
cargo tree -q -p zenterm-desktop -e normal | grep -q "zenterm-window-shell" || zt_fail "desktop does not link the window shell"
cargo tree -q -p zenterm-desktop -e normal | grep -q "zenterm-layout" || zt_fail "desktop does not link zenterm-layout"
zt_ok "desktop links zenterm-window-shell + zenterm-layout"
# non-regression: the v1.3 item oracles, then the v1.1 / v1.2 item oracles, on the assembled tree
for g in gate_plt_bento gate_chr_reorder gate_chr_bento \
  gate_plt_layout gate_plt_env gate_trm_env gate_chr_settings gate_trm_keys gate_trm_durable gate_chr_keys gate_chr_settings_env; do
  zt_step "non-regression $g" bash verify/gates/$g.sh
done
zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q
zt_step "release build" packaging/build_release.sh
[ -f target/release-bundle/Zenterm-1.3.0-arm64.dmg ] || zt_fail "missing Zenterm-1.3.0-arm64.dmg"
[ -x target/release-bundle/Zenterm.app/Contents/MacOS/zenterm-jobd ] || zt_fail ".app lacks zenterm-jobd"
grep -A1 CFBundleShortVersionString target/release-bundle/Zenterm.app/Contents/Info.plist | grep -q "1.3.0" \
  || zt_fail "Info.plist is not 1.3.0"
zt_step "codesign verify .app" codesign --verify --deep --strict target/release-bundle/Zenterm.app
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v13_assembly"
