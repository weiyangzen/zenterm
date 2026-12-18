#!/usr/bin/env bash
# PLT-019 oracle: Dual-mode Preset BentoBox solver, AgentGraphSnapshot v1 + Sugiyama DAG,
# view-api synergy contracts, and zenterm-srv synergy RPC surface.
. "$(dirname "$0")/../lib/env.sh"

zt_step "rustfmt PLT-019 crates" cargo fmt --check -p zenterm-view-api -p zenterm-layout -p zenterm-srv
zt_step "clippy -D warnings PLT-019 crates" cargo clippy -p zenterm-view-api -p zenterm-layout -p zenterm-srv --all-targets -- -D warnings
zt_step "cargo test PLT-019 crates" cargo test -p zenterm-view-api -p zenterm-layout -p zenterm-srv
zt_step "unsafe audit PLT-019 crates" python3 verify/lib/unsafe_audit.py zenterm-view-api zenterm-layout zenterm-srv
zt_validate_stack
echo "PASS gate_plt_v180_synergy"
