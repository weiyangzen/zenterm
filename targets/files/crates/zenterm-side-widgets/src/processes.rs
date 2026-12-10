//! Process list + signal sending with explicit confirmation and a pid-reuse check.
//!
//! Sending a signal is a two-step flow: [`SignalFlow::request`] only records what the user
//! asked for (pid, name, **process start time**); nothing is sent until
//! [`SignalFlow::confirm`]. On confirm the process is looked up again and the signal is
//! refused if the pid now belongs to a different process (start time changed) or is gone —
//! a recycled pid is never signalled.
use std::fmt;

/// Signals offered by the widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sig {
    Term,
    Kill,
    Interrupt,
    Hangup,
    Stop,
    Continue,
}

impl Sig {
    /// Conventional name (`SIGTERM`).
    pub fn name(self) -> &'static str {
        match self {
            Sig::Term => "SIGTERM",
            Sig::Kill => "SIGKILL",
            Sig::Interrupt => "SIGINT",
            Sig::Hangup => "SIGHUP",
            Sig::Stop => "SIGSTOP",
            Sig::Continue => "SIGCONT",
        }
    }
    /// Destructive signals get the coral confirm button.
    pub fn destructive(self) -> bool {
        matches!(self, Sig::Term | Sig::Kill | Sig::Interrupt | Sig::Hangup)
    }
    /// Whether this operating system's `sysinfo` backend supports delivering this signal.
    pub fn is_supported(self) -> bool {
        sysinfo::SUPPORTED_SIGNALS.contains(&self.to_sysinfo())
    }
    fn to_sysinfo(self) -> sysinfo::Signal {
        match self {
            Sig::Term => sysinfo::Signal::Term,
            Sig::Kill => sysinfo::Signal::Kill,
            Sig::Interrupt => sysinfo::Signal::Interrupt,
            Sig::Hangup => sysinfo::Signal::Hangup,
            Sig::Stop => sysinfo::Signal::Stop,
            Sig::Continue => sysinfo::Signal::Continue,
        }
    }
}

/// One row of the process table.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcRow {
    pub pid: u32,
    pub name: String,
    /// CPU percent (may exceed 100 on multi-core).
    pub cpu: f32,
    /// Resident memory, bytes.
    pub mem: u64,
    /// Start time, seconds since the Unix epoch (identity together with `pid`).
    pub start_time: u64,
}

/// Why a signal was not sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignalError {
    /// Nothing was requested (or it was cancelled).
    NothingPending,
    /// The pid now belongs to another process.
    PidReused { pid: u32 },
    /// The process exited.
    Gone { pid: u32 },
    /// Refused: init, kernel or this app itself.
    Protected { pid: u32 },
    /// The signal is not supported on this operating system.
    Unsupported { signal: &'static str },
    /// The OS refused (e.g. insufficient permissions).
    Failed { pid: u32 },
}

impl fmt::Display for SignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignalError::NothingPending => f.write_str("no signal pending"),
            SignalError::PidReused { pid } => {
                write!(f, "pid {pid} now belongs to another process — not sent")
            }
            SignalError::Gone { pid } => write!(f, "process {pid} already exited"),
            SignalError::Protected { pid } => write!(f, "refusing to signal protected process {pid}"),
            SignalError::Unsupported { signal } => {
                write!(f, "signal {signal} is not supported on this platform")
            }
            SignalError::Failed { pid } => write!(f, "the system refused to signal {pid}"),
        }
    }
}

/// Process access (real system or fixture).
pub trait ProcessProbe: Send {
    /// Current processes.
    fn list(&mut self) -> Vec<ProcRow>;
    /// Start time of `pid` right now (`None` if no such process).
    fn start_time(&mut self, pid: u32) -> Option<u64>;
    /// Deliver `sig` to `pid`. `Ok(false)` when the OS refused.
    fn send(&mut self, pid: u32, sig: Sig) -> Result<bool, SignalError>;
}

