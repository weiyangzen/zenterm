//! v1.8.1 end-to-end GPUI closure regressions for `zenterm-term-view`:
//! 1. Unsubmitted injected input (`BlockCommand::InjectInput { enter: false }`) is persisted to
//!    block meta immediately, is NOT double-pasted on crash-reattach to the same durable job,
//!    IS automatically re-injected after a full restart/respawn once the pane is ready, and is
//!    cleared as soon as the user submits with Enter.
//! 2. Codex-style `file://` / `vscode://` / `javascript:` OSC 8 hyperlinks are still stripped
//!    to inert plain text under Threat Model T-03 while producing zero toast spam.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Entity, IntoElement, Render, TestAppContext, Window, div, prelude::*};
use parking_lot::Mutex;
use serde_json::{Map, Value};
use zenterm_durable_job::{JobServer, JobServerConfig};
use zenterm_term_closure::{Watchdog, wait_until};
use zenterm_term_view::durable::DurableJobs;
use zenterm_term_view::restore::{META_JOB, META_PENDING_INPUT, RestoreConfig};
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{FakeBackend, GridSize, TermBlockView, TermViewFactory, ViewOptions};
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockCommand, BlockId, BlockSpec, ConnectionRef, CwdSource, DesignTokens, HostError, HotCwdSnapshot,
    ResolutionLevel, ShellState, TermStateUpdate, ThemeMode, view_kind,
};

struct RecordingHost {
    meta: Arc<Mutex<Map<String, Value>>>,
}

