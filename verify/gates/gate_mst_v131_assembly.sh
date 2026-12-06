#!/usr/bin/env bash
# MST-010 oracle (headless): Zenterm v1.3.1 assembly (blueprints/V131_ENV_PASTE_SPEC.md §2.4).
# Opens no windows: the paste, theme and crash-restore suites run on the GPUI test platform; the
# release build packages the .app and dmg without launching them. The GUI probes are community
# testing (docs/COMMUNITY_TESTING.md, v1.3.1 checks). Publishing (commit, push, tag, GitHub
# pre-release) is the operator-authorised step after this gate, not part of it.
. "$(dirname "$0")/../lib/env.sh"
python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-009", "PLT-010", "PLT-011", "CHR-010", "CHR-011"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-009, PLT-010, PLT-011, CHR-010, CHR-011 accepted"
grep -q '^version = "1.3.1"' Cargo.toml || zt_fail "workspace version must be 1.3.1"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py

A=app/zenterm-desktop/src/app.rs
grep -q "read_theme_pin" $A || zt_fail "desktop must read the theme pin with read_theme_pin"
grep -q 'starts_with("theme")' $A && zt_fail "desktop still line-scans settings.toml for the theme"
grep -q 'deps.state_file = Some(paths::data_dir().join("ui-state.json"))' $A || zt_fail "desktop must pass ShellDeps::state_file"
zt_ok "desktop reads the theme pin and passes ui-state.json"

grep -q "v1.3.1 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks the v1.3.1 checks"
for p in "Paste bash" "Copy as bash" "sun / moon" "force-quit" "second display"; do
  grep -q "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.3.1 probe missing: $p"
done
zt_ok "v1.3.1 community-testing probes listed"
cargo tree -q -p zenterm-desktop -e normal | grep -q "zenterm-settings-view" || zt_fail "desktop does not link the settings view"
cargo tree -q -p zenterm-desktop -e normal | grep -q "zenterm-window-shell" || zt_fail "desktop does not link the window shell"
zt_ok "desktop links zenterm-window-shell + zenterm-settings-view"

# Non-regression on the assembled tree. gate_chr_theme_state chains gate_chr_settings_paste
# (→ gate_chr_settings_env, gate_chr_settings), gate_chr_bento and gate_chr_window_shell.
for g in gate_plt_env_import gate_plt_theme gate_chr_theme_state \
  gate_plt_bento gate_chr_reorder \
  gate_plt_layout gate_plt_env gate_trm_env gate_trm_keys gate_trm_durable gate_chr_keys; do
  zt_step "non-regression $g" bash verify/gates/$g.sh
done
zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q
zt_step "release build" packaging/build_release.sh
[ -f target/release-bundle/Zenterm-1.3.1-arm64.dmg ] || zt_fail "missing Zenterm-1.3.1-arm64.dmg"
[ -x target/release-bundle/Zenterm.app/Contents/MacOS/zenterm-jobd ] || zt_fail ".app lacks zenterm-jobd"
grep -A1 CFBundleShortVersionString target/release-bundle/Zenterm.app/Contents/Info.plist | grep -q "1.3.1" \
  || zt_fail "Info.plist is not 1.3.1"
zt_step "codesign verify .app" codesign --verify --deep --strict target/release-bundle/Zenterm.app
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v131_assembly"
