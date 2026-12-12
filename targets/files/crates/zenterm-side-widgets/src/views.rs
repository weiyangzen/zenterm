//! GPUI views: [`SysinfoView`] (CPU/RAM sparklines) and [`ProcessesView`] (process table
//! with confirmed, pid-reuse-safe signals).
use crate::processes::{ProcRow, ProcessProbe, Sig, SignalFlow, sort_rows};
use crate::sampler::{HISTORY, SysHistory, SysSource, gib};
use crate::style::{Style, sparkline};
use gpui::{
    App, Context, Div, FocusHandle, Focusable, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, Task,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder, px, uniform_list,
};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Shared, lockable source handles (sampling may run off the UI thread).
pub type SharedSource = Arc<Mutex<Box<dyn SysSource>>>;
/// Shared probe handle.
pub type SharedProbe = Arc<Mutex<Box<dyn ProcessProbe>>>;

fn card(st: &Style) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(st.space(2))
        .p(st.space(3))
        .rounded(px(6.0))
        .bg(st.strip)
        .border_1()
        .border_color(st.hairline)
}

fn small_button(
    id: &'static str,
    label: impl Into<SharedString>,
    st: &Style,
    enabled: bool,
) -> gpui::Stateful<Div> {
    let hover = st.hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(20.0))
        .px(st.space(2))
        .rounded(px(4.0))
        .text_size(st.small())
        .font(st.ui(FontWeight::MEDIUM))
        .whitespace_nowrap()
        .text_color(if enabled {
            st.secondary
        } else {
            st.muted.opacity(0.6)
        })
        .when(enabled, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
        .child(label.into())
}

/// CPU / memory widget.
pub struct SysinfoView {
    style: Style,
    history: SysHistory,
    source: SharedSource,
    bus: Option<Arc<zenterm_cwd::HotCwdBus>>,
    focus: FocusHandle,
    visible: bool,
    _poll: Option<Task<()>>,
}

impl Focusable for SysinfoView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SysinfoView {
    /// Sample `source` every `interval` (`None`: never; render `history` as given).
    pub fn new(
        style: Style,
        source: SharedSource,
        history: SysHistory,
        interval: Option<Duration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let poll = interval.map(|every| {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    if this.update(cx, |v, cx| v.sample(cx)).is_err() {
                        break;
                    }
                    cx.background_executor().timer(every).await;
                }
            })
        });
        Self {
            style,
            history,
            source,
            bus: None,
            focus: cx.focus_handle(),
            visible: true,
            _poll: poll,
        }
    }

    /// Attach `HotCwdBus` so the widget header displays the live active host badge (`local` vs `ssh:host`).
    pub fn set_hot_cwd_bus(&mut self, bus: Arc<zenterm_cwd::HotCwdBus>) {
        self.bus = Some(bus);
    }

    /// Visibility lifecycle hook (`FIL-008`): pause periodic sampling while hidden.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible {
            self.sample(cx);
        }
    }

    /// Whether this widget is currently visible.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    fn sample(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let reading = match self.source.lock() {
            Ok(mut s) => s.read(),
            Err(_) => return,
        };
        self.history.record(reading);
        cx.notify();
    }

    /// Current history.
    pub fn history(&self) -> &SysHistory {
        &self.history
    }

    fn metric(
        st: &Style,
        title: &str,
        value: String,
        detail: String,
        values: Vec<f32>,
        color: Hsla,
        ceiling: f32,
    ) -> Div {
        card(st)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(st.space(2))
                    .child(
                        div()
                            .text_size(st.small())
                            .text_color(st.muted)
                            .child(title.to_string()),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(st.small())
                            .font(st.tabular(FontWeight::NORMAL))
                            .text_color(st.muted)
                            .child(detail),
                    ),
            )
            .child(
                div()
                    .text_size(px(22.0))
                    .font(st.tabular(FontWeight::SEMIBOLD))
                    .text_color(st.text)
                    .child(value),
            )
            .child(sparkline(values, color, HISTORY, ceiling).h(px(44.0)).w_full())
    }
}

