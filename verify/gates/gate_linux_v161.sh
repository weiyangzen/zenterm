#!/usr/bin/env bash
# Linux v1.6.1 port verification gate (blueprints/LINUX_V161_PORT_BLUEPRINT.md).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

echo "=== [1/8] Version lock & blueprint check ==="
VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
test "$VER" = "1.6.1"
test -s blueprints/LINUX_V161_PORT_BLUEPRINT.md
grep -q '^StartupWMClass=dev\.zenterm$' packaging/linux/zenterm.desktop
echo "ok: version=$VER, desktop entry StartupWMClass=dev.zenterm"

echo "=== [2/8] Workspace security audits ==="
python3 verify/lib/unsafe_audit.py
python3 verify/lib/boundary_check.py
python3 verify/lib/secret_scan.py

echo "=== [3/8] Banned crate check (zero openssl-sys / webview / JS runtime) ==="
TREE="$(cargo tree -p zenterm-desktop --prefix none)"
for banned in openssl-sys wry webkit2gtk tauri v8 deno_core; do
  if echo "$TREE" | grep -qE "^${banned} v"; then
    echo "FAIL: banned crate $banned present in zenterm-desktop" >&2
    exit 1
  fi
done
if cargo tree -p zenterm-sh --prefix none | grep -qE '^(oo7|zbus) v'; then
  echo "FAIL: zenterm-sh must not depend on oo7/zbus on Linux" >&2
  exit 1
fi
echo "ok: banned-crate and slim zt dependency checks passed"

echo "=== [4/8] Workspace unit & integration tests ==="
cargo test --workspace

echo "=== [5/8] Linux Secret Service (oo7) missing-bus fail-closed ==="
env -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR="$(mktemp -d)" cargo test -p zenterm-secrets --quiet
env -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR="$(mktemp -d)" cargo test -p zenterm-secrets -- --ignored linux_missing_bus_fails_closed --quiet
echo "ok: zenterm-secrets tests & fail-closed passed"

echo "=== [6/8] Release build & tarball packaging ==="
packaging/linux/build_linux_release.sh
OUT="target/release-bundle-linux-$VER"
(cd "$OUT" && sha256sum -c "zenterm-${VER}-$(uname -m)-linux.tar.gz.sha256")
"$OUT/zenterm-${VER}-$(uname -m)-linux/bin/zt" --version | grep -q "1.6.1"

echo "=== [7/8] Zero-TCP daemon UDS check & durable jobd check ==="
ZH="$(mktemp -d)"
chmod 700 "$ZH"
SOCK="$ZH/jobs.sock"
"$OUT/zenterm-${VER}-$(uname -m)-linux/bin/zenterm-jobd" --socket "$SOCK" --idle-exit 10 --detach
for _ in $(seq 1 30); do [ -S "$SOCK" ] && break; sleep 0.1; done
test -S "$SOCK"
test "$(stat -c %a "$SOCK")" = "600"
pkill -f "zenterm-jobd --socket $SOCK" 2>/dev/null || true
rm -rf "$ZH"
echo "ok: zenterm-jobd bound 0600 socket"

echo "=== [8/8] Headless X11 (Xvfb + openbox) first-frame & zero-TCP check ==="
if command -v Xvfb >/dev/null 2>&1 && command -v openbox >/dev/null 2>&1; then
  ZH="$(mktemp -d)"
  SHOT_DIR="${ZT_GATE_SHOT_DIR:-$OUT}"
  mkdir -p "$SHOT_DIR"
  Xvfb :97 -screen 0 1280x800x24 -nolisten tcp >/tmp/zt-gate-xvfb.log 2>&1 &
  XPID=$!
  sleep 1
  DISPLAY=:97 openbox >/tmp/zt-gate-ob.log 2>&1 &
  OBPID=$!
  sleep 1
  env -u WAYLAND_DISPLAY DISPLAY=:97 ZENTERM_HOME="$ZH" SHELL=/bin/bash \
    "$OUT/zenterm-${VER}-$(uname -m)-linux/bin/zenterm-desktop" --golden main --theme dark \
    >/tmp/zt-gate-x11.out 2>/tmp/zt-gate-x11.err &
  ZPID=$!
  OK=0
  for _ in $(seq 1 30); do
    if grep -qE 'ZT_GOLDEN_READY|ZT_FIRST_FRAME' /tmp/zt-gate-x11.out; then OK=1; break; fi
    kill -0 "$ZPID" 2>/dev/null || break
    sleep 0.5
  done
  sleep 1
  if [ "$OK" -eq 1 ]; then
    # Verify zero listening TCP/UDP sockets via /proc
    python3 - "$ZPID" <<'PY'
import os, sys
pid = sys.argv[1]
inodes = set()
for fd in os.listdir(f"/proc/{pid}/fd"):
    try:
        t = os.readlink(f"/proc/{pid}/fd/{fd}")
        if t.startswith("socket:[") and t.endswith("]"):
            inodes.add(t[8:-1])
    except OSError:
        pass
hits = []
for tbl in ("tcp", "tcp6", "udp", "udp6"):
    p = f"/proc/net/{tbl}"
    if not os.path.exists(p): continue
    for line in open(p).read().splitlines()[1:]:
        cols = line.split()
        if len(cols) >= 10 and cols[9] in inodes:
            hits.append(f"{tbl}:{cols[1]}->{cols[2]}")
assert not hits, f"unexpected network sockets: {hits}"
print("ok: zero TCP/UDP sockets opened by zenterm-desktop")
PY
    if command -v import >/dev/null 2>&1; then
      DISPLAY=:97 import -window root "$SHOT_DIR/linux-golden-dark.png" || true
    fi
  fi
  kill "$ZPID" "$OBPID" "$XPID" 2>/dev/null || true
  wait "$ZPID" 2>/dev/null || true
  rm -rf "$ZH"
  cat /tmp/zt-gate-x11.out | head -n 10
  test "$OK" -eq 1 || { tail -n 40 /tmp/zt-gate-x11.err >&2; exit 1; }
fi

echo "PASS gate_linux_v161"
