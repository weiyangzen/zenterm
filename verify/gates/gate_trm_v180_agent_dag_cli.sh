#!/usr/bin/env bash
# TRM-016 oracle: Headless agent runner (zero VT grid, bounded event ring, JSONL control,
# heartbeat/approval tracking, clean reap) and standalone `zt agents` / `zt dag` / `zt layout mode`
# CLI with Unicode Bento cards, layered Sugiyama DAGs, ASCII/NO_COLOR fallback, and JSON output.
. "$(dirname "$0")/../lib/env.sh"

zt_step "rustfmt TRM-016 crates" cargo fmt --check -p zenterm-durable-job -p zenterm-sh
zt_step "clippy -D warnings TRM-016 crates" cargo clippy -p zenterm-durable-job -p zenterm-sh --all-targets -- -D warnings
zt_step "cargo test TRM-016 crates" cargo test -p zenterm-durable-job -p zenterm-sh
zt_step "unsafe audit TRM-016 crates" python3 verify/lib/unsafe_audit.py zenterm-durable-job zenterm-sh
zt_step "boundary check" python3 verify/lib/boundary_check.py

zt_step "build zenterm-sh binary" cargo build -p zenterm-sh
TD="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')"
ZT="$TD/debug/zenterm-sh"
[ -x "$ZT" ] || zt_fail "missing zenterm-sh binary at $ZT"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/.zenpi"
cat > "$TMP/.zenpi/dag.json" <<'EOF'
{
  "nodes": {
    "master": {
      "id": "master",
      "children": ["w1", "w2"],
      "status": "open",
      "worker": "coordinator",
      "summary": "orchestrating v1.8.0",
      "worker_heartbeat_ms": 1797610000000
    },
    "w1": {
      "id": "w1",
      "parent": "master",
      "status": "green",
      "summary": "PLT-019 green",
      "worker_heartbeat_ms": 1797609999000
    },
    "w2": {
      "id": "w2",
      "parent": "master",
      "status": "waiting_approval",
      "summary": "awaiting approval",
      "worker_heartbeat_ms": 1797609999500
    },
    "solo": {
      "id": "solo",
      "status": "running",
      "worker": "watcher",
      "summary": "standalone monitor",
      "worker_heartbeat_ms": 1797609999800
    }
  },
  "messages": [
    { "from": "master", "to": "w2" }
  ]
}
EOF

# Smoke test 1: Unicode DAG + Bento card output (NO_COLOR clean).
UNI_OUT="$(NO_COLOR=1 ZENTERM_SOCK="$TMP/absent.sock" "$ZT" dag --project "$TMP")"
echo "$UNI_OUT" | grep -q "Independent Agents (1)" || zt_fail "unicode dag missing independent card section"
echo "$UNI_OUT" | grep -q "Relation DAGs (1)" || zt_fail "unicode dag missing relation DAG section"
echo "$UNI_OUT" | grep -q "╭" || zt_fail "unicode dag missing rounded Unicode card border"
echo "$UNI_OUT" | grep -q "──▶" || zt_fail "unicode dag missing arrow glyph"
echo "$UNI_OUT" | grep -qF -- "!1" || zt_fail "unicode dag missing approval attention badge"
echo "$UNI_OUT" | grep -q $'\x1b\[' && zt_fail "NO_COLOR unicode dag emitted ANSI escape codes"
zt_ok "CLI smoke test: zt dag (Unicode + NO_COLOR)"

# Smoke test 2: ASCII fallback.
ASCII_OUT="$(ZENTERM_SOCK="$TMP/absent.sock" "$ZT" dag --project "$TMP" --ascii)"
echo "$ASCII_OUT" | grep -qF -- "+--" || zt_fail "ascii dag missing ASCII box border"
echo "$ASCII_OUT" | grep -qF -- "-->" || zt_fail "ascii dag missing ASCII arrow"
echo "$ASCII_OUT" | grep -q "╭" && zt_fail "ascii dag leaked Unicode box glyph"
echo "$ASCII_OUT" | grep -q $'\x1b\[' && zt_fail "ascii dag leaked ANSI escape codes"
zt_ok "CLI smoke test: zt dag --ascii"

# Smoke test 3: --json emits AgentGraphSnapshot v1 verbatim.
JSON_OUT="$(ZENTERM_SOCK="$TMP/absent.sock" "$ZT" dag --project "$TMP" --json)"
echo "$JSON_OUT" | python3 -c '
import json, sys
d = json.load(sys.stdin)
assert d["schema_version"] == 1, d
ids = {a["id"] for a in d["agents"]}
assert ids == {"master", "w1", "w2", "solo"}, ids
kinds = {e["kind"] for e in d["edges"]}
assert "spawn" in kinds and "handoff" in kinds, kinds
' || zt_fail "zt dag --json did not return valid AgentGraphSnapshot v1"
zt_ok "CLI smoke test: zt dag --json"

# Smoke test 4: zt agents --json and zt dag --watch --once.
AGENTS_JSON="$(ZENTERM_SOCK="$TMP/absent.sock" "$ZT" agents --project "$TMP" --json)"
echo "$AGENTS_JSON" | python3 -c '
import json, sys
d = json.load(sys.stdin)
assert d["schema_version"] == 1 and len(d["agents"]) == 4, d
' || zt_fail "zt agents --json failed"
ZENTERM_SOCK="$TMP/absent.sock" "$ZT" dag --project "$TMP" --watch --once --ascii >/dev/null || zt_fail "zt dag --watch --once failed"
zt_ok "CLI smoke test: zt agents --json & zt dag --watch --once"

# Smoke test 5: zt layout mode is strictly UDS-only (never OSC 16162).
MODE_OUT="$(ZENTERM_SOCK="$TMP/absent.sock" "$ZT" layout mode preset goal 2>&1 || true)"
echo "$MODE_OUT" | grep -q "16162" && zt_fail "zt layout mode must never emit OSC 16162"
"$ZT" layout --help | grep -q "mode" || zt_fail "zt layout --help missing mode verb"
zt_ok "CLI smoke test: zt layout mode UDS-only"

zt_validate_stack
echo "PASS gate_trm_v180_agent_dag_cli"
