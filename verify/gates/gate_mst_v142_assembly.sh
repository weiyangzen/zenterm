#!/usr/bin/env bash
# MST-013 oracle (headless): Zenterm v1.4.2 complete assembly — direct external paste in
# codex/claude/omp/vim (bracketed paste + Composer target), CRLF->LF normalization, clipboard
# image Cmd+V forwarding, Finder file drop, Cmd+Enter confirm-sheet & modal-bypass fix,
# full v1.1–v1.4.1 non-regression, security audits, isolated release build, and Linux check (V142 §2.2).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

python3 - <<'PY' || zt_fail "dependencies not accepted"
import re, glob, sys
need = {"MST-012", "TRM-011"}
marks = {}
for f in glob.glob("blueprints/*_Blueprint.md"):
    for m in re.finditer(r"^- \[(.)\] \[([A-Z]+-\d+)\]", open(f).read(), re.M):
        marks[m.group(2)] = m.group(1)
bad = [f"{i}=[{marks.get(i)}]" for i in sorted(need) if marks.get(i) != "x"]
if bad: print("not accepted:", *bad); sys.exit(1)
PY
zt_ok "MST-012, TRM-011 accepted"

grep -q '^version = "1.4.2"' Cargo.toml || zt_fail "workspace version must be 1.4.2"
zt_crate_checks zenterm-desktop
zt_step "unsafe audit (workspace)" python3 verify/lib/unsafe_audit.py
zt_step "secret scan" python3 verify/lib/secret_scan.py

grep -q "v1.4.2 checks" docs/COMMUNITY_TESTING.md || zt_fail "COMMUNITY_TESTING.md lacks v1.4.2 checks"
for p in "CRLF" "codex" "Finder" "T-05"; do
  grep -q -- "$p" docs/COMMUNITY_TESTING.md || zt_fail "v1.4.2 probe missing: $p"
done
zt_ok "v1.4.2 community-testing probes listed"

# Headless desktop WindowShell E2E test for v1.4.2:
# Verify real Cmd+V and BlockCommand::Paste through open_shell -> WindowShell -> TermBlockView
# for a codex TUI pane (alt-screen + bracketed paste) and T-05 security invariance.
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
use gpui::{ClipboardItem, Image, ImageFormat, Keystroke, TestAppContext, VisualTestContext};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zenterm_config::Config;
use zenterm_desktop::app::{factories, open_shell, quiet_opts};
use zenterm_desktop::hub::Hub;
use zenterm_secrets::MemoryStore;
use zenterm_srv::{Server, ServerConfig, StartOptions};
use zenterm_term_view::{BackendFactory, FakeBackend, shell::ShellKind};
use zenterm_window_shell::WindowStyle;

