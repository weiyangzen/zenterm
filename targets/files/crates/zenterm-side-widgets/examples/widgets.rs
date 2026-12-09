//! Golden-style demo of the side widgets (named `widgets` so its binary never collides with the files view `golden`) (fixture data, no live sampling):
//!
//! ```text
//! cargo run -p zenterm-side-widgets --example widgets -- --scene widgets --theme dark|light
//! ```
use gpui::{
    App, AppContext, Application, Bounds, Context, Entity, IntoElement, ParentElement, Render, Styled,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, px, size,
};
use std::io::Write;
use std::sync::{Arc, Mutex};
use zenterm_side_widgets::processes::FixtureProbe;
use zenterm_side_widgets::style::Style;
use zenterm_side_widgets::views::{SharedProbe, SharedSource};
use zenterm_side_widgets::{ProcRow, ProcessesView, Sig, SysHistory, SysReading, SysSource, SysinfoView};
use zenterm_view_api::{DesignTokens, ThemeMode};

struct Fixed;
impl SysSource for Fixed {
    fn read(&mut self) -> SysReading {
        SysReading::default()
    }
}

struct Root {
    sys: Entity<SysinfoView>,
    procs: Entity<ProcessesView>,
    style: Style,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .bg(self.style.canvas)
            .child(
                div()
                    .w(px(360.0))
                    .h_full()
                    .border_r_1()
                    .border_color(self.style.hairline_strong)
                    .child(self.sys.clone()),
            )
            .child(div().flex_1().h_full().child(self.procs.clone()))
    }
}

fn history() -> SysHistory {
    let mut h = SysHistory::default();
    for i in 0..60 {
        let t = i as f32;
        let cpu = 28.0 + 18.0 * (t / 6.0).sin() + 9.0 * (t / 2.3).cos() + if i > 48 { 25.0 } else { 0.0 };
        let used = (14.2 + 0.04 * t + 0.6 * (t / 9.0).sin()) * 1024.0 * 1024.0 * 1024.0;
        h.record(SysReading {
            cpu,
            mem_used: used as u64,
            mem_total: 32 * 1024 * 1024 * 1024,
            cores: 10,
            ..SysReading::default()
        });
    }
    h
}

fn rows() -> Vec<ProcRow> {
    let names = [
        ("cargo", 182.4, 1_420),
        ("rust-analyzer", 64.0, 2_310),
        ("zenterm", 12.5, 412),
        ("node", 8.1, 655),
        ("claude", 6.3, 380),
        ("WindowServer", 5.9, 290),
        ("zsh", 0.4, 9),
        ("sshd", 0.2, 6),
        ("git", 0.1, 21),
        ("postgres", 2.2, 148),
        ("Safari", 3.4, 910),
        ("mds_stores", 1.1, 77),
        ("tmux", 0.3, 12),
        ("vim", 0.0, 18),
        ("launchd", 0.1, 30),
        ("python3", 22.7, 512),
        ("docker", 4.4, 760),
        ("kernel_task", 9.8, 1_024),
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, (n, cpu, mb))| ProcRow {
            pid: 400 + (i as u32) * 137,
            name: (*n).into(),
            cpu: *cpu,
            mem: *mb * 1024 * 1024,
            start_time: 1_700_000_000 + i as u64,
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let scene = get("--scene").unwrap_or_default();
    if scene != "widgets" {
        eprintln!("unknown --scene {scene:?}; expected \"widgets\"");
        std::process::exit(2);
    }
    let mode = if get("--theme").as_deref() == Some("light") {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("zenterm golden widgets".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            ..Default::default()
        };
        let handle = cx.open_window(opts, move |window, cx| {
            let style = Style::new(DesignTokens::for_mode(mode));
            let source: SharedSource = Arc::new(Mutex::new(Box::new(Fixed)));
            let probe: SharedProbe = Arc::new(Mutex::new(Box::new(FixtureProbe {
                rows: rows(),
                sent: vec![],
            })));
            let st = style.clone();
            let sys = cx.new(|cx| SysinfoView::new(st, source, history(), None, window, cx));
            let st = style.clone();
            let procs = cx.new(|cx| {
                let mut v = ProcessesView::new(st, probe, None, window, cx);
                v.select(400 + 3 * 137, cx);
                v.request_signal(Sig::Term, cx);
                v
            });
            cx.new(|_| Root { sys, procs, style })
        });
        if let Ok(h) = handle {
            let _ = h.update(cx, |_, window, _| {
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|_, _| {
                        println!("ZT_GOLDEN_READY");
                        let _ = std::io::stdout().flush();
                    })
                })
            });
        }
    });
}
