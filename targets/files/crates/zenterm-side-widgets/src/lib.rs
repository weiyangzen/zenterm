//! `zenterm-side-widgets` — optional, lightweight side widgets for the widget rail.
//!
//! * [`SysinfoFactory`] (kind `sysinfo`): CPU and RAM with one-minute sparklines, sampled
//!   once per second through the [`sysinfo`] crate; numbers use `tabular-nums`.
//! * [`ProcessesFactory`] (kind `processes`): a virtualized process table. Signals need an
//!   explicit confirmation and are refused if the pid was recycled in the meantime
//!   (identity = pid + start time, see [`processes::SignalFlow`]).
#![forbid(unsafe_code)]

pub mod processes;
pub mod remote;
pub mod sampler;
pub mod style;
pub mod views;

pub use processes::{ProcRow, ProcessProbe, Sig, SignalError, SignalFlow};
pub use remote::{HybridProcessProbe, HybridSysSource, RemoteProbeLookup};
pub use sampler::{SysHistory, SysReading, SysSource};
pub use views::{ProcessesView, SysinfoView};

use gpui::{AnyView, App, AppContext, Entity, FocusHandle, Focusable, Window};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zenterm_view_api::host::{BlockView, BlockViewFactory, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, HostError, view_kind};

/// Sampling period of the sysinfo widget.
pub const SYSINFO_INTERVAL: Duration = Duration::from_secs(1);
/// Refresh period of the process table.
pub const PROCESSES_INTERVAL: Duration = Duration::from_secs(2);

/// Factory for the `sysinfo` widget (local, or local + remote SSH telemetry via `HotCwdBus`).
#[derive(Clone, Default)]
pub struct SysinfoFactory {
    remote: Option<(
        Arc<zenterm_cwd::HotCwdBus>,
        RemoteProbeLookup,
        tokio::runtime::Handle,
    )>,
}

impl std::fmt::Debug for SysinfoFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SysinfoFactory")
            .field("remote", &self.remote.is_some())
            .finish()
    }
}

impl SysinfoFactory {
    /// Wire remote SSH telemetry following `bus` (`V15` §3.4, `FIL-006`).
    pub fn with_remote_telemetry(
        mut self,
        bus: Arc<zenterm_cwd::HotCwdBus>,
        lookup: RemoteProbeLookup,
        rt: tokio::runtime::Handle,
    ) -> Self {
        self.remote = Some((bus, lookup, rt));
        self
    }
}

impl BlockViewFactory for SysinfoFactory {
    fn kind(&self) -> &'static str {
        view_kind::SYSINFO
    }
    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let style = style::Style::new(host.tokens(cx));
        let source: views::SharedSource = match &self.remote {
            Some((bus, lookup, rt)) => Arc::new(Mutex::new(Box::new(HybridSysSource::new(
                Arc::clone(bus),
                Arc::clone(lookup),
                rt.clone(),
            )))),
            None => Arc::new(Mutex::new(Box::<sampler::SysinfoSource>::default())),
        };
        let bus_for_badge = self.remote.as_ref().map(|(b, _, _)| Arc::clone(b));
        let view = cx.new(|cx| {
            let mut v = SysinfoView::new(
                style,
                source,
                SysHistory::default(),
                Some(SYSINFO_INTERVAL),
                window,
                cx,
            );
            if let Some(b) = bus_for_badge {
                v.set_hot_cwd_bus(b);
            }
            v
        });
        Ok(Box::new(WidgetBlock {
            spec,
            view,
            kind: view_kind::SYSINFO,
            title: "System",
        }))
    }
}

/// Factory for the `processes` widget (local, or local + remote SSH process monitor via `HotCwdBus`).
#[derive(Clone, Default)]
pub struct ProcessesFactory {
    remote: Option<(
        Arc<zenterm_cwd::HotCwdBus>,
        RemoteProbeLookup,
        tokio::runtime::Handle,
    )>,
}

impl std::fmt::Debug for ProcessesFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessesFactory")
            .field("remote", &self.remote.is_some())
            .finish()
    }
}

impl ProcessesFactory {
    /// Wire remote SSH process listing following `bus` (`V15` §3.4, `FIL-006`).
    pub fn with_remote_telemetry(
        mut self,
        bus: Arc<zenterm_cwd::HotCwdBus>,
        lookup: RemoteProbeLookup,
        rt: tokio::runtime::Handle,
    ) -> Self {
        self.remote = Some((bus, lookup, rt));
        self
    }
}

impl BlockViewFactory for ProcessesFactory {
    fn kind(&self) -> &'static str {
        view_kind::PROCESSES
    }
    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let style = style::Style::new(host.tokens(cx));
        let probe: views::SharedProbe = match &self.remote {
            Some((bus, lookup, rt)) => Arc::new(Mutex::new(Box::new(HybridProcessProbe::new(
                Arc::clone(bus),
                Arc::clone(lookup),
                rt.clone(),
            )))),
            None => Arc::new(Mutex::new(Box::<processes::SysinfoProbe>::default())),
        };
        let bus_for_badge = self.remote.as_ref().map(|(b, _, _)| Arc::clone(b));
        let view = cx.new(|cx| {
            let mut v = ProcessesView::new(style, probe, Some(PROCESSES_INTERVAL), window, cx);
            if let Some(b) = bus_for_badge {
                v.set_hot_cwd_bus(b);
            }
            v
        });
        Ok(Box::new(WidgetBlock {
            spec,
            view,
            kind: view_kind::PROCESSES,
            title: "Processes",
        }))
    }
}

/// Visibility hook implemented by side-widget views (`FIL-008`).
pub trait VisibilityTarget: Sized + 'static {
    fn set_widget_visible(&mut self, visible: bool, cx: &mut gpui::Context<Self>);
}

impl VisibilityTarget for SysinfoView {
    fn set_widget_visible(&mut self, visible: bool, cx: &mut gpui::Context<Self>) {
        self.set_visible(visible, cx);
    }
}

impl VisibilityTarget for ProcessesView {
    fn set_widget_visible(&mut self, visible: bool, cx: &mut gpui::Context<Self>) {
        self.set_visible(visible, cx);
    }
}

/// A mounted widget block.
pub struct WidgetBlock<V: 'static> {
    spec: BlockSpec,
    view: Entity<V>,
    kind: &'static str,
    title: &'static str,
}

impl<V: Focusable + gpui::Render + VisibilityTarget + 'static> BlockView for WidgetBlock<V> {
    fn kind(&self) -> &'static str {
        self.kind
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }
    fn header(&self, _: &App) -> BlockHeader {
        BlockHeader {
            title: self.title.into(),
            ..Default::default()
        }
    }
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        match cmd {
            BlockCommand::Focus => {
                let h = self.view.read(cx).focus_handle(cx);
                window.focus(&h);
                Ok(())
            }
            _ => Err(HostError::Unsupported),
        }
    }
    fn set_visible(&self, visible: bool, cx: &mut App) {
        self.view.update(cx, |v, cx| v.set_widget_visible(visible, cx));
    }
    fn spec(&self, _: &App) -> BlockSpec {
        self.spec.clone()
    }
}
