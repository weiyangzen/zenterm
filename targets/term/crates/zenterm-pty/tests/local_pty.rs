#![cfg(unix)]
//! Black-box tests of the public local-PTY surface: spawn, size, cwd,
//! foreground-job tracking, resize, kill and exit status. Every blocking read
//! runs on a helper thread and is bounded by a deadline.

use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zenterm_pty::{Pty, PtySize, SpawnSpec, process_cwd, process_name};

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

/// Reads on a helper thread until `needle` appears or `timeout` elapses.
fn read_until(r: Box<dyn Read + Send>, needle: &str, timeout: Duration) -> String {
    let (tx, rx) = mpsc::channel();
    let mut r = r;
    std::thread::spawn(move || {
        let mut b = [0u8; 4096];
        loop {
            match r.read(&mut b) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(b[..n].to_vec()).is_err() {
                        break;
                    }
                }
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

fn wait_exit(p: &mut Pty, timeout: Duration) -> Option<i32> {
    let t0 = Instant::now();
    while t0.elapsed() < timeout {
        if let Some(code) = p.try_wait().unwrap() {
            return Some(code);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

#[test]
fn spawn_reports_size_cwd_and_pid() {
    let d = tempfile::tempdir().unwrap();
    let cwd = d.path().canonicalize().unwrap();
    let mut p = Pty::spawn(&spec(
        "/bin/sh",
        &["-c", "stty size; pwd; echo ZT_DONE; sleep 2"],
        &cwd,
    ))
    .unwrap();
    let out = read_until(p.take_reader().unwrap(), "ZT_DONE", Duration::from_secs(5));
    assert!(out.contains("24 80"), "pty size: {out}");
    assert!(out.contains(cwd.to_str().unwrap()), "cwd: {out}");
    assert!(p.pid() > 0);
    assert_eq!(process_cwd(p.pid()).map(|c| c.canonicalize().unwrap()), Some(cwd));
    // macOS' /bin/sh is a shim that execs bash/zsh, so only presence is portable.
    assert!(process_name(p.pid()).is_some_and(|n| !n.is_empty()));
    p.resize(PtySize::cells(40, 120)).unwrap();
    p.kill().unwrap();
    assert!(p.try_wait().unwrap().is_some());
}

#[test]
fn resize_is_visible_to_the_child() {
    let d = tempfile::tempdir().unwrap();
    let mut p = Pty::spawn(&spec(
        "/bin/sh",
        &["-c", "sleep 0.3; stty size; echo ZT_DONE"],
        d.path(),
    ))
    .unwrap();
    p.resize(PtySize::cells(40, 120)).unwrap();
    let out = read_until(p.take_reader().unwrap(), "ZT_DONE", Duration::from_secs(5));
    assert!(out.contains("40 120"), "resized: {out}");
    assert_eq!(wait_exit(&mut p, Duration::from_secs(5)), Some(0));
}

#[test]
fn foreground_job_is_tracked_through_exec() {
    let d = tempfile::tempdir().unwrap();
    let mut s = spec("/bin/sh", &[], d.path());
    s.env.push(("PS1".into(), "$ ".into()));
    let mut p = Pty::spawn(&s).unwrap();
    let mut w = p.take_writer().unwrap();
    w.write_all(b"exec sleep 3\n").unwrap();
    let t0 = Instant::now();
    while p.foreground_name().as_deref() != Some("sleep") && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(p.foreground_name().as_deref(), Some("sleep"));
    assert_eq!(p.foreground_pid(), Some(p.pid()));
    p.kill().unwrap();
}

#[test]
fn foreground_job_differs_from_shell_for_child_command() {
    let d = tempfile::tempdir().unwrap();
    let mut s = spec("/bin/sh", &["-i"], d.path());
    s.env.push(("PS1".into(), "$ ".into()));
    let mut p = Pty::spawn(&s).unwrap();
    let mut w = p.take_writer().unwrap();
    w.write_all(b"sleep 5\n").unwrap();
    let t0 = Instant::now();
    while p.foreground_name().as_deref() != Some("sleep") && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(p.foreground_name().as_deref(), Some("sleep"));
    assert_ne!(
        p.foreground_pid(),
        Some(p.pid()),
        "job control puts sleep in its own group"
    );
    p.kill().unwrap();
    assert!(p.try_wait().unwrap().is_some());
}

#[test]
fn exit_status_and_signal_codes() {
    let d = tempfile::tempdir().unwrap();
    let mut p = Pty::spawn(&spec("/bin/sh", &["-c", "exit 42"], d.path())).unwrap();
    assert_eq!(wait_exit(&mut p, Duration::from_secs(5)), Some(42));

    let mut p = Pty::spawn(&spec("/bin/sh", &["-c", "kill -TERM $$"], d.path())).unwrap();
    assert_eq!(wait_exit(&mut p, Duration::from_secs(5)), Some(128 + 15));

    let mut p = Pty::spawn(&spec("/bin/sleep", &["30"], d.path())).unwrap();
    p.kill().unwrap();
    assert_eq!(p.try_wait().unwrap(), Some(128 + 1), "SIGHUP ends sleep");
}

#[test]
fn input_reaches_child_and_eof_follows_exit() {
    let d = tempfile::tempdir().unwrap();
    let mut p = Pty::spawn(&spec("/bin/sh", &["-c", "read x; echo got:$x"], d.path())).unwrap();
    let mut w = p.take_writer().unwrap();
    w.write_all(b"zen\n").unwrap();
    let out = read_until(p.take_reader().unwrap(), "got:zen", Duration::from_secs(5));
    assert!(out.contains("got:zen"), "{out}");
    assert_eq!(wait_exit(&mut p, Duration::from_secs(5)), Some(0));
}
