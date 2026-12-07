#!/usr/bin/env bash
# MST-012 oracle (headless): Zenterm v1.4.1 complete assembly — macOS Nerd Font fallback
# (GitHub #1), clean bare `codex` startup probes, opt-in `zt send` with Settings double
# confirmation, safe live-bundle protection, full v1.1–v1.4.0 non-regression, security audits,
# release bundle build, and Linux compile check (V141 §2.4).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-011", "PLT-013", "TRM-010", "CHR-013"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-011, PLT-013, TRM-010, CHR-013 accepted"

grep -q '^version = "1.4.1"' Cargo.toml || zt_fail "workspace version must be 1.4.1"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py

# Verify build_release.sh live-process safeguard and desktop font/security wiring.
grep -q 'ZT_RELEASE_OUT' packaging/build_release.sh || zt_fail "build_release.sh missing ZT_RELEASE_OUT"
grep -q 'pgrep -f' packaging/build_release.sh || zt_fail "build_release.sh missing running-app safeguard"
grep -q 'apply_font_settings' app/zenterm-desktop/src/app.rs || zt_fail "app.rs must wire font settings"
grep -q 'wire_zt_exec' app/zenterm-desktop/src/app.rs || zt_fail "app.rs must wire sync zt.exec"
zt_ok "desktop typography, zt.exec, and build_release.sh safeguard wired"

grep -q "v1.4.1 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks v1.4.1 checks"
for p in "symbolPreset: nerd" "codex" "Confirm enable" "zt send"; do
  grep -q -- "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.4.1 probe missing: $p"
done
zt_ok "v1.4.1 community-testing probes listed"

# Headless desktop E2E black-box test for v1.4.1:
# typography wiring, fail-closed zt send -> enabled -> bracketed/sanitized PTY write -> disabled -> in-band refused.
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
use gpui::{TestAppContext, VisualTestContext};
use serde_json::json;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zenterm_config::{Config, write_pty_inject};
use zenterm_desktop::app::{factories, open_shell, quiet_opts};
use zenterm_desktop::hub::Hub;
use zenterm_desktop::zt;
use zenterm_secrets::MemoryStore;
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_term_view::{BackendFactory, FakeBackend, shell::ShellKind};
use zenterm_view_api::HostError;
use zenterm_window_shell::WindowStyle;

