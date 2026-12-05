//! `zenterm-side-widgets` — optional, lightweight side widgets for the widget rail.
//!
//! * [`SysinfoFactory`] (kind `sysinfo`): CPU and RAM with one-minute sparklines, sampled
//!   once per second through the [`sysinfo`] crate; numbers use `tabular-nums`.
//! * [`ProcessesFactory`] (kind `processes`): a virtualized process table. Signals need an
//!   explicit confirmation and are refused if the pid was recycled in the meantime
//!   (identity = pid + start time, see [`processes::SignalFlow`]).
#![forbid(unsafe_code)]

pub mod processes;
pub mod sampler;
pub mod style;
pub mod views;

pub use processes::{ProcRow, ProcessProbe, Sig, SignalError, SignalFlow};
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

/// Factory for the `sysinfo` widget.
#[derive(Clone, Debug, Default)]
pub struct SysinfoFactory;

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
        let source: views::SharedSource = Arc::new(Mutex::new(Box::<sampler::SysinfoSource>::default()));
        let view = cx.new(|cx| {
            SysinfoView::new(
                style,
                source,
                SysHistory::default(),
                Some(SYSINFO_INTERVAL),
                window,
                cx,
            )
        });
        Ok(Box::new(WidgetBlock {
            spec,
            view,
            kind: view_kind::SYSINFO,
            title: "System",
        }))
    }
}

/// Factory for the `processes` widget.
#[derive(Clone, Debug, Default)]
pub struct ProcessesFactory;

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
        let probe: views::SharedProbe = Arc::new(Mutex::new(Box::<processes::SysinfoProbe>::default()));
        let view = cx.new(|cx| ProcessesView::new(style, probe, Some(PROCESSES_INTERVAL), window, cx));
        Ok(Box::new(WidgetBlock {
            spec,
            view,
            kind: view_kind::PROCESSES,
            title: "Processes",
        }))
    }
}

/// A mounted widget block.
pub struct WidgetBlock<V: 'static> {
    spec: BlockSpec,
    view: Entity<V>,
    kind: &'static str,
    title: &'static str,
}

impl<V: Focusable + gpui::Render + 'static> BlockView for WidgetBlock<V> {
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
    fn spec(&self, _: &App) -> BlockSpec {
        self.spec.clone()
    }
}
