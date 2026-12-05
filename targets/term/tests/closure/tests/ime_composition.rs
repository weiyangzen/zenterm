//! IME composition through the terminal pane's real `EntityInputHandler`, headless.
//!
//! gpui's `test-support` TestAppContext opens the real `TermBlockView` (built by
//! `TermViewFactory`, exactly as the window shell does) in a TestPlatform window. The platform
//! side is driven through gpui's own `ElementInputHandler` adapter — the object the view
//! registers with the window and the macOS `NSTextInputClient` bridge calls into — so the
//! calls take the same route as AppKit's `setMarkedText:` / `insertText:`. The pane's process
//! is a `FakeBackend` that records every byte the view writes to the "PTY".

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Bounds, Context, ElementInputHandler, Entity, Focusable, InputHandler, IntoElement, Render,
    TestAppContext, VisualTestContext, Window, div, point, prelude::*, px, size,
};
use parking_lot::Mutex;
use zenterm_term_closure::{Watchdog, wait_until};
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{FakeBackend, GridSize, TermBlockView, TermViewFactory, ViewOptions};
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockId, BlockSpec, ConnectionRef, CwdSource, DesignTokens, HostError, HotCwdSnapshot, ResolutionLevel,
    ShellState, TermStateUpdate, ThemeMode, view_kind,
};

const CWD: &str = "/tmp";

/// Minimal window shell: fixed tokens and hot CWD; publications and requests are ignored.
struct StubHost;

impl ShellHostApi for StubHost {
    fn tokens(&self, _: &gpui::App) -> DesignTokens {
        DesignTokens::for_mode(ThemeMode::Dark)
    }
    fn hot_cwd(&self, _: &gpui::App) -> HotCwdSnapshot {
        HotCwdSnapshot {
            block_id: Some(BlockId::new("blk-ime")),
            connection: ConnectionRef::Local,
            cwd: CWD.into(),
            git_branch: None,
            source: CwdSource::Osc7,
            level: ResolutionLevel::FocusedTerm,
            shell_state: ShellState::Ready,
            seq: 1,
        }
    }
    fn publish_term_state(&self, _: TermStateUpdate, _: &mut gpui::App) {}
    fn request(&self, _: HostRequest, _: &mut Window, _: &mut gpui::App) -> Result<(), HostError> {
        Ok(())
    }
}

struct Root {
    pane: Entity<TermBlockView>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.pane.clone())
    }
}

type Written = Arc<Mutex<Vec<u8>>>;

/// Open a pane whose backend replays a prompt; returns the pane and the backend's write log.
fn open_pane(cx: &mut TestAppContext) -> (Entity<TermBlockView>, Written, &mut VisualTestContext) {
    let written: Arc<Mutex<Option<Written>>> = Arc::default();
    let slot = Arc::clone(&written);
    let factory = TermViewFactory::default()
        .with_options(ViewOptions {
            blink: false,
            static_pointer: true,
            reduce_motion: Some(true),
            spawn_size: Some(GridSize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            }),
            ..ViewOptions::default()
        })
        .with_backend(Arc::new(move |_, _| {
            let backend = FakeBackend::replay(b"\x1b]16162;ready\x07$ ".to_vec(), ShellKind::Zsh);
            *slot.lock() = Some(backend.written());
            Ok(Box::new(backend))
        }));
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let spec = BlockSpec::new("blk-ime".into(), view_kind::TERM).with_cwd(CWD);
        let pane = factory
            .build(&spec, Rc::new(StubHost), window, cx)
            .expect("build term pane");
        let focus = pane.read(cx).focus_handle(cx);
        window.focus(&focus);
        Root { pane }
    });
    let pane = vcx.update(|_, cx| root.read(cx).pane.clone());
    let log = written.lock().clone().expect("backend created");
    (pane, log, vcx)
}

fn written_text(log: &Written) -> String {
    String::from_utf8_lossy(&log.lock()).into_owned()
}

#[test]
fn ime_composition() {
    let _w = Watchdog::new("ime_composition", 60);
    let mut cx = TestAppContext::single();
    let (pane, log, vcx) = open_pane(&mut cx);
    vcx.run_until_parked();
    let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(800.0), px(600.0)));
    let mut handler = ElementInputHandler::new(bounds, pane.clone());

    // 1. A cancelled composition writes nothing.
    vcx.update(|window, cx| {
        handler.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
        assert_eq!(handler.marked_text_range(window, cx), Some(0..2));
        handler.unmark_text(window, cx);
        assert_eq!(handler.marked_text_range(window, cx), None);
    });

    // 2. Marked text `你` is preedit only: shown, never sent to the PTY.
    vcx.update(|window, cx| {
        handler.replace_and_mark_text_in_range(None, "你", Some(1..1), window, cx);
        assert_eq!(
            handler.marked_text_range(window, cx),
            Some(0..1),
            "preedit marked"
        );
        let sel = handler.selected_text_range(false, window, cx).expect("selection");
        assert_eq!(sel.range, 1..1, "IME caret after the preedit");
        let mut adjusted = None;
        assert_eq!(
            handler.text_for_range(0..1, &mut adjusted, window, cx).as_deref(),
            Some("你")
        );
        assert_eq!(adjusted, Some(0..1));
    });
    vcx.run_until_parked();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(written_text(&log), "", "marked text must not reach the PTY");

    // 3. Commit `你好`: exactly those UTF-8 bytes reach the backend, and composition ends.
    vcx.update(|window, cx| {
        handler.replace_text_in_range(None, "你好", window, cx);
        assert_eq!(handler.marked_text_range(window, cx), None, "composition ended");
    });
    vcx.run_until_parked();
    wait_until(
        "committed text to reach the backend",
        Duration::from_secs(5),
        || !log.lock().is_empty(),
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        log.lock().as_slice(),
        "你好".as_bytes(),
        "bytes written to the backend"
    );
    println!(
        "ime_composition: marked '你' wrote nothing; commit wrote {:?}",
        written_text(&log)
    );
}
