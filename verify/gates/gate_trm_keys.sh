#!/usr/bin/env bash
# TRM-007 oracle (headless): classic macOS terminal shortcuts in the pane
# (blueprints/V12_FIXES_SPEC.md §2, pane table). Unit tests assert one row each on the encoder /
# action; a black-box test drives the real TermBlockView through gpui's TestAppContext
# (TestPlatform: no real window, no focus stealing) with a FakeBackend recording PTY bytes and
# resizes. Never launches the app.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
CR="zenterm-vt zenterm-term-view"
zt_crate_checks $CR
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py $CR

# One named unit test per pane-table row (V12_FIXES_SPEC §2).
K=targets/term/crates/zenterm-term-view/src/keys.rs
TH=targets/term/crates/zenterm-term-view/src/theme.rs
for t in row_cmd_left_right_line_start_end row_alt_left_right_word_motion row_cmd_backspace_kills_to_line_start \
         row_alt_backspace_deletes_previous_word row_cmd_delete_kills_to_line_end row_alt_delete_deletes_next_word \
         row_shift_enter_inserts_newline row_cmd_up_down_prompt_jumps row_scrollback_top_bottom_sends_no_bytes \
         row_font_zoom_chords row_linux_ctrl_shift_copy_paste unbound_cmd_chords_stay_app_shortcuts \
         prompt_jump_over_real_terminal_marks; do
  grep -q "fn $t()" $K || zt_fail "keys.rs lacks row test '$t'"
done
for t in font_zoom_steps_clamps_and_resets font_size_persists_in_spec_meta font_override_drives_cell_metrics; do
  grep -q "fn $t()" $TH || zt_fail "theme.rs lacks test '$t'"
done
zt_ok "one unit test per pane-table row"
grep -q 'cfg!(target_os = "linux")' $K || zt_fail "Linux Ctrl+Shift+C/V must be gated on target_os = linux"
zt_ok "Linux clipboard chords are platform-gated"

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
parking_lot = "0.12"
serde_json = "1"
EOF
cat > "$T/t.rs" <<'EOF'
//! The real pane, built by TermViewFactory as the window shell does, in a TestPlatform window.
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Entity, Focusable, IntoElement, Render, TestAppContext, VisualTestContext, Window, div, prelude::*};
use parking_lot::Mutex;
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{FakeBackend, GridSize, TermBlockView, TermViewFactory, ViewOptions};
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockId, BlockSpec, ConnectionRef, CwdSource, DesignTokens, HostError, HotCwdSnapshot, ResolutionLevel,
    ShellState, TermStateUpdate, ThemeMode, view_kind,
};

struct StubHost;
impl ShellHostApi for StubHost {
    fn tokens(&self, _: &gpui::App) -> DesignTokens { DesignTokens::for_mode(ThemeMode::Dark) }
    fn hot_cwd(&self, _: &gpui::App) -> HotCwdSnapshot {
        HotCwdSnapshot { block_id: Some(BlockId::new("blk-keys")), connection: ConnectionRef::Local, cwd: "/tmp".into(),
            git_branch: None, source: CwdSource::Osc7, level: ResolutionLevel::FocusedTerm, shell_state: ShellState::Ready, seq: 1 }
    }
    fn publish_term_state(&self, _: TermStateUpdate, _: &mut gpui::App) {}
    fn request(&self, _: HostRequest, _: &mut Window, _: &mut gpui::App) -> Result<(), HostError> { Ok(()) }
}

struct Root { pane: Entity<TermBlockView> }
impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div().size_full().child(self.pane.clone()) }
}

type Log<T> = Arc<Mutex<Vec<T>>>;

/// Three prompts (OSC 133 A, OSC 16162 ready, OSC 133 A), each followed by 80 output lines.
fn script() -> Vec<u8> {
    let mut s = String::new();
    for (i, intro) in ["\x1b]133;A\x07", "\x1b]16162;ready\x07", "\x1b]133;A\x07"].iter().enumerate() {
        s.push_str(&format!("{intro}$ cmd{i}\r\n"));
        for n in 0..80 { s.push_str(&format!("out{i}-{n}\r\n")); }
    }
    s.push_str("\x1b]133;A\x07$ ");
    s.into_bytes()
}

