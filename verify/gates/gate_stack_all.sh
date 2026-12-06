#!/usr/bin/env bash
# MST-005 oracle: final v1.0 release + closure. Every other item accepted, full validation, release
# artifacts (ad-hoc-signed .app/.dmg, static musl zenterm-sh <= 6 MB), Linux desktop compile check,
# CycloneDX SBOM, security receipts, zero upstream legacy files, closure report.
. "$(dirname "$0")/../lib/env.sh"
python3 - <<'PY' || zt_fail "open items remain"
import re, glob, sys
bad = []
for f in sorted(glob.glob("blueprints/*_Blueprint.md")):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        if m.group(2) != "MST-005" and m.group(1) != "x": bad.append(f"{m.group(2)}=[{m.group(1)}]")
if bad: print("not accepted:", " ".join(bad)); sys.exit(1)
PY
zt_ok "every item except MST-005 accepted"
zt_validate_stack
zt_step "b3ehive export-ir" python3 "$B3_SCRIPTS/validate_blueprint_stack.py" export-ir blueprints/blueprint_stack.json --repo-root "$ZT_ROOT"
zt_step "wave-1 leaves closure (re-run)" bash verify/gates/gate_mst_wave1_leaves.sh
zt_step "desktop E2E (re-run)" bash verify/gates/gate_mst_desktop_e2e.sh
[ -x packaging/build_release.sh ] || zt_fail "missing packaging/build_release.sh"
zt_step "release build" packaging/build_release.sh
O=target/release-bundle
APP="$O/Zenterm.app"; [ -d "$APP" ] || zt_fail "missing $APP"
/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist" | grep -q '^dev\.zenkit\.zenterm$' || zt_fail "bundle id"
/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist" | grep -q '^1\.0\.0$' || zt_fail "bundle version"
zt_step "codesign verify .app" codesign --verify --deep --strict "$APP"
file "$APP/Contents/MacOS/zenterm-desktop" | grep -q arm64 || zt_fail ".app binary not arm64"
DMG="$(ls $O/Zenterm-1.0.0-arm64.dmg 2>/dev/null)"; [ -n "$DMG" ] || zt_fail "missing dmg"
zt_step "hdiutil verify dmg" hdiutil verify "$DMG"
for t in aarch64-apple-darwin x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  b="$O/zenterm-sh-$t"; [ -f "$b" ] || zt_fail "missing $b"
  sz=$(stat -f%z "$b"); [ "$sz" -le 6291456 ] || zt_fail "$b is $sz bytes > 6 MB"
  case $t in *musl) file "$b" | grep -q 'statically linked' || zt_fail "$b not static";; esac
  zt_ok "zenterm-sh $t: $sz bytes"
done
zt_step "Linux desktop compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" cargo-zigbuild check -q -p zenterm-desktop --target x86_64-unknown-linux-gnu
python3 - "$O/zenterm.cdx.json" <<'PY' || zt_fail "SBOM"
import json, sys
j = json.load(open(sys.argv[1]))
assert j.get("bomFormat") == "CycloneDX", "bomFormat"
comps = j.get("components", [])
assert len(comps) >= 50, f"only {len(comps)} components"
names = {c.get("name") for c in comps}
for banned in ["wry", "webkit2gtk", "tauri", "openssl-sys", "v8", "deno_core"]:
    assert banned not in names, f"banned component {banned}"
print(f"ok: SBOM {len(comps)} components")
PY
zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q
LEG="$(git ls-files | grep -vE '^blueprints/' | grep -E '\.(go|ts|tsx|jsx|scss|less)$|(^|/)package\.json$|(^|/)go\.mod$' || true)"
[ -z "$LEG" ] || { echo "$LEG"; zt_fail "upstream-style legacy files in repo"; }
if git grep -nI -e 'Command Line In[c]' -e 'waveterm[d]ev' -- ':!blueprints' >/dev/null; then git grep -nI -e 'Command Line In[c]' -e 'waveterm[d]ev' -- ':!blueprints' | head; zt_fail "upstream attribution text outside blueprints"; fi
zt_ok "zero upstream legacy files"
R=blueprints/reports/zenterm_v1_closure.md
[ -s "$R" ] || zt_fail "missing $R"
for k in "v1.0" SBOM cargo-audit cargo-deny "ad-hoc" musl "cold start" RSS "key-to-photon" golden "known limitations"; do grep -qi -- "$k" "$R" || zt_fail "$R lacks '$k'"; done
echo "PASS gate_stack_all"