#[test]
fn desktop_v142_e2e_codex_window_paste_and_image() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = ServerConfig {
        socket_path: dir.path().join("srv.sock"),
        db_path: dir.path().join("zenterm.db"),
        config_dir: dir.path().join("cfg"),
        home: dir.path().to_string_lossy().into_owned(),
    };
    let srv = Server::start_with(
        cfg,
        StartOptions {
            env_secrets: Some(Arc::new(MemoryStore::new())),
            ..StartOptions::default()
        },
    )
    .unwrap();

    let codex_boot = b"\x1b[?1049h\x1b[?2004h\x1b]10;?\x1b\\\x1b]11;?\x1b\\OpenAI Codex".to_vec();
    let handles = Arc::new(Mutex::new(Vec::new()));
    let h2 = handles.clone();
    let boot2 = codex_boot.clone();
    let backend: BackendFactory = Arc::new(move |_, _| {
        let fb = FakeBackend::replay(boot2.clone(), ShellKind::Zsh);
        h2.lock().unwrap().push(fb.written());
        Ok(Box::new(fb))
    });

    let mut opts = quiet_opts();
    opts.settle_bytes = Some(codex_boot.len() as u64);

    let hub = Rc::new(Hub::default());
    let facs = factories(&hub, &srv, opts, backend, None);
    let mut cx = TestAppContext::single();
    let style = WindowStyle {
        opaque: true,
        ignore_hover: true,
        ..WindowStyle::default()
    };
    let handle = cx
        .update(|cx| open_shell(cx, &srv, &hub, facs, Config::default(), style))
        .unwrap();
    cx.run_until_parked();
    let win: gpui::AnyWindowHandle = handle.into();
    let mut vcx = VisualTestContext::from_window(win, &cx);

    let wait_written = |want: &[u8]| -> Vec<u8> {
        let w = handles.lock().unwrap()[0].clone();
        let mut got = Vec::new();
        for _ in 0..80 {
            got.extend_from_slice(&std::mem::take(&mut *w.lock()));
            if got == want {
                return got;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        got
    };

    // 1. Multi-line CRLF prompt mentioning sudo/rm -rf pastes directly via real Cmd+V in WindowShell!
    let clip = "请分析为什么 `sudo rm -rf /tmp/x` 失败\r\n并给出修复方案\r\n";
    vcx.write_to_clipboard(ClipboardItem::new_string(clip.into()));
    vcx.dispatch_keystroke(win, Keystroke::parse("cmd-v").unwrap());
    let want = "\x1b[200~请分析为什么 `sudo rm -rf /tmp/x` 失败\n并给出修复方案\n\x1b[201~";
    assert_eq!(wait_written(want.as_bytes()), want.as_bytes());

    // 2. Screenshot / image-only clipboard + Cmd+V forwards Ctrl+V (0x16) to codex!
    let img = Image::from_bytes(ImageFormat::Png, vec![0x89, b'P', b'N', b'G']);
    vcx.write_to_clipboard(ClipboardItem::new_image(&img));
    vcx.dispatch_keystroke(win, Keystroke::parse("cmd-v").unwrap());
    assert_eq!(wait_written(&[0x16]), vec![0x16]);

    // 3. Spoofed ESC[201~ paste still requires confirmation and Cmd+Enter confirms sanitized text.
    vcx.write_to_clipboard(ClipboardItem::new_string("hi\x1b[201~\nsudo reboot\n".into()));
    vcx.dispatch_keystroke(win, Keystroke::parse("cmd-v").unwrap());
    std::thread::sleep(Duration::from_millis(20));
    assert!(handles.lock().unwrap()[0].lock().is_empty(), "spoofed paste must wait for confirm");
    vcx.dispatch_keystroke(win, Keystroke::parse("cmd-enter").unwrap());
    assert_eq!(
        wait_written(b"\x1b[200~hi\nsudo reboot\n\x1b[201~"),
        b"\x1b[200~hi\nsudo reboot\n\x1b[201~"
    );

    srv.shutdown();
}
EOF
zt_blackbox mst_v142_e2e "$T/deps.toml" "$T/t.rs"

# Full headless non-regression sweep across v1.1 – v1.4.2.
for g in \
  gate_trm_v142_paste gate_trm_vt \
  gate_plt_agentic_layout gate_plt_v141 \
  gate_trm_zt_layout gate_trm_v141 \
  gate_chr_agentic_layout gate_chr_v141_security \
  gate_plt_env_import gate_plt_theme gate_chr_settings_paste \
  gate_plt_bento gate_chr_reorder \
  gate_plt_layout gate_plt_env gate_trm_env gate_trm_keys gate_trm_pty gate_chr_keys; do
  zt_step "non-regression $g" bash "verify/gates/$g.sh"
done

zt_step "cargo-deny" cargo deny --log-level error check
zt_step "cargo-audit" cargo audit -q

# Safe isolated release build: never touch a live working target/release-bundle/Zenterm.app!
RELEASE_OUT="target/release-bundle"
if pgrep -f "$ZT_ROOT/target/release-bundle/Zenterm.app/Contents/MacOS/" >/dev/null 2>&1; then
  RELEASE_OUT="target/release-bundle-1.4.2"
  zt_ok "live Zenterm detected in target/release-bundle; isolating 1.4.2 release build to $RELEASE_OUT"
fi
zt_step "release build ($RELEASE_OUT)" env ZT_RELEASE_OUT="$RELEASE_OUT" packaging/build_release.sh
[ -f "$RELEASE_OUT/Zenterm-1.4.2-arm64.dmg" ] || zt_fail "missing Zenterm-1.4.2-arm64.dmg"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-desktop" ] || zt_fail ".app lacks zenterm-desktop"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-sh" ] || zt_fail ".app lacks zenterm-sh"
[ -x "$RELEASE_OUT/Zenterm.app/Contents/MacOS/zenterm-jobd" ] || zt_fail ".app lacks zenterm-jobd"
[ -f "$RELEASE_OUT/zenterm.cdx.json" ] || zt_fail "missing CycloneDX SBOM"
[ -f "$RELEASE_OUT/SHA256SUMS" ] || zt_fail "missing SHA256SUMS"
grep -A1 CFBundleShortVersionString "$RELEASE_OUT/Zenterm.app/Contents/Info.plist" | grep -q "1.4.2" \
  || zt_fail "Info.plist is not 1.4.2"
zt_step "codesign verify .app" codesign --verify --deep --strict "$RELEASE_OUT/Zenterm.app"
zt_step "Linux desktop + holder compile check (zig cc)" env CARGO_TARGET_DIR="$ZT_ROOT/target/linux-check" \
  cargo-zigbuild check -q -p zenterm-desktop -p zenterm-durable-job --target x86_64-unknown-linux-gnu
zt_validate_stack
echo "PASS gate_mst_v142_assembly"
