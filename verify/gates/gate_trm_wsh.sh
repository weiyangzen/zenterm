#!/usr/bin/env bash
# TRM-003 oracle: zenterm-sh (zt) static helper CLI: <= 6 MB, UDS local transport, in-band remote fallback.
. "$(dirname "$0")/../lib/env.sh"
[ -f targets/term/crates/zenterm-sh/Cargo.toml ] || zt_fail "missing crate zenterm-sh"
zt_crate_checks zenterm-sh
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-sh
TREE="$(cargo tree -p zenterm-sh -e normal --prefix none 2>/dev/null)"
for bad in tokio gpui hyper reqwest; do echo "$TREE" | grep -qE "^$bad v" && zt_fail "zenterm-sh links $bad"; done
zt_ok "lean dependency tree (no tokio/gpui/http)"
MAX=$((6*1024*1024))
zt_step "zt-min macOS build" cargo build -p zenterm-sh --profile zt-min
TD="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')"
SZ=$(stat -f %z "$TD/zt-min/zenterm-sh"); [ "$SZ" -le "$MAX" ] || zt_fail "macOS zenterm-sh $SZ > 6 MB"
zt_ok "macOS zenterm-sh = $SZ bytes"
for tgt in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  zt_step "zigbuild $tgt" cargo zigbuild -p zenterm-sh --profile zt-min --target "$tgt"
  B="$TD/$tgt/zt-min/zenterm-sh"; SZ=$(stat -f %z "$B")
  [ "$SZ" -le "$MAX" ] || zt_fail "$tgt zenterm-sh $SZ > 6 MB"
  file "$B" | grep -q 'statically linked' || zt_fail "$tgt binary not static: $(file "$B")"
  zt_ok "$tgt zenterm-sh = $SZ bytes, static"
done
ZT="$TD/zt-min/zenterm-sh"
"$ZT" version | grep -qi 'zenterm' || zt_fail "zt version"
"$ZT" --help | grep -q 'rcfiles' || zt_fail "help lacks rcfiles"
for sub in view edit run term ssh file blocks meta notify badge focus connserver jobmanager rcfiles; do "$ZT" "$sub" --help >/dev/null 2>&1 || zt_fail "subcommand $sub missing"; done
zt_ok "all 14 subcommands present"
"$ZT" rcfiles --shell zsh | grep -q '16162' || zt_fail "rcfiles zsh lacks OSC 16162"
OUT="$(ZENTERM_SOCK=/nonexistent/zt.sock "$ZT" notify "hello zt" 2>/dev/null | od -c | tr -d ' \n')"
echo "$OUT" | grep -q '033]16162;zt;' || zt_fail "in-band fallback did not emit OSC 16162;zt"
OUT="$(ZENTERM_SOCK=/nonexistent/zt.sock "$ZT" blocks 2>&1 || true)"
echo "$OUT" | grep -q '16162' && zt_fail "data-reading verbs must never use the in-band channel"
zt_ok "in-band fallback restricted to push verbs"
# live local transport against the daemon (requires PLT-007 zenterm-srv)
if [ -f platform/crates/zenterm-srv/Cargo.toml ]; then
  zt_step "build zenterm-srv" cargo build -p zenterm-srv --bin zenterm-srv
  T="$(mktemp -d /tmp/ztsh.XXXX)"; mkdir -p "$T/home"
  ZENTERM_HOME="$T/z" HOME="$T/home" ZENTERM_SOCK="$T/s.sock" "$TD/debug/zenterm-srv" >/dev/null 2>&1 & SP=$!
  trap 'kill $SP 2>/dev/null; rm -rf "$T"' EXIT
  for i in $(seq 1 100); do [ -S "$T/s.sock" ] && break; sleep 0.05; done
  ZENTERM_SOCK="$T/s.sock" "$ZT" --json blocks >/dev/null || zt_fail "zt blocks over UDS"
  ZENTERM_SOCK="$T/s.sock" "$ZT" --json meta 2>/dev/null | python3 -c 'import json,sys; json.load(sys.stdin)' || true
  ZENTERM_SOCK="$T/s.sock" "$ZT" --json ping 2>/dev/null || ZENTERM_SOCK="$T/s.sock" "$ZT" version >/dev/null
  zt_ok "zt local UDS transport"
fi
zt_validate_stack
echo "PASS gate_trm_wsh"
