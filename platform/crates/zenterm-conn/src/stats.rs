//! Agentless, throttled (`>= 2s`) read-only Remote SSH Telemetry Probe (`V15` §3.1 & §3.4).
//!
//! Reads `/proc/stat`, `/proc/meminfo`, `/proc/net/dev`, `/proc/loadavg`, `df -Pk /`, and
//! `ps` over a single read-only SSH `exec` without installing any binary on the target host.
use crate::error::ConnError;
use crate::session::SshConnection;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Minimum polling interval between remote probes (`V15` §3.1).
pub const MIN_TELEMETRY_INTERVAL: Duration = Duration::from_secs(2);

/// One remote process row parsed from `ps`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemoteProcess {
    pub pid: u32,
    pub user: String,
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub rss_kib: u64,
    pub command: String,
}

/// Snapshot of remote server telemetry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RemoteStatsSnapshot {
    pub cpu_pct: f32,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_total_bytes: u64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub load_avg: [f32; 3],
    pub processes: Vec<RemoteProcess>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTotals {
    pub total: u64,
    pub idle: u64,
}

/// Read-only composite shell command (zero writes, POSIX/Linux-friendly, gracefully degrades on BSD/macOS).
pub const REMOTE_TELEMETRY_CMD: &str = "printf '===STAT===\\n'; head -n 1 /proc/stat 2>/dev/null || true; \
printf '===MEM===\\n'; grep -E '^(MemTotal|MemAvailable|MemFree):' /proc/meminfo 2>/dev/null || true; \
printf '===LOAD===\\n'; cat /proc/loadavg 2>/dev/null || uptime 2>/dev/null || true; \
printf '===NET===\\n'; cat /proc/net/dev 2>/dev/null || true; \
printf '===DISK===\\n'; df -Pk / 2>/dev/null | tail -n 1 || true; \
printf '===PS===\\n'; ps -eo pid=,user=,%cpu=,%mem=,rss=,args= 2>/dev/null | head -n 64 || true";

/// Throttled telemetry probe bound to one [`SshConnection`].
pub struct RemoteTelemetryProbe {
    conn: Arc<SshConnection>,
    state: Mutex<ProbeState>,
}

#[derive(Default)]
struct ProbeState {
    last_polled: Option<Instant>,
    prev_cpu: Option<CpuTotals>,
    cached: Option<RemoteStatsSnapshot>,
}

impl RemoteTelemetryProbe {
    pub fn new(conn: Arc<SshConnection>) -> Self {
        Self {
            conn,
            state: Mutex::new(ProbeState::default()),
        }
    }

    /// Poll remote server stats, returning cached data if called faster than [`MIN_TELEMETRY_INTERVAL`].
    pub async fn poll(&self) -> Result<RemoteStatsSnapshot, ConnError> {
        let prev_cpu = {
            let st = self.state.lock();
            if let (Some(ts), Some(cached)) = (st.last_polled, &st.cached)
                && ts.elapsed() < MIN_TELEMETRY_INTERVAL
            {
                return Ok(cached.clone());
            }
            st.prev_cpu
        };

        let out = self.conn.exec(REMOTE_TELEMETRY_CMD).await?;
        let text = String::from_utf8_lossy(&out.stdout);
        let (snap, new_cpu) = parse_telemetry_output(&text, prev_cpu);

        let mut st = self.state.lock();
        st.last_polled = Some(Instant::now());
        st.prev_cpu = new_cpu.or(st.prev_cpu);
        st.cached = Some(snap.clone());
        Ok(snap)
    }
}

fn section<'a>(text: &'a str, name: &str) -> &'a str {
    let marker = format!("==={name}===\n");
    let Some(start) = text.find(&marker) else {
        return "";
    };
    let rest = &text[start + marker.len()..];
    match rest.find("\n===") {
        Some(end) => &rest[..end],
        None => rest,
    }
}

fn parse_cpu_line(line: &str) -> Option<CpuTotals> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "cpu" {
        return None;
    }
    let nums: Vec<u64> = parts.filter_map(|p| p.parse::<u64>().ok()).collect();
    if nums.len() < 4 {
        return None;
    }
    let total: u64 = nums.iter().sum();
    let idle = nums[3].saturating_add(nums.get(4).copied().unwrap_or(0));
    Some(CpuTotals { total, idle })
}