fn open(cx: &mut TestAppContext, meta: Option<serde_json::Value>) -> (Entity<TermBlockView>, Log<u8>, Log<GridSize>, &mut VisualTestContext) {
    open_sized(cx, meta, None)
}

fn open_sized(cx: &mut TestAppContext, meta: Option<serde_json::Value>, spawn_size: Option<GridSize>)
    -> (Entity<TermBlockView>, Log<u8>, Log<GridSize>, &mut VisualTestContext) {
    let logs: Arc<Mutex<Option<(Log<u8>, Log<GridSize>)>>> = Arc::default();
    let slot = Arc::clone(&logs);
    let factory = TermViewFactory::default()
        .with_options(ViewOptions { blink: false, static_pointer: true, reduce_motion: Some(true), spawn_size, ..ViewOptions::default() })
        .with_backend(Arc::new(move |_, _| {
            let b = FakeBackend::replay(script(), ShellKind::Zsh);
            *slot.lock() = Some((b.written(), b.sizes()));
            Ok(Box::new(b))
        }));
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let mut spec = BlockSpec::new("blk-keys".into(), view_kind::TERM).with_cwd("/tmp");
        if let Some(v) = meta { spec.meta.insert("term:fontsize".into(), v); }
        let pane = factory.build(&spec, Rc::new(StubHost), window, cx).expect("build term pane");
        let focus = pane.read(cx).focus_handle(cx);
        window.focus(&focus);
        Root { pane }
    });
    let pane = vcx.update(|_, cx| root.read(cx).pane.clone());
    let (written, sizes) = logs.lock().clone().expect("backend created");
    let want = script().len() as u64;
    let deadline = Instant::now() + Duration::from_secs(10);
    while vcx.update(|_, cx| pane.read(cx).bytes_parsed()) < want {
        assert!(Instant::now() < deadline, "replay not parsed");
        vcx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    vcx.update(|w, _| w.refresh());
    vcx.run_until_parked();
    (pane, written, sizes, vcx)
}

fn settle(vcx: &mut VisualTestContext) {
    vcx.run_until_parked();
    std::thread::sleep(Duration::from_millis(30));
    vcx.run_until_parked();
}

fn top_line(vcx: &mut VisualTestContext, pane: &Entity<TermBlockView>) -> (usize, String) {
    vcx.update(|_, cx| { let t = pane.read(cx).terminal().lock(); (t.display_offset(), t.line_text(0)) })
}

#[test]
fn editing_chords_reach_the_pty_and_cmd_letters_do_not() {
    let mut cx = TestAppContext::single();
    let (_pane, written, _, vcx) = open(&mut cx, None);
    written.lock().clear();
    vcx.simulate_keystrokes("cmd-left cmd-right alt-left alt-right cmd-backspace alt-backspace cmd-delete alt-delete shift-enter");
    settle(vcx);
    assert_eq!(written.lock().as_slice(), b"\x01\x05\x1bb\x1bf\x15\x17\x0b\x1bd\n", "pane-table bytes in order");
    written.lock().clear();
    vcx.simulate_keystrokes("cmd-t cmd-z cmd-shift-left cmd-1 cmd-up cmd-down cmd-home cmd-end shift-home shift-end");
    settle(vcx);
    assert!(written.lock().is_empty(), "unbound Cmd chords and view-only keys send nothing: {:?}", written.lock());
}

