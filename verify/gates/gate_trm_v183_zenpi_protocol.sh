#!/usr/bin/env bash
# TRM-017 oracle: Real `zenpi --mode headless` v2 nested event & terminal response parsing,
# monotonic request IDs, `send_prompt_with_id` + `wait_for_response`, and secret redaction.
. "$(dirname "$0")/../lib/env.sh"

zt_crate_checks zenterm-durable-job
zt_step "unsafe audit (zenterm-durable-job)" python3 verify/lib/unsafe_audit.py zenterm-durable-job
zt_step "secret scan (zenterm-durable-job)" python3 verify/lib/secret_scan.py targets/term/crates/zenterm-durable-job/src

grep -q "pub struct HeadlessResponseOutcome" targets/term/crates/zenterm-durable-job/src/headless_agent.rs \
  || zt_fail "HeadlessResponseOutcome missing from headless_agent.rs"
grep -q "pub fn send_prompt_with_id" targets/term/crates/zenterm-durable-job/src/headless_agent.rs \
  || zt_fail "send_prompt_with_id missing from headless_agent.rs"
grep -q "pub fn wait_for_response" targets/term/crates/zenterm-durable-job/src/headless_agent.rs \
  || zt_fail "wait_for_response missing from headless_agent.rs"
grep -q "redact_secrets" targets/term/crates/zenterm-durable-job/src/headless_agent.rs \
  || zt_fail "secret redaction missing from headless_agent.rs"
zt_ok "static TRM-017 invariants"

zt_step "non-regression: TRM-016 headless agent & zt dag gate" bash verify/gates/gate_trm_v180_agent_dag_cli.sh
zt_validate_stack
echo "PASS gate_trm_v183_zenpi_protocol"
