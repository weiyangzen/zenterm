# Master-authored black-box acceptance tests (source after env.sh).
#   zt_blackbox NAME DEPS_TOML_FILE TEST_RS_FILE [extra cargo test args...]
# Builds a throwaway crate outside the workspace that depends on platform/leaf
# crates by path and runs its tests. Workers never edit these (they live in gates).
zt_blackbox() {
  local name="$1" deps="$2" test_rs="$3"; shift 3
  local dir="$ZT_ROOT/target/zt-acceptance/$name"
  rm -rf "$dir"; mkdir -p "$dir/tests" "$dir/src"
  {
    echo "[package]"; echo "name = \"zt-acceptance-$name\""; echo 'version = "0.0.0"'; echo 'edition = "2024"'; echo 'publish = false'
    echo "[workspace]"; echo
    echo "[dependencies]"; sed "s#@ROOT@#$ZT_ROOT#g" "$deps"
    echo; echo "[profile.dev]"; echo 'debug = false'
    echo '[profile.dev.package."*"]'; echo 'opt-level = 1'
  } > "$dir/Cargo.toml"
  echo "" > "$dir/src/lib.rs"
  sed "s#@ROOT@#$ZT_ROOT#g" "$test_rs" > "$dir/tests/acceptance.rs"
  cp "$ZT_ROOT/Cargo.lock" "$dir/Cargo.lock" 2>/dev/null || true
  zt_step "black-box acceptance: $name" env CARGO_TARGET_DIR="$ZT_ROOT/target/acceptance" \
    cargo test --manifest-path "$dir/Cargo.toml" "$@" -- --test-threads=4 ${ZT_BB_TEST_ARGS:-}
}
