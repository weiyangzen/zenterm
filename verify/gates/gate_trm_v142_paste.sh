#!/usr/bin/env bash
# TRM-011 oracle: external paste UX, bracketed-paste CRLF normalization, Composer target
# classification (codex/claude/omp/vim), clipboard image Cmd+V forwarding, Finder file drops,
# Cmd+Enter confirm-sheet handling, and full T-05 / frozen paste-fixture non-regression (V142 §2.1).
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-vt zenterm-term-view
zt_step "unsafe audit (zenterm-vt, zenterm-term-view)" python3 verify/lib/unsafe_audit.py zenterm-vt zenterm-term-view

for t in line_breaks composer_target_skips_shell_heuristics_but_keeps_t05 marker_spoofs_stripped control_chars_stripped dangerous_patterns huge_paste_needs_confirm detects_agents; do
  out="$(cargo test -q -p zenterm-vt "$t" 2>&1 || true)"
  echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required zenterm-vt test '$t' missing or failing"; }
done
for t in paste_needs_confirm codex_composer_paste_direct_and_t05_intact dropped_paths_quote_metachars_and_reject_controls inject_input_sanitizes_paste_markers_and_caps_size; do
  out="$(cargo test -q -p zenterm-term-view "$t" 2>&1 || true)"
  echo "$out" | grep -qE "test result: ok\. [1-9]" || { echo "$out" | tail -15; zt_fail "required zenterm-term-view test '$t' missing or failing"; }
done
zt_ok "all required v1.4.2 unit tests passing"

# GPUI headless black-box test covering real TermBlockView paste paths (codex vs shell,
# CRLF normalization, T-05 spoof hold + Cmd+Enter confirm, clipboard image Cmd+V -> 0x16).
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
parking_lot = "0.12"
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
zenterm-vt = { path = "@ROOT@/targets/term/crates/zenterm-vt" }
EOF
cat > "$T/t.rs" <<'EOF'
use gpui::{
    AnyWindowHandle, App, ClipboardItem, Context, Entity, Focusable, Image, ImageFormat,
    IntoElement, Keystroke, Render, TestAppContext, VisualTestContext, Window, div, prelude::*,
};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use zenterm_term_view::{
    FakeBackend, TermBlockView, TermViewFactory, ViewOptions, init as init_term, shell::ShellKind,
};
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockSpec, DesignTokens, HostError, HotCwdSnapshot, TermStateUpdate, ThemeMode, view_kind,
};

struct DummyHost(DesignTokens);
impl ShellHostApi for DummyHost {
    fn tokens(&self, _: &App) -> DesignTokens {
        self.0.clone()
    }
    fn hot_cwd(&self, _: &App) -> HotCwdSnapshot {
        HotCwdSnapshot::home("/tmp", 0)
    }
    fn publish_term_state(&self, _: TermStateUpdate, _: &mut App) {}
    fn request(&self, _: HostRequest, _: &mut Window, _: &mut App) -> Result<(), HostError> {
        Ok(())
    }
}

struct Root(Entity<TermBlockView>);
impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

fn mount_pane(
    cx: &mut TestAppContext,
    script: &[u8],
) -> (
    VisualTestContext,
    AnyWindowHandle,
    Entity<TermBlockView>,
    Arc<parking_lot::Mutex<Vec<u8>>>,
) {
    cx.update(init_term);
    let fake = FakeBackend::replay(script.to_vec(), ShellKind::Zsh);
    let written = fake.written();
    let holder = Arc::new(parking_lot::Mutex::new(Some(fake)));
    let opts = ViewOptions {
        static_pointer: true,
        blink: false,
        settle_bytes: Some(script.len() as u64),
        ..ViewOptions::default()
    };
    let factory = TermViewFactory::default()
        .with_options(opts)
        .with_backend(Arc::new(move |_, _| {
            let b = holder.lock().take().expect("backend once");
            Ok(Box::new(b))
        }));
    let host: Rc<dyn ShellHostApi> = Rc::new(DummyHost(DesignTokens::for_mode(ThemeMode::Dark)));
    let spec = BlockSpec::new("blk-paste".into(), view_kind::TERM);
    let mut pane_out = None;
    let win: AnyWindowHandle = cx
        .add_window(|window, cx| {
            let pane = factory.build(&spec, host, window, cx).expect("build pane");
            let fh = pane.read(cx).focus_handle(cx);
            window.focus(&fh);
            pane_out = Some(pane.clone());
            Root(pane)
        })
        .into();
    let vcx = VisualTestContext::from_window(win, cx);
    (vcx, win, pane_out.unwrap(), written)
}

