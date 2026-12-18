#!/usr/bin/env bash
# MST-020 oracle: Assemble & verify Zenterm v1.8.0 x Zenpi v0.2.0 cross-project synergy.
. "$(dirname "$0")/../lib/env.sh"

zt_step "workspace version == 1.8.0" grep -q '^version = "1.8.0"$' Cargo.toml
zt_step "dual-repo synergy blueprints gate" bash verify/gates/gate_synergy_blueprints.sh
zt_step "CHR-021 click-drag gate" bash verify/gates/gate_chr_v180_click_drag.sh
zt_step "PLT-019 synergy platform gate" bash verify/gates/gate_plt_v180_synergy.sh
zt_step "TRM-016 headless agent & zt dag gate" bash verify/gates/gate_trm_v180_agent_dag_cli.sh
zt_step "CHR-022 preset bento gate" bash verify/gates/gate_chr_v180_preset_bento.sh
zt_step "CHR-023 agent dashboard gate" bash verify/gates/gate_chr_v180_agent_dashboard.sh
zt_step "zenterm-desktop rustfmt" cargo fmt --check -p zenterm-desktop
zt_step "zenterm-desktop clippy -D warnings" cargo clippy -p zenterm-desktop --all-targets -- -D warnings
zt_step "zenterm-desktop synergy_interop" cargo test -p zenterm-desktop --test synergy_interop
zt_step "workspace unsafe audit" python3 verify/lib/unsafe_audit.py
zt_step "workspace boundary check" python3 verify/lib/boundary_check.py
zt_validate_stack
echo "PASS gate_mst_v180_synergy"