#[test]
fn prompt_jumps_and_scrollback_keys_move_the_viewport() {
    let mut cx = TestAppContext::single();
    // Spawn at the laid-out grid size so no resize reflows the replayed history: zenterm-vt's
    // prompt index loses line identity when a resize reallocates rows (see the TRM-007 notes).
    let size = {
        let (_, _, sizes, _) = open(&mut cx, None);
        *sizes.lock().last().expect("laid out")
    };
    let (pane, written, _, vcx) = open_sized(&mut cx, None, Some(size));
    written.lock().clear();
    vcx.simulate_keystrokes("cmd-up");
    assert_eq!(top_line(vcx, &pane).1, "$ cmd2");
    vcx.simulate_keystrokes("cmd-up");
    assert_eq!(top_line(vcx, &pane).1, "$ cmd1", "OSC 16162 ready is a prompt mark");
    vcx.simulate_keystrokes("cmd-down");
    assert_eq!(top_line(vcx, &pane).1, "$ cmd2");
    vcx.simulate_keystrokes("shift-home");
    let history = vcx.update(|_, cx| pane.read(cx).terminal().lock().history_size());
    assert_eq!(top_line(vcx, &pane), (history, "$ cmd0".to_string()), "scrollback top");
    vcx.simulate_keystrokes("shift-end");
    assert_eq!(top_line(vcx, &pane).0, 0, "live screen");
    vcx.simulate_keystrokes("cmd-home");
    assert_eq!(top_line(vcx, &pane).0, history);
    vcx.simulate_keystrokes("cmd-end");
    assert_eq!(top_line(vcx, &pane).0, 0);
    settle(vcx);
    assert!(written.lock().is_empty(), "view scrolling writes no bytes");
}

#[test]
fn font_zoom_persists_in_meta_and_resizes_the_pty() {
    let mut cx = TestAppContext::single();
    let (pane, _, sizes, vcx) = open(&mut cx, None);
    let base = vcx.update(|_, cx| pane.read(cx).font_size());
    let cols = |sizes: &Log<GridSize>| sizes.lock().last().map(|s| s.cols).expect("pty sized");
    let before = cols(&sizes);
    vcx.simulate_keystrokes("cmd-= cmd-+ cmd-shift-=");
    settle(vcx);
    let (size, meta) = vcx.update(|_, cx| { let p = pane.read(cx); (p.font_size(), p.spec().meta.get("term:fontsize").cloned()) });
    assert_eq!(size, base + 3.0);
    assert_eq!(meta, Some(serde_json::json!(base + 3.0)), "persisted in spec meta");
    assert!(cols(&sizes) < before, "bigger cells → fewer columns sent to the PTY ({} → {})", before, cols(&sizes));
    vcx.simulate_keystrokes("cmd-0");
    settle(vcx);
    let (size, meta) = vcx.update(|_, cx| { let p = pane.read(cx); (p.font_size(), p.spec().meta.get("term:fontsize").cloned()) });
    assert_eq!((size, meta), (base, None), "reset clears the override");
    assert_eq!(cols(&sizes), before, "PTY back to the original width");
    for _ in 0..40 { vcx.simulate_keystrokes("cmd--"); }
    assert_eq!(vcx.update(|_, cx| pane.read(cx).font_size()), 8.0, "clamped at 8 pt");
    for _ in 0..40 { vcx.simulate_keystrokes("cmd-="); }
    assert_eq!(vcx.update(|_, cx| pane.read(cx).font_size()), 32.0, "clamped at 32 pt");
}

#[test]
fn font_size_is_read_from_spec_meta_on_build() {
    let mut cx = TestAppContext::single();
    let (pane, _, sizes, vcx) = open(&mut cx, Some(serde_json::json!(20)));
    assert_eq!(vcx.update(|_, cx| pane.read(cx).font_size()), 20.0);
    assert_eq!(vcx.update(|_, cx| pane.read(cx).spec().meta.get("term:fontsize").cloned()), Some(serde_json::json!(20)));
    let mut cx2 = TestAppContext::single();
    let (_, _, base_sizes, _) = open(&mut cx2, None);
    let last = |s: &Log<GridSize>| s.lock().last().map(|g| g.cols).expect("pty sized");
    assert!(last(&sizes) < last(&base_sizes), "a 20 pt pane spawns narrower than the default");
}
EOF
zt_blackbox trm_keys "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_trm_keys"