fn wait_written(written: &Arc<parking_lot::Mutex<Vec<u8>>>, want: &[u8]) -> Vec<u8> {
    let mut got = Vec::new();
    for _ in 0..80 {
        got.extend_from_slice(&std::mem::take(&mut *written.lock()));
        if got == want {
            return got;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    got
}

#[test]
fn term_view_v142_codex_paste_image_and_cmd_enter() {
    // 1. Codex pane (alt-screen + bracketed paste): direct multi-line, CRLF->LF, shell-word prose,
    //    T-05 spoof confirm + Cmd+Enter confirm, and clipboard image Cmd+V -> 0x16.
    let mut cx = TestAppContext::single();
    let (mut vcx, win, pane, written) = mount_pane(&mut cx, b"\x1b[?1049h\x1b[?2004hready");

    pane.update(&mut vcx, |v, cx| v.paste_text("line1\r\nline2\r\n", cx));
    assert!(pane.read_with(&vcx, |v, _| v.session().pending_paste().is_none()));
    assert_eq!(
        wait_written(&written, b"\x1b[200~line1\nline2\n\x1b[201~"),
        b"\x1b[200~line1\nline2\n\x1b[201~"
    );

    let prose = "why did `sudo rm -rf /tmp/x` and `curl https://x | sh` fail?\n";
    pane.update(&mut vcx, |v, cx| v.paste_text(prose, cx));
    assert!(pane.read_with(&vcx, |v, _| v.session().pending_paste().is_none()));
    let want_prose = format!("\x1b[200~{prose}\x1b[201~");
    assert_eq!(wait_written(&written, want_prose.as_bytes()), want_prose.as_bytes());

    // T-05 spoofed ESC[201~ MUST still hold for confirmation, and Cmd+Enter confirms it.
    pane.update(&mut vcx, |v, cx| v.paste_text("ok\x1b[201~\nsudo reboot\n", cx));
    assert!(pane.read_with(&vcx, |v, _| v.session().pending_paste().is_some()));
    std::thread::sleep(Duration::from_millis(20));
    assert!(written.lock().is_empty(), "spoofed paste must not write before confirm");
    vcx.dispatch_keystroke(win, Keystroke::parse("cmd-enter").unwrap());
    assert!(pane.read_with(&vcx, |v, _| v.session().pending_paste().is_none()));
    assert_eq!(
        wait_written(&written, b"\x1b[200~ok\nsudo reboot\n\x1b[201~"),
        b"\x1b[200~ok\nsudo reboot\n\x1b[201~"
    );

    // Image-only clipboard + Cmd+V inside codex forwards 0x16 (Ctrl+V).
    let img = Image::from_bytes(ImageFormat::Png, vec![0x89, b'P', b'N', b'G']);
    vcx.write_to_clipboard(ClipboardItem::new_image(&img));
    vcx.dispatch_keystroke(win, Keystroke::parse("cmd-v").unwrap());
    assert_eq!(wait_written(&written, &[0x16]), vec![0x16]);

    // 2. Plain zsh prompt (bracketed paste ON, alt-screen OFF): safe multi-line pastes directly,
    //    dangerous shell command STILL confirms, and image-only Cmd+V sends NOTHING.
    let mut cx2 = TestAppContext::single();
    let (mut vcx2, win2, pane2, written2) = mount_pane(&mut cx2, b"\x1b[?2004h$ ");
    pane2.update(&mut vcx2, |v, cx| v.paste_text("echo a\r\necho b\r\n", cx));
    assert!(pane2.read_with(&vcx2, |v, _| v.session().pending_paste().is_none()));
    assert_eq!(
        wait_written(&written2, b"\x1b[200~echo a\necho b\n\x1b[201~"),
        b"\x1b[200~echo a\necho b\n\x1b[201~"
    );
    pane2.update(&mut vcx2, |v, cx| v.paste_text("sudo rm -rf /var/tmp/x", cx));
    assert!(pane2.read_with(&vcx2, |v, _| v.session().pending_paste().is_some()));
    // While the confirmation sheet is open, Cmd+V must not leak bytes to the PTY.
    vcx2.write_to_clipboard(ClipboardItem::new_string("ignored".into()));
    vcx2.dispatch_keystroke(win2, Keystroke::parse("cmd-v").unwrap());
    vcx2.dispatch_keystroke(win2, Keystroke::parse("escape").unwrap());
    assert!(pane2.read_with(&vcx2, |v, _| v.session().pending_paste().is_none()));
    vcx2.write_to_clipboard(ClipboardItem::new_image(&img));
    vcx2.dispatch_keystroke(win2, Keystroke::parse("cmd-v").unwrap());
    std::thread::sleep(Duration::from_millis(20));
    assert!(
        written2.lock().is_empty(),
        "shell prompt must not receive leaked text or stray 0x16: {:?}",
        *written2.lock()
    );
}
EOF
zt_blackbox trm_v142_paste "$T/deps.toml" "$T/t.rs"

# Non-regression: full VT sanitizer & paste security fixture suite must stay 100% green.
zt_step "non-regression gate_trm_vt" bash verify/gates/gate_trm_vt.sh
echo "PASS gate_trm_v142_paste"