/// [`sysinfo`]-backed probe.
pub struct SysinfoProbe {
    sys: sysinfo::System,
}

impl Default for SysinfoProbe {
    fn default() -> Self {
        Self {
            sys: sysinfo::System::new(),
        }
    }
}

impl ProcessProbe for SysinfoProbe {
    fn list(&mut self) -> Vec<ProcRow> {
        self.sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        self.sys
            .processes()
            .iter()
            .map(|(pid, p)| ProcRow {
                pid: pid.as_u32(),
                name: p.name().to_string_lossy().into_owned(),
                cpu: p.cpu_usage(),
                mem: p.memory(),
                start_time: p.start_time(),
            })
            .collect()
    }

    fn start_time(&mut self, pid: u32) -> Option<u64> {
        let p = sysinfo::Pid::from_u32(pid);
        self.sys
            .refresh_processes(sysinfo::ProcessesToUpdate::Some(&[p]), true);
        self.sys.process(p).map(sysinfo::Process::start_time)
    }

    fn send(&mut self, pid: u32, sig: Sig) -> Result<bool, SignalError> {
        let p = sysinfo::Pid::from_u32(pid);
        match self.sys.process(p) {
            Some(proc_) => match proc_.kill_with(sig.to_sysinfo()) {
                Some(ok) => Ok(ok),
                None => Err(SignalError::Unsupported { signal: sig.name() }),
            },
            None => Err(SignalError::Gone { pid }),
        }
    }
}

/// A signal awaiting confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSignal {
    pub pid: u32,
    pub name: String,
    pub start_time: u64,
    pub sig: Sig,
}

impl PendingSignal {
    /// Confirmation prompt.
    pub fn prompt(&self) -> String {
        format!("Send {} to “{}” (pid {})?", self.sig.name(), self.name, self.pid)
    }
}

/// Request → confirm → send.
#[derive(Debug, Default)]
pub struct SignalFlow {
    pending: Option<PendingSignal>,
}

impl SignalFlow {
    /// Record a request for `row`. Never sends. Protected pids are refused up front.
    pub fn request(&mut self, row: &ProcRow, sig: Sig) -> Result<&PendingSignal, SignalError> {
        if row.pid <= 1 || (cfg!(windows) && row.pid == 4) || row.pid == std::process::id() {
            return Err(SignalError::Protected { pid: row.pid });
        }
        Ok(self.pending.insert(PendingSignal {
            pid: row.pid,
            name: row.name.clone(),
            start_time: row.start_time,
            sig,
        }))
    }

    /// The request awaiting confirmation.
    pub fn pending(&self) -> Option<&PendingSignal> {
        self.pending.as_ref()
    }

    /// Drop the request.
    pub fn cancel(&mut self) {
        self.pending = None;
    }

    /// The user confirmed: re-verify identity (pid + start time) and send.
    pub fn confirm(&mut self, probe: &mut dyn ProcessProbe) -> Result<PendingSignal, SignalError> {
        let p = self.pending.take().ok_or(SignalError::NothingPending)?;
        match probe.start_time(p.pid) {
            None => Err(SignalError::Gone { pid: p.pid }),
            Some(t) if t != p.start_time => Err(SignalError::PidReused { pid: p.pid }),
            Some(_) => match probe.send(p.pid, p.sig)? {
                true => Ok(p),
                false => Err(SignalError::Failed { pid: p.pid }),
            },
        }
    }
}

/// Sort rows by CPU (desc), then memory (desc), then pid.
pub fn sort_rows(rows: &mut [ProcRow]) {
    rows.sort_by(|a, b| {
        b.cpu
            .total_cmp(&a.cpu)
            .then(b.mem.cmp(&a.mem))
            .then(a.pid.cmp(&b.pid))
    });
}

/// In-memory probe for tests and demos.
#[derive(Debug, Default)]
pub struct FixtureProbe {
    pub rows: Vec<ProcRow>,
    /// Signals delivered so far.
    pub sent: Vec<(u32, Sig)>,
}

