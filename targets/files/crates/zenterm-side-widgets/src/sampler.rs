//! CPU / RAM sampling into fixed-size ring buffers (sparkline history).
use std::collections::VecDeque;

/// Samples kept per series (one per second → one minute of history).
pub const HISTORY: usize = 60;

/// A bounded series of percentages (`0..=100`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    values: VecDeque<f32>,
}

impl Series {
    /// Append a sample (clamped to `0..=100`), dropping the oldest beyond [`HISTORY`].
    pub fn push(&mut self, v: f32) {
        if self.values.len() == HISTORY {
            self.values.pop_front();
        }
        self.values
            .push_back(if v.is_finite() { v.clamp(0.0, 100.0) } else { 0.0 });
    }
    /// Oldest → newest.
    pub fn values(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.values.iter().copied()
    }
    /// Newest sample.
    pub fn last(&self) -> Option<f32> {
        self.values.back().copied()
    }
    /// Highest sample in the window.
    pub fn peak(&self) -> f32 {
        self.values.iter().copied().fold(0.0, f32::max)
    }
    pub fn len(&self) -> usize {
        self.values.len()
    }
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// One reading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SysReading {
    /// Global CPU usage, percent.
    pub cpu: f32,
    /// Used memory, bytes.
    pub mem_used: u64,
    /// Total memory, bytes.
    pub mem_total: u64,
    /// Logical CPUs.
    pub cores: usize,
    /// Optional 1/5/15m load average (populated on remote SSH hosts).
    pub load_avg: Option<(f32, f32, f32)>,
    /// Optional root filesystem usage percentage (`0..=100`).
    pub disk_used_pct: Option<f32>,
    /// Optional cumulative RX network bytes.
    pub net_rx_bytes: Option<u64>,
    /// Optional cumulative TX network bytes.
    pub net_tx_bytes: Option<u64>,
}

impl SysReading {
    /// Memory usage in percent.
    pub fn mem_percent(&self) -> f32 {
        if self.mem_total == 0 {
            0.0
        } else {
            (self.mem_used as f64 / self.mem_total as f64 * 100.0) as f32
        }
    }
}

/// Where readings come from (real system or fixture).
pub trait SysSource: Send {
    fn read(&mut self) -> SysReading;
}

/// [`sysinfo`]-backed source. CPU usage needs two refreshes; the first reading is 0.
pub struct SysinfoSource {
    sys: sysinfo::System,
}

impl Default for SysinfoSource {
    fn default() -> Self {
        Self {
            sys: sysinfo::System::new(),
        }
    }
}

impl SysSource for SysinfoSource {
    fn read(&mut self) -> SysReading {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        SysReading {
            cpu: self.sys.global_cpu_usage(),
            mem_used: self.sys.used_memory(),
            mem_total: self.sys.total_memory(),
            cores: self.sys.cpus().len(),
            ..SysReading::default()
        }
    }
}

/// CPU and RAM history plus the latest reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SysHistory {
    pub cpu: Series,
    pub mem: Series,
    pub last: SysReading,
}

impl SysHistory {
    /// Record one reading.
    pub fn record(&mut self, r: SysReading) {
        self.cpu.push(r.cpu);
        self.mem.push(r.mem_percent());
        self.last = r;
    }
}

/// `12.4 GB` style memory size (1024-based).
pub fn gib(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_is_bounded_and_clamped() {
        let mut s = Series::default();
        for i in 0..100 {
            s.push(i as f32 * 2.0);
        }
        assert_eq!(s.len(), HISTORY);
        assert_eq!(s.last(), Some(100.0));
        assert_eq!(s.peak(), 100.0);
        s.push(f32::NAN);
        assert_eq!(s.last(), Some(0.0));
        let mut h = SysHistory::default();
        h.record(SysReading {
            cpu: 30.0,
            mem_used: 1,
            mem_total: 4,
            cores: 8,
            ..SysReading::default()
        });
        assert_eq!(h.mem.last(), Some(25.0));
        assert_eq!(gib(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
    }

    #[test]
    fn sysinfo_source_reads_memory() {
        let mut s = SysinfoSource::default();
        let r = s.read();
        assert!(r.mem_total > 0 && r.mem_used <= r.mem_total && r.cores > 0);
    }
}
