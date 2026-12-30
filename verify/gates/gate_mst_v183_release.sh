#!/usr/bin/env bash
# MST-021 oracle: Zenterm v1.8.3 — Flush-left Layer-2 PAGE bar (`CHR-024`),
# real `zenpi` v2 headless protocol & secret redaction (`TRM-017`),
# end-to-end `zenterm-desktop --probe zenpi-models` (DeepSeek + GPT series in loopback
# and optional live `192.168.50.168:18080` mode via `ZT_ZENPI_50168_LIVE=1`),
# `b3ehive v3.3` blueprint validation, and isolated signed `v1.8.3` release verification.
. "$(dirname "$0")/../lib/env.sh"

zt_step "workspace version == 1.8.3" grep -q '^version = "1.8.3"$' Cargo.toml
zt_step "dual-repo synergy blueprints gate" bash verify/gates/gate_synergy_blueprints.sh
zt_step "TRM-017 zenpi protocol gate" bash verify/gates/gate_trm_v183_zenpi_protocol.sh
zt_step "CHR-024 flush-left page bar gate" bash verify/gates/gate_chr_v183_page_left_align.sh

zt_step "zenterm-desktop rustfmt" cargo fmt --check -p zenterm-desktop
zt_step "zenterm-desktop clippy -D warnings" cargo clippy -p zenterm-desktop --all-targets -- -D warnings
zt_step "zenterm-desktop unit & interop tests" cargo test -p zenterm-desktop --test desktop --test synergy_interop --test zenpi_50168_models

zt_step "workspace unsafe audit" python3 verify/lib/unsafe_audit.py
zt_step "v1.8.3 source secret scan" python3 verify/lib/secret_scan.py \
  app/zenterm-desktop/src/zenpi_bridge.rs \
  app/zenterm-desktop/src/probe/zenpi_models.rs \
  app/zenterm-desktop/tests/zenpi_50168_models.rs \
  targets/term/crates/zenterm-durable-job/src/headless_agent.rs \
  targets/chrome/crates/zenterm-two-layer-tabbar/src \
  blueprints/V183_PAGE_LEFT_AND_ZENPI_50168_SPEC.md \
  README.md
zt_step "workspace boundary check" python3 verify/lib/boundary_check.py

# Deterministic loopback end-to-end `zenterm-desktop --probe zenpi-models` check
# (real GPUI WindowShell + real PTY/VT TermBlockView + real ZenpiBridge + real zenpi binary).
zt_step "build zenterm-desktop (debug)" cargo build -p zenterm-desktop
TD="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')"
BIN="$TD/debug/zenterm-desktop"
[ -x "$BIN" ] || zt_fail "missing zenterm-desktop binary at $BIN"

PROBE_HOME="$(mktemp -d)"
trap 'rm -rf "$PROBE_HOME"' EXIT

echo "==> Running deterministic loopback --probe zenpi-models"
LOOP_OUT="$(ZENTERM_HOME="$PROBE_HOME/loopback" ZT_ZENPI_50168_LIVE=0 "$BIN" --probe zenpi-models)"
echo "$LOOP_OUT"
echo "$LOOP_OUT" | grep -q "^ZT_ZENPI_MODELS_MODE=loopback$" || zt_fail "loopback probe mode mismatch"
echo "$LOOP_OUT" | grep -q "^ZT_ZENPI_MODELS_PASSED=4/4$" || zt_fail "loopback probe did not pass 4/4 models"
echo "$LOOP_OUT" | grep -q "^ZT_ZENPI_PTY_VT=PASS " || zt_fail "loopback probe PTY/VT check failed"
echo "$LOOP_OUT" | grep -q "^ZT_ZENPI_SECRET_LEAK=0$" || zt_fail "loopback probe detected secret leak"
zt_ok "zenterm-desktop --probe zenpi-models (loopback 4/4 + PTY/VT + 0 leaks)"

if [[ "${ZT_ZENPI_50168_LIVE:-0}" == "1" ]]; then
  echo "==> Running LIVE 192.168.50.168:18080 --probe zenpi-models (DeepSeek + GPT series)"
  LIVE_OUT="$(ZENTERM_HOME="$PROBE_HOME/live" ZT_ZENPI_50168_LIVE=1 "$BIN" --probe zenpi-models)"
  echo "$LIVE_OUT"
  echo "$LIVE_OUT" | grep -q "^ZT_ZENPI_MODELS_MODE=live_50168$" || zt_fail "live probe mode mismatch"
  echo "$LIVE_OUT" | grep -q "^ZT_ZENPI_MODELS_PASSED=4/4$" || zt_fail "live 50.168 probe did not pass 4/4 models"
  echo "$LIVE_OUT" | grep -q "^ZT_ZENPI_PTY_VT=PASS " || zt_fail "live 50.168 probe PTY/VT check failed"
  echo "$LIVE_OUT" | grep -q "^ZT_ZENPI_SECRET_LEAK=0$" || zt_fail "live 50.168 probe detected secret leak"
  zt_ok "zenterm-desktop --probe zenpi-models (LIVE 50.168 4/4 DeepSeek+GPT + PTY/VT + 0 leaks)"
fi

zt_step "runtime probe home secret scan" python3 verify/lib/secret_scan.py "$PROBE_HOME"

zt_validate_stack
echo "PASS gate_mst_v183_release"