impl Render for SysinfoView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let st = &self.style;
        let h = &self.history;
        let r = h.last;
        let host_badge = self.bus.as_ref().map(|b| b.resolve().connection.short_label());
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .gap(st.space(3))
            .p(st.space(3))
            .bg(st.canvas)
            .font(st.ui(FontWeight::NORMAL))
            .text_size(st.base())
            .text_color(st.text)
            .when_some(host_badge, |d, label| {
                d.child(
                    div()
                        .text_size(st.small())
                        .text_color(st.secondary)
                        .font(st.ui(FontWeight::MEDIUM))
                        .child(SharedString::from(format!("Host · {label}"))),
                )
            })
            .child(Self::metric(
                st,
                "CPU",
                format!("{:.0}%", r.cpu),
                format!("{} cores · peak {:.0}%", r.cores, h.cpu.peak()),
                h.cpu.values().collect(),
                st.accent,
                (h.cpu.peak() * 1.25).clamp(25.0, 100.0),
            ))
            .child(Self::metric(
                st,
                "Memory",
                format!("{:.0}%", r.mem_percent()),
                format!("{} / {}", gib(r.mem_used), gib(r.mem_total)),
                h.mem.values().collect(),
                Hsla::from(st.tokens.terminal.ansi[6]),
                100.0,
            ))
            .when(
                r.disk_used_pct.is_some() || r.load_avg.is_some() || r.net_rx_bytes.is_some(),
                |d| {
                    let disk = r
                        .disk_used_pct
                        .map(|p| format!("Disk {p:.0}%"))
                        .unwrap_or_default();
                    let load = r
                        .load_avg
                        .map(|(l1, l5, l15)| format!("Load {l1:.2} {l5:.2} {l15:.2}"))
                        .unwrap_or_default();
                    let net = match (r.net_rx_bytes, r.net_tx_bytes) {
                        (Some(rx), Some(tx)) => format!("Net ↓{} / ↑{}", gib(rx), gib(tx)),
                        _ => String::new(),
                    };
                    let parts: Vec<String> =
                        [load, disk, net].into_iter().filter(|s| !s.is_empty()).collect();
                    d.child(
                        card(st)
                            .child(
                                div()
                                    .text_size(st.small())
                                    .text_color(st.muted)
                                    .child("Remote Telemetry"),
                            )
                            .child(
                                div()
                                    .text_size(st.small())
                                    .font(st.tabular(FontWeight::MEDIUM))
                                    .text_color(st.text)
                                    .child(SharedString::from(parts.join(" · "))),
                            ),
                    )
                },
            )
    }
}

/// Process table widget.
pub struct ProcessesView {
    style: Style,
    rows: Vec<ProcRow>,
    probe: SharedProbe,
    bus: Option<Arc<zenterm_cwd::HotCwdBus>>,
    flow: SignalFlow,
    selected: Option<u32>,
    status: Option<(String, bool)>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    visible: bool,
    _poll: Option<Task<()>>,
}

