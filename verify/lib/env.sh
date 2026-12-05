# Source from gates: `. "$(dirname "$0")/../lib/env.sh"`
set -euo pipefail
ZT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
export ZT_ROOT
export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/sbin:$PATH"
export CARGO_TERM_COLOR=never
# ~/.local/bin/git lacks git-remote-https (frozen_decisions.md): shim /usr/bin/git first.
mkdir -p "$ZT_ROOT/target/zt-tools/shim" && ln -sf /usr/bin/git "$ZT_ROOT/target/zt-tools/shim/git"
export PATH="$ZT_ROOT/target/zt-tools/shim:$PATH"
B3_SCRIPTS="$HOME/.claude/skills/execution-cron-builder/scripts"
cd "$ZT_ROOT"
zt_fail() { echo "FAIL: $*" >&2; exit 1; }
zt_ok() { echo "ok: $*"; }
# zt_step "label" cmd... : run, show tail on failure
zt_step() {
  local label="$1"; shift
  local log; log="$(mktemp)"
  if "$@" >"$log" 2>&1; then zt_ok "$label"; rm -f "$log"; else tail -40 "$log" >&2; rm -f "$log"; zt_fail "$label"; fi
}
# Crate-scoped standard checks: fmt, clippy -D warnings, tests.
zt_crate_checks() {
  local args=()
  for c in "$@"; do args+=(-p "$c"); done
  zt_step "rustfmt ${*}" cargo fmt --check "${args[@]}"
  zt_step "clippy -D warnings ${*}" cargo clippy "${args[@]}" --all-targets -- -D warnings
  zt_step "cargo test ${*}" cargo test "${args[@]}"
}
zt_validate_stack() {
  zt_step "b3ehive validate stack" python3 "$B3_SCRIPTS/validate_blueprint_stack.py" stack blueprints/blueprint_stack.json --repo-root "$ZT_ROOT"
  zt_step "b3ehive validate boundaries" python3 "$B3_SCRIPTS/validate_blueprint_stack.py" boundaries blueprints/blueprint_stack.json --repo-root "$ZT_ROOT"
  zt_step "cargo dependency boundaries" python3 verify/lib/boundary_check.py
}
