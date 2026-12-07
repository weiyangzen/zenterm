#!/usr/bin/env bash
# MST-011 oracle (headless): Zenterm v1.4.0 agentic layout CRUD, optimal geometry solver,
# atomic 2x6 bento grid, root-down splits, zero-restart reflow, and safe release build (V14 §2.4).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-010", "PLT-012", "TRM-009", "CHR-012"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-010, PLT-012, TRM-009, CHR-012 accepted"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
echo "$VERSION" | grep -qE '^1\.4\.(0|1)$' || zt_fail "workspace version must be 1.4.0 or 1.4.1 (got $VERSION)"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py

grep -q "v1.4.0 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks v1.4.0 checks"
for p in "zt grid 2x6" "--root-down" "zt layout optimize" "zt close"; do
  grep -q -- "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.4.0 probe missing: $p"
done
zt_ok "v1.4.0 community-testing probes listed"

# Headless desktop E2E black-box test (real WindowShell + Hub + zt::exec_sync + FakeBackend).
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
zenterm-desktop = { path = "@ROOT@/app/zenterm-desktop" }
zenterm-srv = { path = "@ROOT@/platform/crates/zenterm-srv" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-config = { path = "@ROOT@/platform/crates/zenterm-config" }
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-window-shell = { path = "@ROOT@/targets/chrome/crates/zenterm-window-shell" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use gpui::{TestAppContext, VisualTestContext, px, size};
use serde_json::json;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use zenterm_desktop::app::{factories, open_shell, quiet_opts};
use zenterm_desktop::hub::Hub;
use zenterm_desktop::zt;
use zenterm_secrets::MemoryStore;
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_term_view::{BackendFactory, FakeBackend, shell::ShellKind};
use zenterm_window_shell::WindowStyle;

#[test]
fn desktop_v14_e2e_grid_root_down_optimize_and_close() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = ServerConfig {
        socket_path: dir.path().join("srv.sock"),
        db_path: dir.path().join("zenterm.db"),
        config_dir: dir.path().join("cfg"),
        home: dir.path().to_string_lossy().into_owned(),
    };
    let config_dir = cfg.config_dir.clone();
    let srv = Server::start_with(
        cfg,
        StartOptions {
            env_secrets: Some(Arc::new(MemoryStore::new())),
            ..StartOptions::default()
        },
    )
    .unwrap();
    let spawned = Arc::new(AtomicUsize::new(0));
    let sp2 = spawned.clone();
    let backend: BackendFactory = Arc::new(move |_, _| {
        sp2.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeBackend::replay(Vec::new(), ShellKind::Zsh)))
    });
    let hub = Rc::new(Hub::default());
    let facs = factories(&hub, &srv, quiet_opts(), backend, None);
    let mut cx = TestAppContext::single();
    let style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx
        .update(|cx| open_shell(cx, &srv, &hub, facs, srv.config(), style))
        .unwrap();
    cx.run_until_parked();
    let mut vcx = VisualTestContext::from_window(handle.into(), &cx);
    vcx.simulate_window_resize(handle.into(), size(px(3440.0), px(1440.0)));
    vcx.run_until_parked();

    // 1. Atomic 2x6 grid in new tab W03 -> 12 equal panes (<= 1 px variance) + 12 block_ids.
    let specs: Vec<_> = (0..12).map(|i| json!({"argv": ["echo", format!("{i}")]})).collect();
    let grid_res = vcx
        .update(|w, cx| {
            zt::exec_sync(
                &hub,
                &json!({"verb": "grid", "rows": 2, "cols": 6, "new_tab": true, "tab_title": "W03", "specs": specs}),
                &config_dir,
                w,
                cx,
            )
        })
        .unwrap();
    let tab_id = grid_res["tab_id"].as_str().unwrap().to_owned();
    let block_ids: Vec<String> = grid_res["block_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(block_ids.len(), 12);

    let blocks_res = vcx
        .update(|w, cx| zt::exec_sync(&hub, &json!({"verb": "blocks", "tab": tab_id}), &config_dir, w, cx))
        .unwrap();
    let arr = blocks_res["blocks"].as_array().unwrap();
    assert_eq!(arr.len(), 12);
    let ws: Vec<f64> = arr.iter().map(|b| b["rect"]["w"].as_f64().unwrap()).collect();
    let hs: Vec<f64> = arr.iter().map(|b| b["rect"]["h"].as_f64().unwrap()).collect();
    assert!(ws.iter().cloned().fold(0.0, f64::max) - ws.iter().cloned().fold(f64::MAX, f64::min) <= 1.0);
    assert!(hs.iter().cloned().fold(0.0, f64::max) - hs.iter().cloned().fold(f64::MAX, f64::min) <= 1.0);

    // 2. Zero-restart layout optimize.
    let before = spawned.load(Ordering::SeqCst);
    let opt = vcx
        .update(|w, cx| {
            zt::exec_sync(&hub, &json!({"verb": "layout", "action": "optimize"}), &config_dir, w, cx)
        })
        .unwrap();
    assert_eq!((opt["rows"].as_u64(), opt["cols"].as_u64()), (Some(2), Some(6)));
    assert_eq!(spawned.load(Ordering::SeqCst), before, "optimize must not restart panes");

    // 3. 1x6 + run --root-down -> full-width bottom row.
    let six: Vec<_> = (0..6).map(|_| json!({"argv": ["echo", "row"]})).collect();
    let row_tab = vcx
        .update(|w, cx| {
            zt::exec_sync(
                &hub,
                &json!({"verb": "grid", "rows": 1, "cols": 6, "new_tab": true, "tab_title": "Row", "specs": six}),
                &config_dir,
                w,
                cx,
            )
        })
        .unwrap()["tab_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let bottom = vcx
        .update(|w, cx| {
            zt::exec_sync(
                &hub,
                &json!({"verb": "run", "argv": ["echo", "bottom"], "placement": "root-down"}),
                &config_dir,
                w,
                cx,
            )
        })
        .unwrap();
    let bottom_id = bottom["block_id"].as_str().unwrap().to_owned();
    let tree = vcx
        .update(|w, cx| {
            zt::exec_sync(&hub, &json!({"verb": "layout", "action": "tree", "tab": row_tab}), &config_dir, w, cx)
        })
        .unwrap();
    let vp_w = tree["viewport"]["w"].as_f64().unwrap();
    let row_blocks = vcx
        .update(|w, cx| zt::exec_sync(&hub, &json!({"verb": "blocks", "tab": row_tab}), &config_dir, w, cx))
        .unwrap();
    let bw = row_blocks["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"].as_str() == Some(bottom_id.as_str()))
        .unwrap()["rect"]["w"]
        .as_f64()
        .unwrap();
    assert!((bw - vp_w).abs() <= 1.0, "root-down bottom width {bw} != {vp_w}");

    // 4. Close block cleanly.
    let closed = vcx
        .update(|w, cx| {
            zt::exec_sync(&hub, &json!({"verb": "close", "blocks": [bottom_id]}), &config_dir, w, cx)
        })
        .unwrap();
    assert_eq!(closed["ok"], true);
    srv.shutdown();
}
EOF
zt_blackbox mst_v14_e2e "$T/deps.toml" "$T/t.rs"

