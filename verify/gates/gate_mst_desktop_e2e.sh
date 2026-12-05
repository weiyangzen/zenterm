#!/usr/bin/env bash
# MST-004 oracle: app/zenterm-desktop assembly + cross-leaf Performance / Security / Craft E2E.
# Probe protocol (frozen in .b3/desktop_contract.md): `zenterm-desktop --probe <name>` runs the real app
# (real window, real srv in-process, real factories) under ZENTERM_HOME, performs the probe, prints
# ZT_* result lines and exits 0 on success.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/golden.sh
A=app/zenterm-desktop
[ -f $A/Cargo.toml ] || zt_fail "missing $A"
grep -q '"app/\*"' Cargo.toml || grep -q '"app/zenterm-desktop"' Cargo.toml || zt_fail "app not a workspace member"
for dep in zenterm-srv zenterm-window-shell zenterm-term-view zenterm-files-view gpui; do grep -q "^$dep" $A/Cargo.toml || zt_fail "desktop must depend on $dep"; done
LOC=$(find $A/src -name '*.rs' -exec cat {} + | grep -cvE '^\s*(//|$)'); [ "$LOC" -le 1500 ] || zt_fail "desktop must stay thin ($LOC LOC > 1500)"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-desktop
zt_step "release build" cargo build -q --release -p zenterm-desktop
BIN="$ZT_ROOT/target/release/zenterm-desktop"
H="$(mktemp -d /tmp/zt-e2e.XXXX)"; trap 'kill $PID 2>/dev/null || true; rm -rf "$H"' EXIT; PID=
export ZENTERM_HOME="$H/home"; mkdir -p "$ZENTERM_HOME"
# 1. cold start to first painted frame (external clock), idle RSS, zero TCP/UDP, socket perms
python3 - "$BIN" "$H" <<'PY' || zt_fail "cold start / idle checks"
import subprocess, sys, time, os, re
b, h = sys.argv[1], sys.argv[2]
best = None
for i in range(5):
    t0 = time.time_ns()
    p = subprocess.Popen([b], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    line = ""
    while "ZT_FIRST_FRAME" not in line:
        line = p.stdout.readline()
        if not line and p.poll() is not None: print("FAIL: app exited before first frame"); sys.exit(1)
    ms = (time.time_ns() - t0) / 1e6
    best = ms if best is None else min(best, ms)
    if i == 4:
        time.sleep(3)
        rss = int(subprocess.run(["ps", "-o", "rss=", "-p", str(p.pid)], capture_output=True, text=True).stdout.strip()) / 1024
        net = subprocess.run(["lsof", "-nP", "-a", "-p", str(p.pid), "-iTCP", "-iUDP"], capture_output=True, text=True).stdout.strip()
        sock = os.path.join(os.environ["ZENTERM_HOME"], "run", "srv.sock")
        mode = oct(os.stat(sock).st_mode & 0o777) if os.path.exists(sock) else "missing"
        print(f"ZT_COLD_START_MS={best:.1f} ZT_IDLE_RSS_MB={rss:.1f} sock={mode}")
        p.terminate(); p.wait(5)
        ok = True
        if best > 100: print(f"FAIL: cold start {best:.1f} ms > 100"); ok = False
        if rss > 45: print(f"FAIL: idle RSS {rss:.1f} MB > 45"); ok = False
        if net: print("FAIL: network sockets open:\n" + net); ok = False
        if mode != "0o600": print(f"FAIL: srv.sock mode {mode}"); ok = False
        sys.exit(0 if ok else 1)
    p.terminate(); p.wait(5)
PY
zt_ok "cold start / idle RSS / zero TCP-UDP / 0600 socket"
# 2. probes
probe() { local name="$1" out; out="$("$BIN" --probe "$name" 2>&1)" || { echo "$out" | tail -20; zt_fail "probe $name failed"; }; echo "$out" | grep -E '^ZT_' ; }
num() { echo "$1" | grep -oE "$2=[0-9.]+" | tail -1 | cut -d= -f2; }
O="$(probe latency)"; P95="$(num "$O" ZT_P95_US)"; [ -n "$P95" ] && [ "$P95" -le 4000 ] || zt_fail "key-to-photon p95=${P95:-?}us > 4000"
O="$(probe flood)"; FL="$(num "$O" ZT_FLOOD_MS)"; [ -n "$FL" ] && awk "BEGIN{exit !($FL < 1000)}" || zt_fail "100 MB flood ${FL:-?} ms >= 1000"
O="$(probe stress)"; echo "$O" | grep -q 'ZT_STRESS_LAYOUT=10x5x4' || zt_fail "stress probe must build 10 workspaces x 5 tabs x 4 panes"
SF="$(num "$O" ZT_STRESS_P95_FRAME_MS)"; [ -n "$SF" ] && awk "BEGIN{exit !($SF <= 16.7)}" || zt_fail "stress p95 frame ${SF:-?} ms > 16.7"
O="$(probe hotcwd)"; HL="$(num "$O" ZT_HOTCWD_LOCAL_MS)"; HS="$(num "$O" ZT_HOTCWD_SSH_MS)"
[ -n "$HL" ] && [ -n "$HS" ] && awk "BEGIN{exit !($HL <= 100 && $HS <= 100)}" || zt_fail "hot-CWD sync local=${HL:-?} ssh=${HS:-?} ms > 100"
echo "$O" | grep -q 'ZT_FOCUS_STEAL=0' || zt_fail "hot-CWD update stole focus"
O="$(probe security)"; echo "$O" | grep -qE 'ZT_SECURITY_CASES=[0-9]{2,}' && echo "$O" | grep -q 'ZT_SECURITY_FAILURES=0' || zt_fail "security corpus through the assembled app"
O="$(probe ime)"; echo "$O" | grep -q 'ZT_IME_COMMIT=你好' || zt_fail "CJK IME commit"
zt_ok "probes: p95=${P95}us flood=${FL}ms stress-frame=${SF}ms hotcwd local=${HL}ms ssh=${HS}ms"
# 3. Dark/Light golden renders of the assembled app
mkdir -p target/golden/desktop
for theme in dark light; do
  out="target/golden/desktop/main-$theme.png"
  "$BIN" --golden main --theme "$theme" > "$H/g.log" 2>&1 & PID=$!
  for i in $(seq 1 100); do grep -q ZT_GOLDEN_READY "$H/g.log" && break; sleep 0.1; done
  sleep 0.6; zt_capture "$PID" "$out" || zt_fail "capture $theme"; kill $PID; wait $PID 2>/dev/null || true; PID=
  zt_step "golden sanity $theme" zt_golden_sanity "$out" "$theme" 60
  if [ -s verify/golden_approved/desktop.sha256 ]; then
    zt_step "golden compare $theme" zt_golden_compare "$out" "$A/tests/golden/main-$theme.png" 0.03
  fi
done
[ -s verify/golden_approved/desktop.sha256 ] || zt_fail "no master-approved desktop goldens"
(cd $A/tests/golden && shasum -a 256 -c "$ZT_ROOT/verify/golden_approved/desktop.sha256" >/dev/null) || zt_fail "desktop goldens differ from approval"
zt_validate_stack
echo "PASS gate_mst_desktop_e2e"
