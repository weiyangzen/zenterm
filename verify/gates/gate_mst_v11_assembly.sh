#!/usr/bin/env bash
# MST-006 oracle (headless): Zenterm v1.1 assembly (blueprints/ENV_SETTINGS_SPEC.md).
# Opens no windows. Linux first-frame evidence comes from the linux-smoke CI workflow (GitHub
# runners), matched to this commit's source tree.
. "$(dirname "$0")/../lib/env.sh"
python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-005", "PLT-008", "TRM-006", "CHR-005"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-005, PLT-008, TRM-006, CHR-005 accepted"
grep -q '^version = "1.1.0"' Cargo.toml || zt_fail "workspace version must be 1.1.0"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py
D=app/zenterm-desktop/src
grep -rq "SettingsFactory" $D || zt_fail "desktop does not register the settings factory"
grep -rq "env_secrets" $D && grep -rq "config_dir" $D || zt_fail "desktop does not give the shell its env sources"
grep -rqE "from_millis\(500\)" $D || zt_fail "no 500 ms first-frame fallback for the daemon pumps"
grep -rq '"env.gc"' $D targets/chrome/crates/zenterm-window-shell/src || zt_fail "env.gc not called after closing a TAB/PAGE"
zt_ok "settings factory, env sources, first-frame fallback, env.gc wiring"
A=packaging/author.env; [ -f "$A" ] || zt_fail "missing $A"
for k in NAME GITHUB LINKEDIN X WECHAT EMAIL WEBSITE; do grep -qE "^ZENTERM_AUTHOR_$k=" "$A" || zt_fail "$A lacks ZENTERM_AUTHOR_$k"; done
grep -q "author.env" packaging/build_release.sh || zt_fail "build_release.sh does not load author.env"
for w in .github/workflows/release-linux.yml .github/workflows/linux-smoke.yml; do grep -q "author.env" "$w" || zt_fail "$w does not load author.env"; done
zt_ok "author.env present and loaded by the release script and both workflows"
# non-regression: the three v1.1 item oracles still pass on the assembled tree
for g in gate_plt_env gate_trm_env gate_chr_settings; do zt_step "non-regression $g" bash verify/gates/$g.sh; done
zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q
zt_step "release build" packaging/build_release.sh
[ -f target/release-bundle/Zenterm-1.1.0-arm64.dmg ] || zt_fail "missing Zenterm-1.1.0-arm64.dmg"
zt_step "codesign verify .app" codesign --verify --deep --strict target/release-bundle/Zenterm.app
zt_step "Linux desktop compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" cargo-zigbuild check -q -p zenterm-desktop --target x86_64-unknown-linux-gnu
# Linux first frame on GitHub runners for this exact source tree
python3 - <<'PY' || zt_fail "no successful xvfb-openbox linux-smoke run for this source tree (push, then wait for CI)"
import json, subprocess, sys
def tree(rev):
    try: return [subprocess.check_output(["git", "rev-parse", f"{rev}:{p}"], text=True, stderr=subprocess.DEVNULL).strip() for p in ("app", "platform", "targets", "Cargo.lock")]
    except subprocess.CalledProcessError: return None
want = tree("HEAD")
runs = json.loads(subprocess.check_output(["gh", "run", "list", "--workflow", "linux-smoke.yml", "--limit", "40", "--json", "databaseId,headSha,status"], text=True))
for r in runs:
    if r["status"] != "completed" or tree(r["headSha"]) != want: continue
    jobs = json.loads(subprocess.check_output(["gh", "run", "view", str(r["databaseId"]), "--json", "jobs"], text=True))["jobs"]
    if any("xvfb-openbox" in j["name"] and j["conclusion"] == "success" for j in jobs):
        print(f"ok: linux-smoke run {r['databaseId']} ({r['headSha'][:7]}) reached ZT_FIRST_FRAME on xvfb-openbox"); sys.exit(0)
sys.exit(1)
PY
zt_validate_stack
echo "PASS gate_mst_v11_assembly"