for g in gate_plt_agentic_layout gate_trm_zt_layout gate_chr_agentic_layout gate_plt_bento gate_chr_settings_paste; do
  zt_step "non-regression $g" bash "verify/gates/$g.sh"
done

zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q

# Safe isolated release build: never overwrite a running target/release-bundle/Zenterm.app!
RELEASE_OUT="target/release-bundle"
if pgrep -f "$ZT_ROOT/target/release-bundle/Zenterm.app/Contents/MacOS/" >/dev/null 2>&1; then
  RELEASE_OUT="target/release-bundle-$VERSION"
  zt_ok "live Zenterm detected in target/release-bundle; isolating release build to $RELEASE_OUT"
fi
zt_step "release build ($RELEASE_OUT)" env ZT_RELEASE_OUT="$RELEASE_OUT" packaging/build_release.sh
[ -f "$RELEASE_OUT/Zenterm-$VERSION-arm64.dmg" ] || zt_fail "missing Zenterm-$VERSION-arm64.dmg"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-jobd" ] || zt_fail ".app lacks zenterm-jobd"
grep -A1 CFBundleShortVersionString "$RELEASE_OUT/Zenterm.app/Contents/Info.plist" | grep -q "$VERSION" \
  || zt_fail "Info.plist version mismatch ($VERSION)"
zt_step "codesign verify .app" codesign --verify --deep --strict "$RELEASE_OUT/Zenterm.app"
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v14_assembly"