impl ShellHostApi for RecordingHost {
    fn tokens(&self, _: &gpui::App) -> DesignTokens {
        DesignTokens::for_mode(ThemeMode::Dark)
    }
    fn hot_cwd(&self, _: &gpui::App) -> HotCwdSnapshot {
        HotCwdSnapshot {
            block_id: Some(BlockId::new("blk-v181")),
            connection: ConnectionRef::Local,
            cwd: "/tmp".into(),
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
    fn merge_block_meta(
        &self,
        _block_id: &BlockId,
        updates: &Map<String, Value>,
        _window: &mut Window,
        _cx: &mut gpui::App,
    ) -> bool {
        let mut m = self.meta.lock();
        for (k, v) in updates {
            if v.is_null() {
                m.remove(k);
            } else {
                m.insert(k.clone(), v.clone());
            }
        }
        true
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

#[cfg(unix)]
#[test]
fn pending_input_survives_restart_and_never_doubles_on_crash_reattach() {
    let _w = Watchdog::new("v181_pending_input_restart", 60);
    let dir = tempfile::tempdir().expect("tmp");
    let sock = dir.path().join("jobs.sock");
    let _srv = JobServer::bind(JobServerConfig::new(&sock))
        .expect("bind")
        .start()
        .expect("start");
    let jobs = DurableJobs::new(&sock);
    let persisted_meta: Arc<Mutex<Map<String, Value>>> = Arc::default();

    let make_factory = || {
        TermViewFactory::default()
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
            .with_restore(RestoreConfig {
                durable: Some(Arc::clone(&jobs)),
                shell: Some("/bin/sh".into()),
                argv_of: Some(Arc::new(|_| {
                    Some(vec![
                        "/bin/sh".into(),
                        "-c".into(),
                        // Mimics a TUI composer: enables bracketed paste, prints marker, echoes stdin.
                        "stty -icanon -echo min 1 time 0; printf '\\033[?2004hREADY\\r\\n'; exec dd bs=1 2>/dev/null".into(),
                    ])
                })),
                resume_agents: false,
            })
    };

    let screen_text = |pane: &Entity<TermBlockView>, cx: &mut gpui::VisualTestContext| -> String {
        cx.update(|_, cx| {
            let t = pane.read(cx).terminal().lock();
            (0..24).map(|r| t.line_text(r)).collect::<Vec<_>>().join("\n")
        })
    };

    // 1. First launch: inject unsubmitted prompt without Enter.
    let job1: String;
    {
        let mut cx = TestAppContext::single();
        let host: Rc<dyn ShellHostApi> = Rc::new(RecordingHost {
            meta: Arc::clone(&persisted_meta),
        });
        let factory = make_factory();
        let mut spec =
            BlockSpec::new("blk-v181".into(), view_kind::TERM).with_cwd(dir.path().to_string_lossy());
        spec.meta = persisted_meta
            .lock()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<BTreeMap<_, _>>();
        let (root, vcx) = cx.add_window_view(|window, cx| {
            let pane = factory.build(&spec, host, window, cx).expect("build 1");
            Root { pane }
        });
        let pane = vcx.update(|_, cx| root.read(cx).pane.clone());
        vcx.run_until_parked();
        wait_until("initial READY output", Duration::from_secs(5), || {
            vcx.run_until_parked();
            screen_text(&pane, vcx).contains("READY")
        });
        job1 = vcx.update(|_, cx| pane.read(cx).durable_job().expect("job1").to_owned());
        assert_eq!(
            persisted_meta.lock().get(META_JOB).and_then(Value::as_str),
            Some(job1.as_str())
        );

        vcx.update(|window, cx| {
            pane.update(cx, |p, cx| {
                p.handle_command(
                    BlockCommand::InjectInput {
                        text: "DRAFT_ALPHA_750".into(),
                        enter: false,
                    },
                    window,
                    cx,
                )
                .expect("inject");
            });
        });
        vcx.run_until_parked();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            vcx.run_until_parked();
            if screen_text(&pane, vcx).contains("DRAFT_ALPHA_750") {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let scr = screen_text(&pane, vcx);
        let bp = vcx.update(|_, cx| pane.read(cx).bytes_parsed());
        let br = vcx.update(|_, cx| pane.read(cx).terminal().lock().mode_bracketed_paste());
        assert!(
            scr.contains("DRAFT_ALPHA_750"),
            "bp={bp} bracketed={br} screen:\n{scr:?}"
        );
        let saved = persisted_meta
            .lock()
            .get(META_PENDING_INPUT)
            .cloned()
            .expect("term:pending_input persisted");
        assert_eq!(saved.get("text").and_then(Value::as_str), Some("DRAFT_ALPHA_750"));
        assert_eq!(
            saved.get("injected_job").and_then(Value::as_str),
            Some(job1.as_str())
        );
    }

    // 2. Crash recovery (durable job1 STILL alive): must reattach to job1 and NOT double-paste!
    {
        let mut cx = TestAppContext::single();
        let host: Rc<dyn ShellHostApi> = Rc::new(RecordingHost {
            meta: Arc::clone(&persisted_meta),
        });
        let factory = make_factory();
        let mut spec =
            BlockSpec::new("blk-v181".into(), view_kind::TERM).with_cwd(dir.path().to_string_lossy());
        spec.meta = persisted_meta
            .lock()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<BTreeMap<_, _>>();
        let (root, vcx) = cx.add_window_view(|window, cx| {
            let pane = factory.build(&spec, host, window, cx).expect("build 2");
            Root { pane }
        });
        let pane = vcx.update(|_, cx| root.read(cx).pane.clone());
        vcx.run_until_parked();
        let job2 = vcx.update(|_, cx| pane.read(cx).durable_job().expect("job2").to_owned());
        assert_eq!(job2, job1, "crash recovery must reattach to live job1");
        std::thread::sleep(Duration::from_millis(800));
        vcx.run_until_parked();
        let text = screen_text(&pane, vcx);
        assert_eq!(
            text.matches("DRAFT_ALPHA_750").count(),
            1,
            "crash reattach must NOT double-paste the draft; screen:\n{text}"
        );
    }

    // 3. Normal restart / reboot (job1 killed): must respawn job3 AND re-inject DRAFT_ALPHA_750!
    jobs.kill_and_remove_sync(&job1);
    {
        let mut cx = TestAppContext::single();
        let host: Rc<dyn ShellHostApi> = Rc::new(RecordingHost {
            meta: Arc::clone(&persisted_meta),
        });
        let factory = make_factory();
        let mut spec =
            BlockSpec::new("blk-v181".into(), view_kind::TERM).with_cwd(dir.path().to_string_lossy());
        spec.meta = persisted_meta
            .lock()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<BTreeMap<_, _>>();
        let (root, vcx) = cx.add_window_view(|window, cx| {
            let pane = factory.build(&spec, host, window, cx).expect("build 3");
            Root { pane }
        });
        let pane = vcx.update(|_, cx| root.read(cx).pane.clone());
        vcx.run_until_parked();
        let job3 = vcx.update(|_, cx| pane.read(cx).durable_job().expect("job3").to_owned());
        assert_ne!(job3, job1, "restart after kill must spawn a new job");

        // Wait for bracketed-paste settle (~600 ms) and automatic re-injection into the new PTY.
        wait_until(
            "respawned pane re-injects persisted draft",
            Duration::from_secs(6),
            || {
                vcx.executor().advance_clock(Duration::from_millis(100));
                vcx.run_until_parked();
                screen_text(&pane, vcx).contains("DRAFT_ALPHA_750")
            },
        );
        let saved = persisted_meta
            .lock()
            .get(META_PENDING_INPUT)
            .cloned()
            .expect("draft remains tracked for new job until user presses Enter");
        assert_eq!(
            saved.get("injected_job").and_then(Value::as_str),
            Some(job3.as_str())
        );

        // Pressing Enter submits the prompt and clears term:pending_input so future restarts won't replay it.
        vcx.update(|window, cx| {
            pane.update(cx, |p, cx| p.write_user_input(b"\r".to_vec(), window, cx));
        });
        vcx.run_until_parked();
        assert!(
            !persisted_meta.lock().contains_key(META_PENDING_INPUT),
            "Enter must clear term:pending_input from persisted meta"
        );
        jobs.kill_and_remove_sync(&job3);
    }
}

#[test]
fn osc8_codex_hyperlinks_stripped_without_toast_spam_in_real_view() {
    let _w = Watchdog::new("v181_osc8_no_toast_spam", 30);
    let mut cx = TestAppContext::single();
    let meta: Arc<Mutex<Map<String, Value>>> = Arc::default();
    let host: Rc<dyn ShellHostApi> = Rc::new(RecordingHost { meta });
    let burst = concat!(
        "\x1b]8;;file:///Users/mac/renders/main.png\x07main.png\x1b]8;;\x07 ",
        "\x1b]8;;vscode://file/tmp/a.rs\x07a.rs\x1b]8;;\x07 ",
        "\x1b]8;;javascript:alert(1)\x07click\x1b]8;;\x07\r\n"
    )
    .as_bytes()
    .to_vec();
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
            Ok(Box::new(FakeBackend::replay(burst.clone(), ShellKind::Zsh)))
        }));
    let (root, vcx) = cx.add_window_view(|window, cx| {
        let spec = BlockSpec::new("blk-osc8".into(), view_kind::TERM).with_cwd("/tmp");
        let pane = factory.build(&spec, host, window, cx).expect("build osc8");
        Root { pane }
    });
    let pane = vcx.update(|_, cx| root.read(cx).pane.clone());
    wait_until("osc8 replay rendered", Duration::from_secs(3), || {
        vcx.run_until_parked();
        vcx.update(|_, cx| pane.read(cx).terminal().lock().line_text(0).contains("main.png"))
    });
    vcx.update(|_, cx| {
        let p = pane.read(cx);
        let term = p.terminal().lock();
        assert_eq!(term.line_text(0), "main.png a.rs click");
        assert_eq!(
            term.hyperlink_at(0, 0),
            None,
            "file:// must remain stripped (T-03)"
        );
        assert_eq!(
            term.hyperlink_at(0, 10),
            None,
            "vscode:// must remain stripped (T-03)"
        );
        assert_eq!(
            term.hyperlink_at(0, 16),
            None,
            "javascript: must remain stripped (T-03)"
        );
        assert!(
            p.active_toast().is_none(),
            "passive stripped OSC 8 links must not flash warning toast: {:?}",
            p.active_toast()
        );
    });
}