impl ProcessProbe for FixtureProbe {
    fn list(&mut self) -> Vec<ProcRow> {
        self.rows.clone()
    }
    fn start_time(&mut self, pid: u32) -> Option<u64> {
        self.rows.iter().find(|r| r.pid == pid).map(|r| r.start_time)
    }
    fn send(&mut self, pid: u32, sig: Sig) -> Result<bool, SignalError> {
        self.sent.push((pid, sig));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pid: u32, name: &str, start: u64) -> ProcRow {
        ProcRow {
            pid,
            name: name.into(),
            cpu: 1.0,
            mem: 10,
            start_time: start,
        }
    }

    #[test]
    fn signal_requires_confirm() {
        let mut probe = FixtureProbe {
            rows: vec![row(4242, "cargo", 1_000)],
            sent: vec![],
        };
        let mut flow = SignalFlow::default();
        let r = probe.list()[0].clone();
        let pending = flow.request(&r, Sig::Term).unwrap().clone();
        assert_eq!(pending.prompt(), "Send SIGTERM to “cargo” (pid 4242)?");
        assert!(probe.sent.is_empty(), "request alone must never send");
        flow.cancel();
        assert_eq!(flow.confirm(&mut probe), Err(SignalError::NothingPending));
        assert!(probe.sent.is_empty(), "cancelled request sends nothing");
        flow.request(&r, Sig::Kill).unwrap();
        assert_eq!(flow.confirm(&mut probe).map(|p| p.sig), Ok(Sig::Kill));
        assert_eq!(probe.sent, vec![(4242, Sig::Kill)]);
        assert!(flow.pending().is_none(), "confirmation is single-use");
        assert_eq!(flow.confirm(&mut probe), Err(SignalError::NothingPending));
        assert_eq!(probe.sent.len(), 1);
        // init and ourselves are protected.
        assert!(matches!(
            flow.request(&row(1, "launchd", 0), Sig::Kill),
            Err(SignalError::Protected { .. })
        ));
        let me = row(std::process::id(), "zenterm", 0);
        assert!(flow.request(&me, Sig::Term).is_err());
        #[cfg(windows)]
        assert_eq!(
            flow.request(&row(4, "System", 0), Sig::Kill),
            Err(SignalError::Protected { pid: 4 })
        );
        assert!(
            SignalError::Unsupported { signal: "SIGTERM" }
                .to_string()
                .contains("SIGTERM")
        );
    }

    #[test]
    fn pid_reuse_check() {
        let mut probe = FixtureProbe {
            rows: vec![row(777, "node", 1_000)],
            sent: vec![],
        };
        let mut flow = SignalFlow::default();
        flow.request(&probe.list()[0], Sig::Term).unwrap();
        // The process exits and the pid is recycled by an unrelated process.
        probe.rows = vec![row(777, "sshd", 2_000)];
        assert_eq!(flow.confirm(&mut probe), Err(SignalError::PidReused { pid: 777 }));
        assert!(probe.sent.is_empty(), "a recycled pid is never signalled");
        // Gone entirely.
        flow.request(&row(778, "x", 5), Sig::Term).unwrap();
        assert_eq!(flow.confirm(&mut probe), Err(SignalError::Gone { pid: 778 }));
        assert!(probe.sent.is_empty());
        assert!(
            SignalError::PidReused { pid: 777 }
                .to_string()
                .contains("not sent")
        );
    }

    #[test]
    fn sysinfo_probe_sees_this_process() {
        let mut p = SysinfoProbe::default();
        let me = std::process::id();
        assert!(p.list().iter().any(|r| r.pid == me));
        assert!(p.start_time(me).is_some());
        let mut rows = vec![
            row(3, "a", 0),
            ProcRow {
                cpu: 9.0,
                ..row(2, "b", 0)
            },
        ];
        sort_rows(&mut rows);
        assert_eq!(rows[0].pid, 2);
    }
}
