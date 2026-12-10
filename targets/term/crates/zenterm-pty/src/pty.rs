//! [`Pty`]: one child process on one pseudo-terminal.

use crate::env::{base_env_overrides, scrubbed_env_vars};
use crate::procinfo::process_name;
use crate::{PtySize, SpawnSpec};
#[cfg(unix)]
use nix::errno::Errno;
#[cfg(unix)]
use nix::sys::signal::{Signal, kill, killpg};
#[cfg(unix)]
use nix::unistd::Pid;
use portable_pty::{Child, CommandBuilder, MasterPty, native_pty_system};
use std::io::{self, Read, Write};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// How long [`Pty::kill`] waits after `SIGHUP` before escalating to `SIGKILL`.
#[cfg(unix)]
const KILL_GRACE: Duration = Duration::from_millis(250);
/// How long [`Pty::kill`] waits for the reap after `SIGKILL` before handing
/// the child to a background reaper.
const KILL_WAIT: Duration = Duration::from_secs(2);
/// How long a dropped [`Pty`] gives its child to exit before `SIGKILL`.
const DROP_GRACE: Duration = Duration::from_secs(1);
const POLL: Duration = Duration::from_millis(10);

type BoxedChild = Box<dyn Child + Send + Sync>;

/// A child process running on its own pseudo-terminal.
///
/// The child is a session leader whose controlling terminal is the PTY slave,
/// so job control, `SIGWINCH` on [`resize`](Pty::resize) and `SIGHUP` on close
/// behave exactly as in any other terminal emulator. Dropping a `Pty` hangs up
/// the terminal and reaps the child in the background.
pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    /// `None` once moved into an [`ExitWatcher`].
    child: Option<BoxedChild>,
    /// Exit code, filled by whoever observes the exit first.
    status: Arc<OnceLock<i32>>,
    reader: Option<Box<dyn Read + Send>>,
    writer: Option<Box<dyn Write + Send>>,
    pid: u32,
    #[cfg(windows)]
    job: Option<win::WinJob>,
}

impl std::fmt::Debug for Pty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pty")
            .field("pid", &self.pid)
            .field("status", &self.status.get())
            .finish()
    }
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<Pty>();
    assert_send::<ExitWatcher>();
};

impl Pty {
    /// Opens a PTY of `spec.size` and starts `spec.program` on it.
    ///
    /// The inherited environment is scrubbed of outer-terminal markers (see
    /// [`scrubbed_env_vars`]), terminal identification is added
    /// (`TERM=xterm-256color`, `TERM_PROGRAM=zenterm`, …), the names in
    /// `spec.env_remove` are removed and `spec.env` is applied last, in order.
    ///
    /// # Errors
    /// `NotFound` if `spec.cwd` is not a directory, `InvalidInput` for malformed
    /// environment entries, or the OS error from opening the PTY / spawning.
    pub fn spawn(spec: &SpawnSpec) -> io::Result<Pty> {
        spec.validate()?;

        let pair = native_pty_system().openpty(spec.size.into()).map_err(to_io)?;
        let mut cmd = CommandBuilder::new(&spec.program);
        cmd.args(&spec.args);
        cmd.cwd(&spec.cwd);
        for key in scrubbed_env_vars() {
            cmd.env_remove(key);
        }
        for (k, v) in base_env_overrides(|k| std::env::var(k).ok()) {
            cmd.env(k, v);
        }
        for key in &spec.env_remove {
            cmd.env_remove(key);
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }

        let child = pair.slave.spawn_command(cmd).map_err(to_io)?;
        // Close our copy of the slave so reads hit EOF once the child side closes.
        drop(pair.slave);
        let pid = child.process_id().unwrap_or(0);
        #[cfg(windows)]
        let job = win::WinJob::for_pid(pid);
        let reader = pair.master.try_clone_reader().map_err(to_io)?;
        let writer = pair.master.take_writer().map_err(to_io)?;
        tracing::debug!(pid, program = %spec.program, "pty spawned");
        Ok(Pty {
            master: pair.master,
            child: Some(child),
            status: Arc::new(OnceLock::new()),
            reader: Some(reader),
            writer: Some(writer),
            pid,
            #[cfg(windows)]
            job,
        })
    }

