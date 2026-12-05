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

# Golden scene protocol (frozen in .b3/leaf_contract.md "Golden scenes"):
#   cargo run -p CRATE --example golden -- --scene S --theme dark|light
# opens exactly one opaque 1280x800 (logical) window, renders deterministically
# (no blink, no clock, no animation), prints ZT_GOLDEN_READY after the first
# painted frame, and stays open until killed.
#   zt_golden_scene CRATE SCENE THEME OUT.png
zt_golden_scene() {
  local crate="$1" scene="$2" theme="$3" out="$4" log pid i
  log="$(mktemp)"
  cargo build -q -p "$crate" --example golden >/dev/null 2>&1 || { echo "golden example build failed: $crate"; return 1; }
  "$ZT_ROOT/target/debug/examples/golden" --scene "$scene" --theme "$theme" >"$log" 2>&1 &
  pid=$!
  for i in $(seq 1 150); do grep -q ZT_GOLDEN_READY "$log" && break; kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
  if ! grep -q ZT_GOLDEN_READY "$log"; then echo "scene $scene/$theme never became ready:"; tail -20 "$log"; kill "$pid" 2>/dev/null; return 1; fi
  sleep 0.6
  zt_capture "$pid" "$out" || { kill "$pid" 2>/dev/null; echo "capture failed"; return 1; }
  kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null || true
  rm -f "$log"
}
#   zt_golden_sanity OUT.png THEME MIN_COLORS  (dark: mean luma < 90; light: > 150)
zt_golden_sanity() {
  local s w h mean colors
  s="$("$(zt_golden_tool)" stats "$1")" || return 1
  read -r w h mean colors <<<"$s"
  [ "$w" -ge 1000 ] && [ "$h" -ge 600 ] || { echo "$1: window too small ${w}x${h}"; return 1; }
  if [ "$2" = dark ]; then awk "BEGIN{exit !($mean < 90)}" || { echo "$1: dark mean luma $mean"; return 1; }
  else awk "BEGIN{exit !($mean > 150)}" || { echo "$1: light mean luma $mean"; return 1; }; fi
  [ "$colors" -ge "$3" ] || { echo "$1: only $colors distinct colors (< $3): looks empty"; return 1; }
}
#   zt_golden_approved LEAF : every PNG under targets/LEAF/tests/golden must be listed (sha256) in
#   verify/golden_approved/LEAF.sha256 (master visual approval), then fresh renders are compared.
zt_golden_compare() {
  local fresh="$1" base="$2" tol="${3:-0.03}"
  "$(zt_golden_tool)" compare "$fresh" "$base" "$tol"
}