impl Focusable for ProcessesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ProcessesView {
    /// List processes now, then every `interval` (on the background executor).
    pub fn new(
        style: Style,
        probe: SharedProbe,
        interval: Option<Duration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut rows = probe.lock().map(|mut p| p.list()).unwrap_or_default();
        sort_rows(&mut rows);
        let poll = interval.map(|every| {
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(every).await;
                    let Ok(probe_opt) = this.read_with(cx, |v, _| v.visible.then(|| Arc::clone(&v.probe)))
                    else {
                        break;
                    };
                    let Some(probe) = probe_opt else {
                        continue;
                    };
                    let mut rows = cx
                        .background_executor()
                        .spawn(async move { probe.lock().map(|mut p| p.list()).unwrap_or_default() })
                        .await;
                    sort_rows(&mut rows);
                    if this
                        .update(cx, |v, cx| {
                            v.rows = rows;
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
        });
        Self {
            style,
            rows,
            probe,
            bus: None,
            flow: SignalFlow::default(),
            selected: None,
            status: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            visible: true,
            _poll: poll,
        }
    }

    /// Visibility lifecycle hook (`FIL-008`): pause periodic process probes while hidden.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible {
            let probe = Arc::clone(&self.probe);
            cx.spawn(async move |this, cx| {
                let mut rows = cx
                    .background_executor()
                    .spawn(async move { probe.lock().map(|mut p| p.list()).unwrap_or_default() })
                    .await;
                sort_rows(&mut rows);
                let _ = this.update(cx, |v, cx| {
                    if v.visible {
                        v.rows = rows;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Whether this process monitor is currently visible.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Attach `HotCwdBus` so the Processes header displays the live active host badge (`Y8`).
    pub fn set_hot_cwd_bus(&mut self, bus: Arc<zenterm_cwd::HotCwdBus>) {
        self.bus = Some(bus);
    }

    /// Select a pid.
    pub fn select(&mut self, pid: u32, cx: &mut Context<Self>) {
        self.selected = Some(pid);
        if let Some(i) = self.rows.iter().position(|r| r.pid == pid) {
            self.scroll.scroll_to_item(i, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// Ask to send `sig` to the selected process (opens the confirmation; sends nothing).
    pub fn request_signal(&mut self, sig: Sig, cx: &mut Context<Self>) {
        let Some(row) = self
            .selected
            .and_then(|p| self.rows.iter().find(|r| r.pid == p))
            .cloned()
        else {
            return;
        };
        if let Err(e) = self.flow.request(&row, sig) {
            self.status = Some((e.to_string(), true));
        }
        cx.notify();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let result = match self.probe.lock() {
            Ok(mut p) => self.flow.confirm(p.as_mut()),
            Err(_) => return,
        };
        self.status = Some(match result {
            Ok(p) => (format!("Sent {} to {} ({})", p.sig.name(), p.name, p.pid), false),
            Err(e) => (e.to_string(), true),
        });
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.flow.cancel();
        cx.notify();
    }

    fn confirm_sheet(&self, cx: &mut Context<Self>) -> Option<Div> {
        let st = &self.style;
        let p = self.flow.pending()?;
        let destructive = p.sig.destructive();
        let (bg, fg) = if destructive {
            (st.error_bg, st.error)
        } else {
            (st.selected, st.text)
        };
        Some(
            div()
                .absolute()
                .bottom(st.space(3))
                .left(st.space(3))
                .right(st.space(3))
                .flex()
                .flex_col()
                .gap(st.space(2))
                .p(st.space(3))
                .rounded(px(10.0))
                .bg(st.elevated)
                .border_1()
                .border_color(st.hairline_strong)
                .shadow_lg()
                .child(div().font(st.ui(FontWeight::MEDIUM)).child(p.prompt()))
                .child(
                    div()
                        .text_size(st.small())
                        .text_color(st.muted)
                        .child("The process identity (pid + start time) is re-checked before sending."),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(st.space(2))
                        .child(
                            small_button("sig-cancel", "Cancel", st, true)
                                .on_click(cx.listener(|v, _, _, cx| v.cancel(cx))),
                        )
                        .child(
                            small_button("sig-send", format!("Send {}", p.sig.name()), st, true)
                                .bg(bg)
                                .text_color(fg)
                                .on_click(cx.listener(|v, _, _, cx| v.confirm(cx))),
                        ),
                ),
        )
    }

    fn row(r: &ProcRow, st: &Style, selected: bool) -> gpui::Stateful<Div> {
        let hover = st.hover;
        let cpu_color = if r.cpu >= 50.0 { st.warning } else { st.secondary };
        div()
            .id(("proc", r.pid as usize))
            .flex()
            .w_full()
            .items_center()
            .h(px(st.tokens.geometry.files_row_height))
            .mx(st.space(1))
            .px(st.space(2))
            .gap(st.space(2))
            .rounded(px(4.0))
            .when(selected, |d| d.bg(st.selected))
            .when(!selected, |d| d.hover(move |s| s.bg(hover)))
            .child(
                div()
                    .w(px(56.0))
                    .text_right()
                    .font(st.tabular(FontWeight::NORMAL))
                    .text_color(st.muted)
                    .child(r.pid.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(r.name.clone()),
            )
            .child(
                div()
                    .w(px(56.0))
                    .text_right()
                    .font(st.tabular(FontWeight::NORMAL))
                    .text_color(cpu_color)
                    .child(format!("{:.1}", r.cpu)),
            )
            .child(
                div()
                    .w(px(72.0))
                    .text_right()
                    .font(st.tabular(FontWeight::NORMAL))
                    .text_color(st.secondary)
                    .child(format!("{:.0} MB", r.mem as f64 / (1024.0 * 1024.0))),
            )
    }
}

impl Render for ProcessesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.style.clone();
        let has_sel = self.selected.is_some();
        let n = self.rows.len();
        let sheet = self.confirm_sheet(cx);
        let host_badge = self.bus.as_ref().map(|b| b.resolve().connection.short_label());
        let (term_label, term_sig) = if cfg!(windows) {
            let sig = if Sig::Term.is_supported() {
                Sig::Term
            } else {
                Sig::Kill
            };
            ("End", sig)
        } else {
            ("Terminate", Sig::Term)
        };
        let header = |label: &'static str, w: Option<f32>| {
            let d = div().text_right().child(label);
            match w {
                Some(w) => d.w(px(w)),
                None => d.flex_1().text_left(),
            }
        };
        div()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(st.canvas)
            .font(st.ui(FontWeight::NORMAL))
            .text_size(st.base())
            .text_color(st.text)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(st.space(2))
                    .h(px(32.0))
                    .px(st.space(3))
                    .bg(st.header)
                    .border_b_1()
                    .border_color(st.hairline_strong)
                    .child(div().font(st.ui(FontWeight::MEDIUM)).child("Processes"))
                    .child(
                        div()
                            .text_size(st.small())
                            .font(st.tabular(FontWeight::NORMAL))
                            .text_color(st.muted)
                            .child(n.to_string()),
                    )
                    .when_some(host_badge, |d, label| {
                        d.child(
                            div()
                                .text_size(st.small())
                                .text_color(st.secondary)
                                .child(SharedString::from(format!("Host · {label}"))),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        small_button("sig-term", term_label, &st, has_sel).when(has_sel, |b| {
                            b.on_click(cx.listener(move |v, _, _, cx| v.request_signal(term_sig, cx)))
                        }),
                    )
                    .child(small_button("sig-kill", "Kill", &st, has_sel).when(has_sel, |b| {
                        b.on_click(cx.listener(|v, _, _, cx| v.request_signal(Sig::Kill, cx)))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(24.0))
                    .mx(st.space(1))
                    .px(st.space(2))
                    .gap(st.space(2))
                    .text_size(st.small())
                    .text_color(st.muted)
                    .border_b_1()
                    .border_color(st.hairline)
                    .child(header("PID", Some(56.0)))
                    .child(header("Name", None))
                    .child(header("CPU %", Some(56.0)))
                    .child(header("Memory", Some(72.0))),
            )
            .child(
                div().flex_1().min_h_0().pt(st.space(1)).child(
                    uniform_list(
                        "proc-rows",
                        n,
                        cx.processor(|v, range: Range<usize>, _, cx| {
                            let st = v.style.clone();
                            v.rows[range]
                                .iter()
                                .map(|r| {
                                    let pid = r.pid;
                                    Self::row(r, &st, v.selected == Some(pid))
                                        .on_click(cx.listener(move |v, _, _, cx| v.select(pid, cx)))
                                })
                                .collect()
                        }),
                    )
                    .track_scroll(self.scroll.clone())
                    .size_full(),
                ),
            )
            .when_some(self.status.clone(), |d, (msg, err)| {
                d.child(
                    div()
                        .flex_none()
                        .h(px(24.0))
                        .px(st.space(3))
                        .flex()
                        .items_center()
                        .border_t_1()
                        .border_color(st.hairline)
                        .text_size(st.small())
                        .text_color(if err { st.error } else { st.success })
                        .child(msg),
                )
            })
            .children(sheet)
    }
}