    /// Takes the master-side reader (child output). Returns `None` after the
    /// first call. Reads return `Ok(0)` once the terminal is hung up.
    pub fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.reader.take()
    }

    /// Takes the master-side writer (child input). Returns `None` after the
    /// first call. Dropping the writer sends EOF to the child.
    pub fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.writer.take()
    }

    /// Resizes the terminal (`TIOCSWINSZ`); the child receives `SIGWINCH`.
    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        self.master.resize(size.into()).map_err(to_io)
    }

    /// Process id of the child (the session leader).
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Process-group id of the terminal's foreground job (`tcgetpgrp` on the
    /// master). Equals the pid of the job's group leader.
    pub fn foreground_pid(&self) -> Option<u32> {
        #[cfg(unix)]
        {
            self.master
                .process_group_leader()
                .and_then(|p| u32::try_from(p).ok())
                .filter(|&p| p > 0)
        }
        #[cfg(not(unix))]
        {
            (self.pid > 0 && process_alive(self.pid)).then_some(self.pid)
        }
    }

    /// Command name of the foreground job (e.g. `"vim"`, `"claude"`, `"zsh"`).
    pub fn foreground_name(&self) -> Option<String> {
        self.foreground_pid().and_then(process_name)
    }

    /// Non-blocking exit check. `Some(code)` once the child has exited; a
    /// child killed by signal `N` reports `128 + N`, as shells do.
    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        if let Some(code) = self.status.get() {
            return Ok(Some(*code));
        }
        let Some(child) = self.child.as_mut() else {
            return Ok(None); // an ExitWatcher owns the child and will record the code
        };
        Ok(child
            .try_wait()?
            .map(|st| *self.status.get_or_init(|| exit_code(&st))))
    }

    /// Blocks until the child exits and returns its exit code (`128 + N` when
    /// killed by signal `N`). If an [`ExitWatcher`] owns the child, waits for it
    /// to record the code. A child stuck writing output nobody reads never
    /// exits: take and drain the reader first.
    pub fn wait(&mut self) -> io::Result<i32> {
        if let Some(child) = self.child.as_mut() {
            if let Some(code) = self.status.get() {
                return Ok(*code);
            }
            let st = child.wait()?;
            return Ok(*self.status.get_or_init(|| exit_code(&st)));
        }
        loop {
            if let Some(code) = self.status.get() {
                return Ok(*code);
            }
            std::thread::sleep(POLL);
        }
    }

    /// Moves the child handle into an [`ExitWatcher`] so a dedicated thread can
    /// block on the exit while this `Pty` stays usable (resize, kill,
    /// [`try_wait`](Pty::try_wait)). Returns `None` after the first call.
    pub fn take_exit_watcher(&mut self) -> Option<ExitWatcher> {
        self.child.take().map(|child| ExitWatcher {
            child: Some(child),
            status: Arc::clone(&self.status),
        })
    }

    /// Terminates the child: `SIGHUP` (the "terminal closed" signal) to the
    /// session leader and the foreground job, then `SIGKILL` to the session's
    /// process group if it is still alive after a short grace period.
    /// Succeeds if the child has already exited.
    ///
    /// An exiting process blocks in the kernel until its pending terminal
    /// output has been consumed, so if the reader was never taken it is
    /// drained (and discarded) from here on and
    /// [`take_reader`](Pty::take_reader) returns `None` afterwards. `kill`
    /// never blocks much longer than [`KILL_GRACE`] + [`KILL_WAIT`]: a child
    /// that still has not been reaped by then (e.g. its output is stuck in a
    /// taken reader nobody consumes) is handed to a background reaper, and its
    /// code is reported later through [`try_wait`](Pty::try_wait).
    pub fn kill(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_some() || self.pid == 0 {
            return Ok(());
        }
        self.drain_untaken_reader();
        #[cfg(unix)]
        {
            let leader = to_pid(self.pid);
            signal_ignoring_gone(kill(leader, Signal::SIGHUP))?;
            if let Some(fg) = self.foreground_pid().filter(|&fg| fg != self.pid) {
                signal_ignoring_gone(killpg(to_pid(fg), Signal::SIGHUP))?;
            }
            if self.wait_gone(self.pid, KILL_GRACE)? {
                return Ok(());
            }
            tracing::debug!(pid = self.pid, "child ignored SIGHUP; sending SIGKILL");
            let _ = killpg(leader, Signal::SIGKILL);
            signal_ignoring_gone(kill(leader, Signal::SIGKILL))?;
            if self.wait_gone(self.pid, KILL_WAIT)? {
                return Ok(());
            }
            tracing::warn!(
                pid = self.pid,
                "child not reaped after SIGKILL; reaping in background"
            );
            if let Some(child) = self.child.take() {
                reap_in_background(child, Arc::clone(&self.status), self.pid);
            }
            Ok(())
        }
        #[cfg(windows)]
        {
            if let Some(job) = self.job.as_ref() {
                job.terminate(1);
            }
            if let Some(child) = self.child.as_mut() {
                let _ = child.kill();
            }
            if self.wait_gone(self.pid, KILL_WAIT)? {
                return Ok(());
            }
            tracing::warn!(
                pid = self.pid,
                "child not reaped after terminate; reaping in background"
            );
            if let Some(child) = self.child.take() {
                reap_in_background(child, Arc::clone(&self.status), self.pid);
            }
            Ok(())
        }
    }

    /// Polls for up to `limit` until the child has exited (or, when an
    /// [`ExitWatcher`] owns it, disappeared). Returns whether it is gone.
    fn wait_gone(&mut self, pid: u32, limit: Duration) -> io::Result<bool> {
        let deadline = Instant::now() + limit;
        loop {
            if self.try_wait()?.is_some() || (self.child.is_none() && !process_alive(pid)) {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(POLL);
        }
    }

    /// Consumes and discards output nobody else will read, on a helper thread
    /// that ends at hang-up.
    fn drain_untaken_reader(&mut self) {
        let Some(mut reader) = self.reader.take() else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("zt-pty-drain".into())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                while matches!(reader.read(&mut buf), Ok(n) if n > 0) {}
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "could not spawn pty drain thread");
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Drop reader/writer first; the master closes when `self` finishes dropping.
        self.reader.take();
        self.writer.take();
        if self.status.get().is_some() || self.pid == 0 {
            return;
        }
        #[cfg(unix)]
        {
            let _ = kill(to_pid(self.pid), Signal::SIGHUP);
        }
        #[cfg(windows)]
        {
            if let Some(job) = self.job.take() {
                job.terminate(1);
            }
        }
        if let Some(child) = self.child.take() {
            reap_in_background(child, Arc::clone(&self.status), self.pid);
        }
    }
}

