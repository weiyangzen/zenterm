#!/usr/bin/env bash
# MST-018 oracle: v1.7.0 extreme-scale end-to-end assembly, default startup RLIMIT_NOFILE
# + CLI overrides, batched orphan reaper, 256-cell zt grid, live macOS extreme-scale &
# non-regression probes, and verified isolated macOS 1.7.0 release bundle.
. "$(dirname "$0")/../lib/env.sh"

# 1. Static MST-018 invariants
grep -q '^version = "1.7.0"' Cargo.toml || zt_fail "Cargo.toml workspace version must be 1.7.0"
grep -q "raise_nofile_limit" app/zenterm-desktop/src/lib.rs || zt_fail "desktop run() must raise RLIMIT_NOFILE at startup"
for flag in --max-mounted-panes --max-visible-tiles --nofile-limit --ring-bytes; do
  grep -q -- "$flag" app/zenterm-desktop/src/lib.rs || zt_fail "desktop CLI missing $flag"
done
grep -q "reap_orphans_batch" app/zenterm-desktop/src/jobs.rs || zt_fail "jobs reaper must use batched existing_block_ids"
grep -q -- "--nofile-limit" app/zenterm-desktop/src/jobs.rs || zt_fail "jobs must pass --nofile-limit to zenterm-jobd"
grep -q "MAX_GRID_CELLS: usize = 256" app/zenterm-desktop/src/zt.rs || zt_fail "zt MAX_GRID_CELLS must be 256"
grep -q "v1.7.0 checks" docs/COMMUNITY_TESTING.md || zt_fail "docs/COMMUNITY_TESTING.md missing v1.7.0 checks"
zt_ok "static MST-018 invariants (1.7.0 version, startup nofile/CLI, batch reaper, 256 grid, docs)"

# 2. Workspace-wide quality, security & boundary audits
zt_step "workspace rustfmt" cargo fmt --all -- --check
zt_step "workspace clippy -D warnings" cargo clippy --workspace --all-targets -- -D warnings
zt_step "workspace unit & integration tests" cargo test --workspace
zt_step "workspace unsafe audit" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py
zt_validate_stack

# 3. Isolated macOS 1.7.0 release bundle (never touches /Applications/Zenterm.app)
OUT="target/release-bundle-1.7.0"
zt_step "macOS 1.7.0 release build ($OUT)" env ZT_RELEASE_OUT="$OUT" bash packaging/build_release.sh
APP="$OUT/Zenterm.app"
[ -d "$APP" ] || zt_fail "missing $APP"
/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist" | grep -q '^dev\.zenkit\.zenterm$' || zt_fail "bundle id"
/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist" | grep -q '^1\.7\.0$' || zt_fail "bundle version must be 1.7.0"
for bin in zenterm-desktop zenterm-sh zenterm-jobd; do
  [ -x "$APP/Contents/MacOS/$bin" ] || zt_fail "missing $bin inside $APP"
done
file "$APP/Contents/MacOS/zenterm-desktop" | grep -q arm64 || zt_fail ".app binary not arm64"
zt_step "codesign --verify --deep --strict ($APP)" codesign --verify --deep --strict "$APP"
DMG="$OUT/Zenterm-1.7.0-arm64.dmg"
[ -f "$DMG" ] || zt_fail "missing $DMG"
zt_step "hdiutil verify ($DMG)" hdiutil verify -quiet "$DMG"
SH="$OUT/zenterm-sh-aarch64-apple-darwin"
[ -f "$SH" ] || zt_fail "missing $SH"
SZ="$(stat -f%z "$SH")"
[ "$SZ" -le 6291456 ] || zt_fail "$SH is $SZ bytes > 6 MB"
zt_ok "zenterm-sh-aarch64-apple-darwin: $SZ bytes (<= 6 MB)"
zt_step "SHA256SUMS verify" bash -c "cd '$OUT' && shasum -a 256 -c SHA256SUMS"

# 4. Live macOS probes (isolated ZENTERM_HOME; default zero-flag startup)
BIN="$ZT_ROOT/target/release/zenterm-desktop"
run_probe() {
  local name="$1" tmp out
  tmp="$(mktemp -d "/tmp/ztprobe170_${name}.XXXX")"
  out="$(ZENTERM_HOME="$tmp" "$BIN" --probe "$name")" || { rm -rf "$tmp"; zt_fail "probe $name failed"; }
  rm -rf "$tmp"
  echo "$out"
}

echo "--- live probe: extreme-scale (256x256 pages + 206-block page, default startup) ---"
EXT="$(run_probe extreme-scale)"
echo "$EXT"
echo "$EXT" | grep -q '^ZT_EXTREME_VIRTUALIZED=1$' || zt_fail "extreme-scale must virtualize 206-block page"
MOUNTED="$(echo "$EXT" | sed -n 's/^ZT_EXTREME_MOUNTED_PANES=//p')"
NOFILE="$(echo "$EXT" | sed -n 's/^ZT_EXTREME_NOFILE_SOFT=//p')"
[ -n "$MOUNTED" ] && [ "$MOUNTED" -le 48 ] || zt_fail "extreme-scale mounted panes=$MOUNTED > 48"
[ -n "$NOFILE" ] && [ "$NOFILE" -ge 4096 ] || zt_fail "extreme-scale RLIMIT_NOFILE soft=$NOFILE < 4096"
zt_ok "live extreme-scale probe passed (mounted=$MOUNTED<=48, nofile_soft=$NOFILE>=4096)"

echo "--- live probe: stress (10x5x4 non-regression) ---"
STR="$(run_probe stress)"
echo "$STR"
echo "$STR" | grep -q '^ZT_STRESS_LAYOUT=10x5x4$' || zt_fail "stress probe missing layout line"
zt_ok "live stress probe passed"

echo "--- live probe: latency (non-regression) ---"
LAT="$(run_probe latency)"
echo "$LAT"
echo "$LAT" | grep -q '^ZT_P95_US=' || zt_fail "latency probe missing ZT_P95_US"
zt_ok "live latency probe passed"

echo "--- live probe: flood (non-regression) ---"
FLD="$(run_probe flood)"
echo "$FLD"
echo "$FLD" | grep -q '^ZT_FLOOD_MS=' || zt_fail "flood probe missing ZT_FLOOD_MS"
zt_ok "live flood probe passed"

echo "PASS gate_mst_v170_assembly"
