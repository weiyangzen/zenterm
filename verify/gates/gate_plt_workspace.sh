#!/usr/bin/env bash
# PLT-001 oracle: workspace + supply-chain policy + view-api contract + gate lib.
. "$(dirname "$0")/../lib/env.sh"
for f in Cargo.toml rust-toolchain.toml deny.toml verify/lib/env.sh verify/lib/unsafe_audit.py verify/lib/boundary_check.py verify/lib/secret_scan.py verify/lib/golden.sh verify/lib/zt_golden.swift; do
  [ -s "$f" ] || zt_fail "missing $f"
done
grep -q 'unsafe_code = "forbid"' Cargo.toml || zt_fail "workspace does not forbid unsafe_code"
grep -q 'channel = "1.97.1"' rust-toolchain.toml || zt_fail "toolchain not pinned"
[ "$(rustc --version | awk '{print $2}')" = "1.97.1" ] || zt_fail "rustc is not 1.97.1"
for b in wry webkit2gtk tauri openssl-sys v8 deno_core; do grep -q "crate = \"$b\"" deny.toml || zt_fail "deny.toml does not ban $b"; done
zt_ok "workspace policy files"

# view-api contract surface
API=platform/crates/zenterm-view-api/src
for sym in 'pub trait BlockViewFactory' 'pub trait BlockView' 'pub trait ShellHostApi' 'pub struct HotCwdSnapshot' 'pub enum TwoLayerChromeEvent' 'pub struct DesignTokens' 'pub fn dark' 'pub fn light' 'pub enum AccentToken'; do
  grep -rq "$sym" "$API" || zt_fail "view-api lacks: $sym"
done
zt_ok "view-api contract symbols"
zt_crate_checks zenterm-view-api
zt_step "view-api gpui feature: clippy -D warnings" cargo clippy -p zenterm-view-api --features gpui --all-targets -- -D warnings

zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_validate_stack
zt_step "cargo deny check" cargo deny --log-level error check
zt_step "cargo audit" cargo audit -q
# gate lib self-test: secret scanner must catch an injected needle and pass a clean file
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
echo "hello" > "$T/clean.log"; echo "token=zt-NEEDLE-123" > "$T/dirty.log"
python3 verify/lib/secret_scan.py "$T/clean.log" >/dev/null || zt_fail "secret scan false positive"
if python3 verify/lib/secret_scan.py "$T/dirty.log" --needle zt-NEEDLE-123 >/dev/null; then zt_fail "secret scan missed needle"; fi
zt_ok "secret scanner self-test"
TOOL="$(. verify/lib/golden.sh; zt_golden_tool)"; [ -x "$TOOL" ] || zt_fail "zt-golden did not build"
zt_ok "zt-golden tool builds"
echo "PASS gate_plt_workspace"
