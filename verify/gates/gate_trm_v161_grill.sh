#!/usr/bin/env bash
# TRM-014 oracle: Non-blocking async SSH/remote connect (zero UI deadlock on TOFU/2FA),
# deferred Startup Snippet, Serial Local Echo, clickable Broadcast pill, Search clearance,
# and zt ssh --system-ssh help.
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-term-view zenterm-sh
zt_step "unsafe audit (term-view + sh)" python3 verify/lib/unsafe_audit.py zenterm-term-view zenterm-sh
zt_step "TRM-012 non-regression" bash verify/gates/gate_trm_v15_ssh.sh
zt_step "TRM-013 non-regression" bash verify/gates/gate_trm_v16_channels.sh

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
zenterm-term-view = { path = "@ROOT@/targets/term/crates/zenterm-term-view" }
zenterm-cwd = { path = "@ROOT@/platform/crates/zenterm-cwd" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
serde_json = "1"
EOF

cat > "$T/t.rs" <<'EOF'
use gpui::{App, Context, IntoElement, Render, TestAppContext, VisualTestContext, Window};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use zenterm_cwd::HotCwdBus;
use zenterm_term_view::channels::RemoteOpener;
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{FakeBackend, META_STARTUP_SNIPPET, TermViewFactory};
use zenterm_view_api::host::{BlockView, BlockViewFactory, HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockId, BlockSpec, BlockStatus, ConnectionRef, DesignTokens, HostError, HotCwdSnapshot,
    TermStateUpdate, view_kind,
};

struct ViewWrap(Box<dyn BlockView>);
impl Render for ViewWrap {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.view()
    }
}

struct NoopHost {
    bus: Arc<HotCwdBus>,
    tokens: DesignTokens,
}

impl ShellHostApi for NoopHost {
    fn tokens(&self, _: &App) -> DesignTokens {
        self.tokens.clone()
    }
    fn hot_cwd(&self, _: &App) -> HotCwdSnapshot {
        self.bus.resolve()
    }
    fn publish_term_state(&self, u: TermStateUpdate, _: &mut App) {
        self.bus.publish(u);
    }
    fn request(&self, _: HostRequest, _: &mut Window, _: &mut App) -> Result<(), HostError> {
        Ok(())
    }
}

#[gpui::test]
fn trm_v161_nonblocking_connect_no_main_thread_deadlock(cx: &mut TestAppContext) {
    let connected = Arc::new(AtomicBool::new(false));
    let connected_bg = Arc::clone(&connected);

    let opener: RemoteOpener = Arc::new(move |_, _, _| {
        connected_bg.store(true, Ordering::SeqCst);
        Ok(Box::new(FakeBackend::replay(
            b"SSH READY\r\n$ ".to_vec(),
            ShellKind::Bash,
        )))
    });

    let fac = TermViewFactory::default().with_remote_opener(opener);
    let host: Rc<dyn ShellHostApi> = Rc::new(NoopHost {
        bus: HotCwdBus::new("/tmp"),
        tokens: DesignTokens::dark(),
    });
    let mut spec = BlockSpec::new(BlockId::new("blk-async-ssh"), view_kind::TERM);
    spec.connection = ConnectionRef::Ssh {
        user: Some("ops".into()),
        host: "10.0.0.9".into(),
        port: Some(22),
    };
    spec.meta
        .insert(META_STARTUP_SNIPPET.into(), serde_json::json!("uname -a"));

    let win = cx.add_window(|window, cx| {
        let started = Instant::now();
        let view = fac.create(spec.clone(), Rc::clone(&host), window, cx).unwrap();
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "TermViewFactory::create blocked UI thread for {:?}",
            started.elapsed()
        );
        // Opener runs asynchronously on background executor, NOT synchronously inside create()
        assert!(
            !connected.load(Ordering::SeqCst),
            "opener must not run synchronously on UI thread during create()"
        );
        let hdr = view.header(cx);
        assert_eq!(hdr.status, BlockStatus::Running);
        assert_eq!(hdr.badge.as_deref(), Some("Connecting…"));
        ViewWrap(view)
    });

    let vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.run_until_parked();
    assert!(connected.load(Ordering::SeqCst));
    let _ = host;
}
EOF

zt_step "zt ssh --system-ssh doc check" grep -q -- "--system-ssh" targets/term/crates/zenterm-sh/src/cmd/push.rs
zt_step "serial:local_echo guard" grep -q "serial:local_echo" targets/term/crates/zenterm-term-view/src/view.rs
zt_step "ToggleBroadcastPane clickable pill" grep -q "ToggleBroadcastPane" targets/term/crates/zenterm-term-view/src/overlay.rs
zt_step "search pill clearance" grep -q "self.search.is_open()" targets/term/crates/zenterm-term-view/src/overlay.rs

zt_blackbox trm_v161_grill "$T/deps.toml" "$T/t.rs"
echo "PASS gate_trm_v161_grill"