/// Owns the child handle so one thread can block in [`wait`](ExitWatcher::wait).
/// The code it observes is also reported by [`Pty::try_wait`].
pub struct ExitWatcher {
    child: Option<BoxedChild>,
    status: Arc<OnceLock<i32>>,
}

impl std::fmt::Debug for ExitWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExitWatcher")
            .field("status", &self.status.get())
            .finish()
    }
}

impl ExitWatcher {
    /// Blocks until the child exits and returns its exit code (`128 + N` when
    /// killed by signal `N`).
    pub fn wait(mut self) -> io::Result<i32> {
        let Some(mut child) = self.child.take() else {
            return Ok(self.status.get().copied().unwrap_or(-1));
        };
        let st = child.wait()?;
        Ok(*self.status.get_or_init(|| exit_code(&st)))
    }
}

impl Drop for ExitWatcher {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            if let Some(pid) = child.process_id().filter(|_| self.status.get().is_none()) {
                reap_in_background(child, Arc::clone(&self.status), pid);
            }
        }
    }
}

/// Waits for a hung-up child off-thread so it never lingers as a zombie,
/// escalating to forced termination if it outlives [`DROP_GRACE`].
#[cfg_attr(not(unix), allow(unused_variables))]
fn reap_in_background(mut child: BoxedChild, status: Arc<OnceLock<i32>>, pid: u32) {
    let spawned = std::thread::Builder::new()
        .name("zt-pty-reaper".into())
        .spawn(move || {
            let deadline = Instant::now() + DROP_GRACE;
            while Instant::now() < deadline {
                match child.try_wait() {
                    Ok(Some(st)) => {
                        let _ = status.set(exit_code(&st));
                        return;
                    }
                    Ok(None) => std::thread::sleep(POLL * 5),
                    Err(_) => return,
                }
            }
            #[cfg(unix)]
            {
                let leader = to_pid(pid);
                let _ = killpg(leader, Signal::SIGKILL);
                let _ = kill(leader, Signal::SIGKILL);
            }
            #[cfg(windows)]
            {
                let _ = child.kill();
            }
            if let Ok(st) = child.wait() {
                let _ = status.set(exit_code(&st));
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "could not spawn pty reaper thread");
    }
}

#[cfg(unix)]
fn to_pid(pid: u32) -> Pid {
    Pid::from_raw(i32::try_from(pid).unwrap_or(i32::MAX))
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    !matches!(kill(to_pid(pid), None), Err(Errno::ESRCH))
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    win::process_alive(pid)
}

#[cfg(unix)]
fn signal_ignoring_gone(r: nix::Result<()>) -> io::Result<()> {
    match r {
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
        PROCESS_TERMINATE,
    };

    const STILL_ACTIVE: u32 = 259;

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 is an owned Win32 kernel handle opened in this module.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub(super) struct WinJob(HANDLE);

    // SAFETY: Win32 Job Object kernel handles may be transferred and signaled across threads.
    unsafe impl Send for WinJob {}
    // SAFETY: Win32 Job Object operations (TerminateJobObject) are kernel-synchronized.
    unsafe impl Sync for WinJob {}

    impl WinJob {
        pub(super) fn for_pid(pid: u32) -> Option<Self> {
            if pid == 0 {
                return None;
            }
            // SAFETY: creating an unnamed Win32 Job Object with default security attributes.
            let raw = unsafe { CreateJobObjectW(null(), null()) };
            if raw.is_null() {
                return None;
            }
            let job = Self(raw);
            // SAFETY: JOBOBJECT_EXTENDED_LIMIT_INFORMATION is a plain Win32 POD struct.
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            let info_len = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            // SAFETY: job.0 is a valid Job Object handle and info is initialized for info_len bytes.
            let configured = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    info_len,
                )
            };
            if configured == 0 {
                tracing::debug!(pid, "failed to configure win32 job object limits");
                return None;
            }
            // SAFETY: OpenProcess returns null on error or an owned handle guarded by `_proc`.
            let proc_raw = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
            if proc_raw.is_null() {
                return None;
            }
            let proc_handle = OwnedHandle(proc_raw);
            // SAFETY: both job.0 and proc_handle.0 are valid handles with required rights.
            let assigned = unsafe { AssignProcessToJobObject(job.0, proc_handle.0) };
            if assigned == 0 {
                tracing::debug!(pid, "failed to assign PTY child to win32 job object");
                return None;
            }
            Some(job)
        }

        pub(super) fn terminate(&self, exit_code: u32) {
            // SAFETY: self.0 is a valid owned Win32 Job Object handle.
            unsafe {
                TerminateJobObject(self.0, exit_code);
            }
        }
    }

    impl Drop for WinJob {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 is exclusively owned by this WinJob.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub(super) fn process_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        // SAFETY: OpenProcess returns null when pid does not exist or access is denied.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw.is_null() {
            return false;
        }
        let handle = OwnedHandle(raw);
        let mut code: u32 = 0;
        // SAFETY: handle.0 is valid with PROCESS_QUERY_LIMITED_INFORMATION and code is writable.
        let ok = unsafe { GetExitCodeProcess(handle.0, &mut code) };
        ok != 0 && code == STILL_ACTIVE
    }
}