/// Pure parser for [`REMOTE_TELEMETRY_CMD`] stdout (testable without SSH).
pub fn parse_telemetry_output(
    text: &str,
    prev_cpu: Option<CpuTotals>,
) -> (RemoteStatsSnapshot, Option<CpuTotals>) {
    let mut snap = RemoteStatsSnapshot::default();

    // CPU
    let cur_cpu = section(text, "STAT").lines().next().and_then(parse_cpu_line);
    if let (Some(prev), Some(cur)) = (prev_cpu, cur_cpu) {
        let dt = cur.total.saturating_sub(prev.total);
        let di = cur.idle.saturating_sub(prev.idle);
        if dt > 0 {
            snap.cpu_pct = ((dt.saturating_sub(di)) as f32 / dt as f32) * 100.0;
        }
    }

    // Memory (`/proc/meminfo` values are in KiB)
    let mut mem_total_kib = 0u64;
    let mut mem_avail_kib = None;
    let mut mem_free_kib = 0u64;
    for line in section(text, "MEM").lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let val = parts.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        match key {
            "MemTotal:" => mem_total_kib = val,
            "MemAvailable:" => mem_avail_kib = Some(val),
            "MemFree:" => mem_free_kib = val,
            _ => {}
        }
    }
    let avail = mem_avail_kib.unwrap_or(mem_free_kib);
    snap.mem_total_bytes = mem_total_kib.saturating_mul(1024);
    snap.mem_used_bytes = mem_total_kib.saturating_sub(avail).saturating_mul(1024);

    // Load average
    let load_line = section(text, "LOAD").lines().next().unwrap_or("");
    let load_nums: Vec<f32> = load_line
        .split_whitespace()
        .take(3)
        .filter_map(|s| s.trim_end_matches(',').parse::<f32>().ok())
        .collect();
    if load_nums.len() == 3 {
        snap.load_avg = [load_nums[0], load_nums[1], load_nums[2]];
    }

    // Network (`/proc/net/dev` skipping `lo:`)
    for line in section(text, "NET").lines() {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        if iface.trim() == "lo" {
            continue;
        }
        let nums: Vec<u64> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
        if nums.len() >= 9 {
            snap.net_rx_bytes = snap.net_rx_bytes.saturating_add(nums[0]);
            snap.net_tx_bytes = snap.net_tx_bytes.saturating_add(nums[8]);
        }
    }

    // Disk (`df -Pk /`: fs 1024-blocks used available capacity mount)
    if let Some(line) = section(text, "DISK").lines().next() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4
            && let (Ok(total_k), Ok(used_k)) = (cols[1].parse::<u64>(), cols[2].parse::<u64>())
        {
            snap.disk_total_bytes = total_k.saturating_mul(1024);
            snap.disk_used_bytes = used_k.saturating_mul(1024);
        }
    }

    // Processes (`ps -eo pid=,user=,%cpu=,%mem=,rss=,args=`)
    for line in section(text, "PS").lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut iter = trimmed.splitn(6, char::is_whitespace);
        let (Some(pid_s), Some(user), Some(cpu_s), Some(mem_s), Some(rss_s), Some(cmd)) = (
            iter.next(),
            iter.next().map(str::trim_start),
            iter.next().map(str::trim_start),
            iter.next().map(str::trim_start),
            iter.next().map(str::trim_start),
            iter.next().map(str::trim_start),
        ) else {
            continue;
        };
        // Handle consecutive whitespace cleanly by re-tokenizing the first 5 columns
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        if fields.len() < 6 {
            continue;
        }
        let _ = (pid_s, user, cpu_s, mem_s, rss_s, cmd);
        let Ok(pid) = fields[0].parse::<u32>() else {
            continue;
        };
        let user = fields[1].to_owned();
        let cpu_pct = fields[2].parse::<f32>().unwrap_or(0.0);
        let mem_pct = fields[3].parse::<f32>().unwrap_or(0.0);
        let rss_kib = fields[4].parse::<u64>().unwrap_or(0);
        let command = fields[5..].join(" ");
        snap.processes.push(RemoteProcess {
            pid,
            user,
            cpu_pct,
            mem_pct,
            rss_kib,
            command,
        });
    }

    (snap, cur_cpu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_telemetry_snapshot() {
        let sample_1 = "===STAT===\ncpu  100 0 100 800 0 0 0 0\n===MEM===\nMemTotal:       16384000 kB\nMemAvailable:    4096000 kB\n===LOAD===\n0.42 0.35 0.28 1/300 1234\n===NET===\n  lo: 999 0 0 0 0 0 0 0 999 0 0 0 0 0 0 0\neth0: 1000 0 0 0 0 0 0 0 2000 0 0 0 0 0 0 0\n===DISK===\n/dev/nvme0n1p1 100000 40000 60000 40% /\n===PS===\n  123 root  12.5  1.2  4096 /usr/sbin/sshd -D\n";
        let (_, cpu1) = parse_telemetry_output(sample_1, None);
        let sample_2 = sample_1.replace("cpu  100 0 100 800", "cpu  150 0 150 900");
        let (snap, _) = parse_telemetry_output(&sample_2, cpu1);
        assert!((snap.cpu_pct - 50.0).abs() < 0.1, "got {}", snap.cpu_pct);
        assert_eq!(snap.mem_total_bytes, 16_384_000 * 1024);
        assert_eq!(snap.mem_used_bytes, 12_288_000 * 1024);
        assert_eq!(snap.net_rx_bytes, 1000);
        assert_eq!(snap.net_tx_bytes, 2000);
        assert_eq!(snap.disk_used_bytes, 40_000 * 1024);
        assert_eq!(snap.processes.len(), 1);
        assert_eq!(snap.processes[0].pid, 123);
        assert_eq!(snap.processes[0].command, "/usr/sbin/sshd -D");
    }
}
