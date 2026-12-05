# Golden screenshot helpers (source after env.sh).
#   zt_golden_tool            -> path to compiled zt-golden
#   zt_capture PID OUT.png    -> capture the PID's first window (no shadow)
zt_golden_tool() {
  local bin="$ZT_ROOT/target/zt-tools/zt-golden"
  if [ ! -x "$bin" ] || [ "$ZT_ROOT/verify/lib/zt_golden.swift" -nt "$bin" ]; then
    mkdir -p "$(dirname "$bin")"; xcrun swiftc -O "$ZT_ROOT/verify/lib/zt_golden.swift" -o "$bin" >/dev/null
  fi
  echo "$bin"
}
zt_capture() {
  local pid="$1" out="$2" tool wid i
  tool="$(zt_golden_tool)"
  for i in $(seq 1 50); do wid="$("$tool" winid "$pid" 2>/dev/null || true)"; [ -n "$wid" ] && break; sleep 0.1; done
  [ -n "$wid" ] || return 1
  screencapture -x -o -l"$wid" "$out"
}