fn to_io(e: anyhow::Error) -> io::Error {
    match e.downcast::<io::Error>() {
        Ok(io) => io,
        Err(other) => io::Error::other(other.to_string()),
    }
}

/// Maps a portable-pty exit status to a shell-style code.
fn exit_code(st: &portable_pty::ExitStatus) -> i32 {
    match st.signal() {
        Some(sig) => 128 + signal_number(sig).unwrap_or(1),
        None => i32::try_from(st.exit_code()).unwrap_or(i32::MAX),
    }
}

/// Recovers the signal number from a `strsignal(3)` description
/// (`"Killed: 9"` on macOS, `"Killed"` on glibc, or locale-varied numeric/`SIG*` forms).
fn signal_number(desc: &str) -> Option<i32> {
    let trimmed = desc.trim();
    if let Some((_, n)) = trimmed.rsplit_once(':')
        && let Ok(n) = n.trim().trim_end_matches(')').parse::<i32>()
        && n > 0
    {
        return Some(n);
    }
    if let Some(last) = trimmed.split_whitespace().last()
        && last
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '(' | ')' | '#' | ':'))
    {
        let digits = last.trim_matches(|c: char| !c.is_ascii_digit());
        if let Ok(n) = digits.parse::<i32>()
            && n > 0
        {
            return Some(n);
        }
    }
    let upper = trimmed.to_ascii_uppercase();
    for (name, num) in [
        ("SIGHUP", 1),
        ("SIGINT", 2),
        ("SIGQUIT", 3),
        ("SIGABRT", 6),
        ("SIGKILL", 9),
        ("SIGSEGV", 11),
        ("SIGPIPE", 13),
        ("SIGALRM", 14),
        ("SIGTERM", 15),
    ] {
        if upper.contains(name) {
            return Some(num);
        }
    }
    let n = match trimmed {
        "Hangup" => 1,
        "Interrupt" => 2,
        "Quit" => 3,
        "Aborted" | "Abort trap" => 6,
        "Killed" => 9,
        "Segmentation fault" => 11,
        "Broken pipe" => 13,
        "Alarm clock" => 14,
        "Terminated" => 15,
        _ => return None,
    };
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::sync::mpsc;

    fn spec(program: &str, args: &[&str], cwd: &std::path::Path) -> SpawnSpec {
        SpawnSpec {
            program: program.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: cwd.into(),
            env_remove: vec![],
            env: vec![],
            size: PtySize::cells(24, 80),
        }
    }

    #[cfg(unix)]
    fn collect(mut r: Box<dyn Read + Send>, needle: &str, timeout: Duration) -> String {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut b = [0u8; 4096];
            while let Ok(n) = r.read(&mut b) {
                if n == 0 || tx.send(b[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let mut acc = Vec::new();
        let t0 = Instant::now();
        while t0.elapsed() < timeout {
            if let Ok(c) = rx.recv_timeout(Duration::from_millis(20)) {
                acc.extend(c);
                if String::from_utf8_lossy(&acc).contains(needle) {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&acc).into_owned()
    }

    #[cfg(unix)]
    #[test]
    fn env_is_scrubbed_and_extended() {
        let d = tempfile::tempdir().unwrap();
        let mut s = spec(
            "/bin/sh",
            &["-c", "echo \"T=$TERM_PROGRAM M=${TMUX-unset} X=$ZT_X\"; echo END"],
            d.path(),
        );
        s.env.push(("ZT_X".into(), "a b".into()));
        let mut p = Pty::spawn(&s).unwrap();
        let out = collect(p.take_reader().unwrap(), "END", Duration::from_secs(5));
        assert!(out.contains("T=zenterm M=unset X=a b"), "{out}");
    }

    #[cfg(unix)]
    #[test]
    fn env_remove_runs_after_base_and_before_env() {
        let d = tempfile::tempdir().unwrap();
        let mut s = spec(
            "/bin/sh",
            &[
                "-c",
                "echo \"H=${HOME-gone} C=${COLORTERM-gone} Y=$ZT_Y\"; echo END",
            ],
            d.path(),
        );
        // COLORTERM comes from the base overrides: removing it must stick.
        s.env_remove = vec!["HOME".into(), "COLORTERM".into(), "ZT_Y".into()];
        // A later `env` entry wins over a removal of the same name.
        s.env.push(("ZT_Y".into(), "back".into()));
        let mut p = Pty::spawn(&s).unwrap();
        let out = collect(p.take_reader().unwrap(), "END", Duration::from_secs(5));
        assert!(out.contains("H=gone C=gone Y=back"), "{out}");
    }

    #[cfg(unix)]
    #[test]
    fn exit_code_is_reported_via_watcher_and_try_wait() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Pty::spawn(&spec("/bin/sh", &["-c", "exit 7"], d.path())).unwrap();
        let w = p.take_exit_watcher().unwrap();
        assert!(p.take_exit_watcher().is_none());
        assert_eq!(w.wait().unwrap(), 7);
        assert_eq!(p.try_wait().unwrap(), Some(7));
        assert_eq!(p.wait().unwrap(), 7, "wait after a watcher recorded the code");
        let mut q = Pty::spawn(&spec("/bin/sh", &["-c", "exit 3"], d.path())).unwrap();
        assert_eq!(q.wait().unwrap(), 3);
        assert_eq!(q.try_wait().unwrap(), Some(3));
        p.kill().unwrap(); // idempotent after exit
    }

    #[cfg(unix)]
    #[test]
    fn kill_escalates_past_ignored_sighup() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Pty::spawn(&spec(
            "/bin/sh",
            &["-c", "trap '' HUP; echo READY; sleep 30"],
            d.path(),
        ))
        .unwrap();
        let out = collect(p.take_reader().unwrap(), "READY", Duration::from_secs(5));
        assert!(out.contains("READY"));
        let t0 = Instant::now();
        p.kill().unwrap();
        assert!(t0.elapsed() < Duration::from_secs(3));
        assert_eq!(p.try_wait().unwrap(), Some(128 + 9));
    }

    #[cfg(unix)]
    #[test]
    fn writer_round_trip_and_take_once() {
        let d = tempfile::tempdir().unwrap();
        let mut p = Pty::spawn(&spec("/bin/cat", &[], d.path())).unwrap();
        let mut w = p.take_writer().unwrap();
        assert!(p.take_writer().is_none());
        let r = p.take_reader().unwrap();
        assert!(p.take_reader().is_none());
        w.write_all(b"hello-pty\n").unwrap();
        let out = collect(r, "hello-pty\r\nhello-pty", Duration::from_secs(5));
        assert!(out.contains("hello-pty"), "{out}");
        p.resize(PtySize::cells(50, 132)).unwrap();
        p.kill().unwrap();
    }

    #[test]
    fn rejects_bad_cwd_and_env() {
        let d = tempfile::tempdir().unwrap();
        let mut s = spec("/bin/sh", &[], &d.path().join("missing"));
        assert_eq!(Pty::spawn(&s).unwrap_err().kind(), io::ErrorKind::NotFound);
        s.cwd = d.path().into();
        s.env.push(("A=B".into(), "x".into()));
        assert_eq!(Pty::spawn(&s).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn signal_descriptions_parse() {
        assert_eq!(signal_number("Killed: 9"), Some(9));
        assert_eq!(signal_number("Terminated"), Some(15));
        assert_eq!(signal_number("Hangup: 1"), Some(1));
        assert_eq!(signal_number("Mystery"), None);
    }
}