#[test]
fn desktop_v141_e2e_typography_and_fail_closed_pty_inject() {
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

    let handles = Arc::new(Mutex::new(Vec::new()));
    let h2 = handles.clone();
    let backend: BackendFactory = Arc::new(move |_, _| {
        let fb = FakeBackend::replay(Vec::new(), ShellKind::Zsh);
        h2.lock().unwrap().push(fb.written());
        Ok(Box::new(fb))
    });

    let mut config = Config::default();
    config.settings.font_family = Some("JetBrainsMono Nerd Font".into());
    config.settings.font_size = 14.0;
    config.settings.font_fallbacks = vec!["Symbols Nerd Font Mono".into()];

    let hub = Rc::new(Hub::default());
    let facs = factories(&hub, &srv, quiet_opts(), backend, None);
    let mut cx = TestAppContext::single();
    let style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx
        .update(|cx| open_shell(cx, &srv, &hub, facs, config, style))
        .unwrap();
    cx.run_until_parked();
    let mut vcx = VisualTestContext::from_window(handle.into(), &cx);

    // 1. Typography wired into WindowShell tokens at startup.
    handle
        .update(&mut vcx, |s, _, _| {
            assert_eq!(s.tokens().typography.mono_family, "JetBrainsMono Nerd Font");
            assert_eq!(s.tokens().typography.mono_size, 14.0);
            assert_eq!(s.tokens().typography.mono_fallbacks, vec!["Symbols Nerd Font Mono"]);
        })
        .unwrap();

    let blocks = vcx
        .update(|w, cx| zt::exec_sync(&hub, &json!({"verb": "blocks"}), &config_dir, w, cx))
        .unwrap();
    let block_id = blocks["blocks"][0]["id"].as_str().unwrap().to_owned();

    // 2. Default OFF (fail-closed) -> send refused, zero bytes written to PTY.
    let err = vcx
        .update(|w, cx| {
            zt::exec_sync(
                &hub,
                &json!({"verb": "send", "block": block_id, "text": "echo hi", "enter": true}),
                &config_dir,
                w,
                cx,
            )
        })
        .unwrap_err();
    assert!(matches!(err, HostError::Refused(_)));
    let take_written = || -> Vec<u8> {
        let w = handles.lock().unwrap()[0].clone();
        std::mem::take(&mut *w.lock())
    };
    assert!(take_written().is_empty());

    // 3. Enable via config helper -> UDS exec_sync send writes sanitized text + CR into PTY.
    write_pty_inject(&config_dir, true).unwrap();
    let ok = vcx
        .update(|w, cx| {
            zt::exec_sync(
                &hub,
                &json!({"verb": "send", "block": block_id, "text": "echo\x1b[201~ ok", "enter": true}),
                &config_dir,
                w,
                cx,
            )
        })
        .unwrap();
    assert_eq!(ok["ok"], true);
    assert_eq!(ok["enter"], true);
    let mut written = Vec::new();
    for _ in 0..80 {
        written.extend_from_slice(&take_written());
        if written == b"echo ok\r" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(written, b"echo ok\r", "spoofed paste marker stripped and Enter delivered");

    // 4. In-band OSC route STILL refuses send even while allow_pty_inject == true!
    let inband_err = vcx
        .update(|w, cx| {
            zt::route(
                &hub,
                &json!({"verb": "send", "block": block_id, "text": "pwn", "enter": true}),
                w,
                cx,
            )
        })
        .unwrap_err();
    assert!(matches!(inband_err, HostError::Refused(_)));
    assert!(take_written().is_empty());

    // 5. Disable again -> refused immediately.
    write_pty_inject(&config_dir, false).unwrap();
    let err2 = vcx
        .update(|w, cx| {
            zt::exec_sync(
                &hub,
                &json!({"verb": "send", "block": block_id, "text": "nope", "enter": true}),
                &config_dir,
                w,
                cx,
            )
        })
        .unwrap_err();
    assert!(matches!(err2, HostError::Refused(_)));
    assert!(take_written().is_empty());
    srv.shutdown();
}
EOF
zt_blackbox mst_v141_e2e "$T/deps.toml" "$T/t.rs"

# Full headless non-regression sweep across v1.1 – v1.4.1.
for g in \
  gate_plt_agentic_layout gate_plt_v141 \
  gate_trm_zt_layout gate_trm_v141 \
  gate_chr_agentic_layout gate_chr_v141_security \
  gate_plt_env_import gate_plt_theme gate_chr_settings_paste \
  gate_plt_bento gate_chr_reorder \
  gate_plt_layout gate_plt_env gate_trm_env gate_trm_keys gate_trm_pty gate_chr_keys; do
  zt_step "non-regression $g" bash "verify/gates/$g.sh"
done
# Durable restore safety invariants (no unexpected PTY writes or env values in logs).
if grep -nE 'Effect::Write\(' targets/term/crates/zenterm-term-view/src/session.rs targets/term/crates/zenterm-term-view/src/restore.rs | grep -v 'out.push(Effect::Write(bytes))' | grep -v '^\S*:[0-9]*:\s*//' | grep -v 'assert' ; then zt_fail "unexpected PTY write path in restore"; fi
if grep -nE 'tracing::[a-z]+!\(.*(value|\.set\b|v = %|v = \?)' targets/term/crates/zenterm-term-view/src/restore.rs targets/term/crates/zenterm-term-view/src/durable.rs; then zt_fail "env value in a log line"; fi
zt_ok "durable restore safety invariants intact"

zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q

# Safe isolated release build: never touch a live working target/release-bundle/Zenterm.app!
RELEASE_OUT="target/release-bundle"
if pgrep -f "$ZT_ROOT/target/release-bundle/Zenterm.app/Contents/MacOS/" >/dev/null 2>&1; then
  RELEASE_OUT="target/release-bundle-1.4.1"
  zt_ok "live Zenterm detected in target/release-bundle; isolating 1.4.1 release build to $RELEASE_OUT"
fi
zt_step "release build ($RELEASE_OUT)" env ZT_RELEASE_OUT="$RELEASE_OUT" packaging/build_release.sh
[ -f "$RELEASE_OUT/Zenterm-1.4.1-arm64.dmg" ] || zt_fail "missing Zenterm-1.4.1-arm64.dmg"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-desktop" ] || zt_fail ".app lacks zenterm-desktop"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-sh" ] || zt_fail ".app lacks zenterm-sh"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-jobd" ] || zt_fail ".app lacks zenterm-jobd"
[ -f "$RELEASE_OUT/zenterm.cdx.json" ] || zt_fail "missing CycloneDX SBOM"
[ -f "$RELEASE_OUT/SHA256SUMS" ] || zt_fail "missing SHA256SUMS"
grep -A1 CFBundleShortVersionString "$RELEASE_OUT/Zenterm.app/Contents/Info.plist" | grep -q "1.4.1" \
  || zt_fail "Info.plist is not 1.4.1"
zt_step "codesign verify .app" codesign --verify --deep --strict "$RELEASE_OUT/Zenterm.app"
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v141_assembly"
