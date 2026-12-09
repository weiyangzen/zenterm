//! Remote SSH live server stats & process monitor adapters (`V15` §3.4, `FIL-006`).
//!
//! Subscribes to `HotCwdBus`: when the focused terminal is `ConnectionRef::Ssh`,
//! switches seamlessly to `zenterm_conn::RemoteTelemetryProbe` (read-only, agentless);
//! when local (or no remote probe is registered), falls back transparently to `sysinfo`.
use crate::processes::{ProcRow, ProcessProbe, Sig, SignalError, SysinfoProbe};
use crate::sampler::{SysReading, SysSource, SysinfoSource};
use std::sync::Arc;
use zenterm_conn::RemoteTelemetryProbe;
use zenterm_cwd::HotCwdBus;
use zenterm_view_api::ConnectionRef;

/// Resolves an active [`RemoteTelemetryProbe`] for a connected SSH host.
pub type RemoteProbeLookup = Arc<dyn Fn(&ConnectionRef) -> Option<Arc<RemoteTelemetryProbe>> + Send + Sync>;

/// Local + Remote SSH hybrid [`SysSource`] following `HotCwdBus`.
pub struct HybridSysSource {
    local: SysinfoSource,
    bus: Arc<HotCwdBus>,
    lookup: RemoteProbeLookup,
    rt: tokio::runtime::Handle,
    last_label: String,
}

impl HybridSysSource {
    pub fn new(bus: Arc<HotCwdBus>, lookup: RemoteProbeLookup, rt: tokio::runtime::Handle) -> Self {
        Self {
            local: SysinfoSource::default(),
            bus,
            lookup,
            rt,
            last_label: "local".into(),
        }
    }

    pub fn active_label(&self) -> &str {
        &self.last_label
    }
}

impl SysSource for HybridSysSource {
    fn read(&mut self) -> SysReading {
        let conn = self.bus.resolve().connection;
        self.last_label = conn.short_label();
        if matches!(conn, ConnectionRef::Ssh { .. })
            && let Some(probe) = (self.lookup)(&conn)
            && let Ok(snap) = self.rt.block_on(probe.poll())
        {
            let disk_used_pct = if snap.disk_total_bytes > 0 {
                Some((snap.disk_used_bytes as f64 / snap.disk_total_bytes as f64 * 100.0) as f32)
            } else {
                None
            };
            return SysReading {
                cpu: snap.cpu_pct,
                mem_used: snap.mem_used_bytes,
                mem_total: snap.mem_total_bytes,
                cores: 1,
                load_avg: Some((snap.load_avg[0], snap.load_avg[1], snap.load_avg[2])),
                disk_used_pct,
                net_rx_bytes: Some(snap.net_rx_bytes),
                net_tx_bytes: Some(snap.net_tx_bytes),
            };
        }
        self.local.read()
    }
}

/// Local + Remote SSH hybrid [`ProcessProbe`] following `HotCwdBus`.
/// Remote process signaling is read-only (fail-closed `SignalError::Failed`) unless explicit remote kill is configured.
pub struct HybridProcessProbe {
    local: SysinfoProbe,
    bus: Arc<HotCwdBus>,
    lookup: RemoteProbeLookup,
    rt: tokio::runtime::Handle,
    last_label: String,
}

impl HybridProcessProbe {
    pub fn new(bus: Arc<HotCwdBus>, lookup: RemoteProbeLookup, rt: tokio::runtime::Handle) -> Self {
        Self {
            local: SysinfoProbe::default(),
            bus,
            lookup,
            rt,
            last_label: "local".into(),
        }
    }

    pub fn active_label(&self) -> &str {
        &self.last_label
    }
}

impl ProcessProbe for HybridProcessProbe {
    fn list(&mut self) -> Vec<ProcRow> {
        let conn = self.bus.resolve().connection;
        self.last_label = conn.short_label();
        if matches!(conn, ConnectionRef::Ssh { .. })
            && let Some(probe) = (self.lookup)(&conn)
            && let Ok(snap) = self.rt.block_on(probe.poll())
        {
            return snap
                .processes
                .into_iter()
                .map(|p| ProcRow {
                    pid: p.pid,
                    name: p.command,
                    cpu: p.cpu_pct,
                    mem: p.rss_kib.saturating_mul(1024),
                    start_time: 0,
                })
                .collect();
        }
        self.local.list()
    }

    fn start_time(&mut self, pid: u32) -> Option<u64> {
        let conn = self.bus.resolve().connection;
        if matches!(conn, ConnectionRef::Ssh { .. }) {
            return None;
        }
        self.local.start_time(pid)
    }

    fn send(&mut self, pid: u32, sig: Sig) -> Result<bool, SignalError> {
        let conn = self.bus.resolve().connection;
        if matches!(conn, ConnectionRef::Ssh { .. }) {
            return Err(SignalError::Failed { pid });
        }
        self.local.send(pid, sig)
    }
}
