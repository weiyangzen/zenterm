#![cfg(unix)]
//! End-to-end tests: a real job server on a temp socket, real PTY children.
//! Every blocking call is bounded (client timeouts, explicit deadlines, and a
//! per-test watchdog that aborts the process instead of hanging CI).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zenterm_durable_job::*;

const T: Duration = Duration::from_secs(5);

/// Exits the test process if the guarded test runs longer than `secs`.
struct Watchdog(Arc<AtomicBool>);

impl Watchdog {
    fn new(name: &'static str, secs: u64) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        std::thread::spawn(move || {
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(secs) {
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            eprintln!("watchdog: test {name} exceeded {secs}s");
            std::process::exit(101);
        });
        Watchdog(done)
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Fields drop in order: server (kills jobs), client, then the temp dir.
struct Fixture {
    server: Option<RunningJobServer>,
    client: JobClient,
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new(ring_bytes: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (server, client) = start(dir.path(), ring_bytes);
        Fixture {
            dir,
            server: Some(server),
            client,
        }
    }

    fn sh(&self, script: &str) -> Job {
        let mut req = SpawnRequest::new(
            vec!["/bin/sh".into(), "-c".into(), script.into()],
            self.dir.path(),
        );
        req.env
            .push(("MARK".into(), self.mark().to_string_lossy().into_owned()));
        self.client.spawn(&req).unwrap()
    }

    fn mark(&self) -> PathBuf {
        self.dir.path().join("mark")
    }

    fn status(&self, id: &str) -> JobStatus {
        self.client.job(id).unwrap().status
    }

    fn wait_status(&self, id: &str, want: JobStatus) {
        let t0 = Instant::now();
        while self.status(id) != want {
            assert!(
                t0.elapsed() < T,
                "status of {id} is {:?}, want {want:?}",
                self.status(id)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn start(dir: &Path, ring_bytes: usize) -> (RunningJobServer, JobClient) {
    let mut cfg = JobServerConfig::new(dir.join("run").join("jobs.sock"));
    cfg.db_path = Some(dir.join("jobs.db"));
    cfg.ring_bytes = ring_bytes;
    let server = JobServer::bind(cfg).unwrap().start().unwrap();
    let client = JobClient::connect(server.socket_path()).unwrap().with_timeout(T);
    (server, client)
}

fn has(hay: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(hay).contains(needle)
}

/// The replay plus, if `needle` is not in it yet, live output up to `needle`.
fn replay_then_until(replay: Vec<u8>, stream: &mut JobStream, needle: &str) -> Vec<u8> {
    let mut seen = replay;
    if !has(&seen, needle) {
        seen.extend(stream.read_until(needle.as_bytes(), T).unwrap());
    }
    seen
}

fn wait_file(p: &Path) {
    let t0 = Instant::now();
    while !p.exists() {
        assert!(t0.elapsed() < T, "{} never appeared", p.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_exit(stream: &mut JobStream) -> i32 {
    let t0 = Instant::now();
    loop {
        assert!(t0.elapsed() < T, "no exit event");
        match stream.next_event(T).unwrap() {
            Some(StreamEvent::Exited(code)) => return code,
            Some(StreamEvent::Output(_)) => {}
            None => panic!("no exit event within {T:?}"),
        }
    }
}

#[test]
fn reattach_replays_early_and_detached_output_then_streams_live() {
    let _w = Watchdog::new("reattach", 60);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    let job = f.sh(
        "printf 'EARLY-1\\n'; read a; printf 'DETACHED-%s\\n' \"$a\"; : > \"$MARK\"; \
         read b; printf 'LIVE-%s\\n' \"$b\"; sleep 0.2; printf 'LIVE-AFTER\\n'; sleep 30",
    );
    assert_eq!(job.status, JobStatus::Detached, "nobody attached yet");

    // First attach: early output arrives through replay and/or the live stream.
    let (replay, mut stream) = f.client.attach(&job.id).unwrap();
    assert_eq!(stream.job().id, job.id);
    let seen = replay_then_until(replay, &mut stream, "EARLY-1");
    assert!(
        has(&seen, "EARLY-1"),
        "early output: {:?}",
        String::from_utf8_lossy(&seen)
    );
    assert_eq!(f.status(&job.id), JobStatus::Running);

    // Detach, then make the job produce output while nobody is attached.
    drop(stream);
    f.wait_status(&job.id, JobStatus::Detached);
    f.client.write(&job.id, b"dx\n").unwrap();
    wait_file(&f.mark());

    // Reattach: the replay holds both the early and the detached output.
    let t0 = Instant::now();
    let (replay, mut stream) = loop {
        let (replay, stream) = f.client.attach(&job.id).unwrap();
        if has(&replay, "DETACHED-dx") {
            break (replay, stream);
        }
        assert!(t0.elapsed() < T, "detached output never reached the ring");
        drop(stream);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(has(&replay, "EARLY-1"), "replay lost early output");
    let early = String::from_utf8_lossy(&replay).find("EARLY-1").unwrap();
    let detached = String::from_utf8_lossy(&replay).find("DETACHED-dx").unwrap();
    assert!(early < detached, "replay must be in order");
    assert_eq!(f.status(&job.id), JobStatus::Running);

    // Live output continues on the reattached stream, without replaying again.
    f.client.write(&job.id, b"lv\n").unwrap();
    let live = stream.read_until(b"LIVE-AFTER", T).unwrap();
    assert!(
        has(&live, "LIVE-lv") && has(&live, "LIVE-AFTER"),
        "live: {:?}",
        String::from_utf8_lossy(&live)
    );
    assert!(
        !has(&live, "EARLY-1") && !has(&live, "DETACHED-dx"),
        "live stream repeated the replay"
    );

    f.client.kill(&job.id).unwrap();
    assert_eq!(wait_exit(&mut stream), 128 + 1, "SIGHUP exit status");
    f.wait_status(&job.id, JobStatus::Exited { code: 129 });
}

#[test]
fn reattach_after_exit_replays_output_and_exit_code() {
    let _w = Watchdog::new("exit", 60);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    let job = f.sh("printf 'all done\\n'; exit 7");
    f.wait_status(&job.id, JobStatus::Exited { code: 7 });
    let (replay, mut stream) = f.client.attach(&job.id).unwrap();
    assert!(has(&replay, "all done"), "{:?}", String::from_utf8_lossy(&replay));
    assert_eq!(stream.next_event(T).unwrap(), Some(StreamEvent::Exited(7)));
    assert_eq!(stream.exit_code(), Some(7));
    // Input to a finished job is refused; kill is a no-op.
    assert!(f.client.write(&job.id, b"x").is_err());
    f.client.kill(&job.id).unwrap();
}

#[test]
fn kill_records_signal_exit_status_for_attached_and_detached_jobs() {
    let _w = Watchdog::new("kill", 60);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    let attached = f.sh("printf 'READY\\n'; exec sleep 30");
    let (replay, mut stream) = f.client.attach(&attached.id).unwrap();
    let seen = replay_then_until(replay, &mut stream, "READY");
    assert!(has(&seen, "READY"));
    f.client.kill(&attached.id).unwrap();
    assert_eq!(wait_exit(&mut stream), 129);
    f.wait_status(&attached.id, JobStatus::Exited { code: 129 });

    // A job that ignores SIGHUP is escalated to SIGKILL, even while detached.
    let stubborn = f.sh("trap '' HUP; : > \"$MARK\"; while :; do sleep 1; done");
    wait_file(&f.mark());
    f.client.kill(&stubborn.id).unwrap();
    f.wait_status(&stubborn.id, JobStatus::Exited { code: 128 + 9 });

    let jobs = f.client.list_jobs().unwrap();
    let ids: Vec<_> = jobs.iter().map(|j| j.id.as_str()).collect();
    assert_eq!(ids, [attached.id.as_str(), stubborn.id.as_str()], "oldest first");
}

#[test]
fn ring_keeps_only_the_most_recent_output() {
    let _w = Watchdog::new("ring", 60);
    let f = Fixture::new(4096);
    let job = f.sh("i=0; while [ $i -lt 400 ]; do printf 'line-%04d-xxxxxxxxxxxxxxxx\\n' $i; i=$((i+1)); done; printf TAIL; exit 0");
    f.wait_status(&job.id, JobStatus::Exited { code: 0 });
    let (replay, _stream) = f.client.attach(&job.id).unwrap();
    assert!(replay.len() <= 4096, "ring overflowed: {}", replay.len());
    assert!(replay.ends_with(b"TAIL"), "tail kept");
    assert!(!has(&replay, "line-0000"), "oldest output evicted");
}

#[test]
fn two_clients_share_one_job_and_resize_reaches_it() {
    let _w = Watchdog::new("share", 60);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    let job = f.sh("read a; stty size; printf 'ECHO-%s\\n' \"$a\"; sleep 30");
    let (_, mut s1) = f.client.attach(&job.id).unwrap();
    let (_, mut s2) = f.client.attach(&job.id).unwrap();
    f.client.resize(&job.id, PtySize::cells(33, 99)).unwrap();
    f.client.write(&job.id, b"hi\n").unwrap();
    let a = s1.read_until(b"ECHO-hi", T).unwrap();
    let b = s2.read_until(b"ECHO-hi", T).unwrap();
    assert!(
        has(&a, "33 99") && has(&a, "ECHO-hi"),
        "{:?}",
        String::from_utf8_lossy(&a)
    );
    assert!(has(&b, "ECHO-hi"));
    drop(s1);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(f.status(&job.id), JobStatus::Running, "still attached via s2");
    drop(s2);
    f.wait_status(&job.id, JobStatus::Detached);
    f.client.kill(&job.id).unwrap();
}

#[test]
fn errors_for_unknown_and_running_jobs_and_remove() {
    let _w = Watchdog::new("errors", 60);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    assert!(matches!(f.client.attach("job-nope"), Err(JobError::NotFound(_))));
    assert!(matches!(f.client.job("job-nope"), Err(JobError::NotFound(_))));
    assert!(matches!(
        f.client.write("job-nope", b"x"),
        Err(JobError::NotFound(_))
    ));
    assert!(matches!(f.client.remove("job-nope"), Err(JobError::NotFound(_))));
    let bad = SpawnRequest::new(vec![], f.dir.path());
    assert!(matches!(
        f.client.spawn(&bad),
        Err(JobError::Server {
            code: ErrorCode::InvalidRequest,
            ..
        })
    ));
    let missing = SpawnRequest::new(vec!["/bin/sh".into()], f.dir.path().join("missing"));
    assert!(matches!(
        f.client.spawn(&missing),
        Err(JobError::Server {
            code: ErrorCode::Spawn,
            ..
        })
    ));

    let job = f.sh("sleep 30");
    assert!(matches!(f.client.remove(&job.id), Err(JobError::StillRunning(_))));
    f.client.kill(&job.id).unwrap();
    f.wait_status(&job.id, JobStatus::Exited { code: 129 });
    f.client.remove(&job.id).unwrap();
    assert!(f.client.list_jobs().unwrap().is_empty());
}

#[test]
fn socket_is_owner_only_and_records_survive_restart() {
    let _w = Watchdog::new("restart", 60);
    let mut f = Fixture::new(DEFAULT_RING_BYTES);
    let sock = f.server.as_ref().unwrap().socket_path().to_path_buf();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&sock), 0o600);
    assert_eq!(mode(sock.parent().unwrap()), 0o700);

    let mut req = SpawnRequest::new(vec!["/bin/sleep".into(), "30".into()], f.dir.path());
    req.block_id = Some("blk-from-elsewhere".into());
    let job = f.client.spawn(&req).unwrap();
    assert!(
        job.meta
            .get("pid")
            .and_then(|v| v.as_u64())
            .is_some_and(|p| p > 0)
    );

    // Shutdown kills remaining jobs, records their exit and removes the socket.
    f.server.take().unwrap().shutdown().unwrap();
    assert!(!sock.exists());
    let (_server, client) = start(f.dir.path(), DEFAULT_RING_BYTES);
    let jobs = client.list_jobs().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, job.id);
    assert!(
        matches!(jobs[0].status, JobStatus::Exited { .. }),
        "{:?}",
        jobs[0].status
    );
    assert_eq!(
        jobs[0].meta.get("block_id").and_then(|v| v.as_str()),
        Some("blk-from-elsewhere")
    );
    // A job held by a previous server cannot be attached (its PTY is gone).
    assert!(matches!(client.attach(&job.id), Err(JobError::NotFound(_))));
}

#[test]
fn shutdown_does_not_depend_on_the_socket_file() {
    let _w = Watchdog::new("shutdown", 30);
    let d = tempfile::tempdir().unwrap();
    let (server, client) = start(d.path(), DEFAULT_RING_BYTES);
    let job = client
        .spawn(&SpawnRequest::new(
            vec!["/bin/sleep".into(), "30".into()],
            d.path(),
        ))
        .unwrap();
    std::fs::remove_dir_all(d.path().join("run")).unwrap();
    server.shutdown().unwrap();
    assert!(matches!(
        client.job(&job.id),
        Err(JobError::Disconnected | JobError::Io(_))
    ));
}

#[test]
fn jobd_binary_serves_and_exits_when_idle() {
    let _w = Watchdog::new("jobd", 60);
    let d = tempfile::tempdir().unwrap();
    let sock = d.path().join("s").join("jobs.sock");
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_zenterm-jobd"))
        .args(["--socket", sock.to_str().unwrap(), "--idle-exit", "1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    wait_file(&sock);
    let client = JobClient::connect(&sock).unwrap().with_timeout(T);
    assert_eq!(client.ping().unwrap(), child.id());
    let job = client
        .spawn(&SpawnRequest::new(
            vec!["/bin/sh".into(), "-c".into(), "printf from-jobd; exit 3".into()],
            d.path(),
        ))
        .unwrap();
    let t0 = Instant::now();
    while client.job(&job.id).unwrap().status != (JobStatus::Exited { code: 3 }) {
        assert!(t0.elapsed() < T);
        std::thread::sleep(Duration::from_millis(20));
    }
    let (replay, _) = client.attach(&job.id).unwrap();
    assert!(has(&replay, "from-jobd"));
    assert!(
        d.path().join("s").join("jobs.db").exists(),
        "default db next to the socket"
    );
    drop(client);
    // No jobs running, no clients: the holder exits on its own.
    let t0 = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break st;
        }
        if t0.elapsed() > Duration::from_secs(10) {
            child.kill().unwrap();
            panic!("jobd did not exit when idle");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success());
    assert!(!sock.exists(), "socket removed on exit");
}

#[test]
fn layered_env_reaches_the_job() {
    let _w = Watchdog::new("layered_env", 30);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    let script = "echo \"L=$ZT_JOB_LAYER H=${HOME-gone}\"; echo ENV-DONE; sleep 5";
    let req = SpawnRequest::new(vec!["/bin/sh".into(), "-c".into(), script.into()], f.dir.path())
        .with_overrides([
            ("ZT_JOB_LAYER".to_owned(), Some("layered".to_owned())),
            ("HOME".to_owned(), None),
        ]);
    let job = f.client.spawn(&req).unwrap();
    let (replay, mut stream) = f.client.attach(&job.id).unwrap();
    let seen = replay_then_until(replay, &mut stream, "ENV-DONE");
    assert!(
        has(&seen, "L=layered H=gone"),
        "{}",
        String::from_utf8_lossy(&seen)
    );
}

#[test]
fn proc_info_and_stream_closer() {
    let _w = Watchdog::new("proc_info_and_stream_closer", 30);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    let job = f.sh("echo up; exec sleep 30");
    let info = f.client.proc_info(&job.id).unwrap();
    assert!(info.pid > 0);
    assert!(info.cwd.is_some(), "cwd of the job: {info:?}");
    let (_replay, mut stream) = f.client.attach(&job.id).unwrap();
    let closer = stream.closer().unwrap();
    let t = std::thread::spawn(move || {
        loop {
            match stream.next_event(Duration::from_secs(20)) {
                Ok(Some(StreamEvent::Output(_))) => continue,
                other => return other,
            }
        }
    });
    std::thread::sleep(Duration::from_millis(100));
    let t0 = Instant::now();
    closer.close();
    let r = t.join().unwrap();
    assert!(r.is_err(), "closed stream ends: {r:?}");
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "closer ends a blocked reader at once"
    );
    assert!(
        matches!(f.status(&job.id), JobStatus::Running | JobStatus::Detached),
        "closing the stream only detaches"
    );
    f.client.kill(&job.id).unwrap();
    assert!(matches!(
        f.client.proc_info("job-nope"),
        Err(JobError::NotFound(_))
    ));
}

#[test]
fn spawning_same_block_id_replaces_superseded_live_job() {
    let _w = Watchdog::new("single_live_job_per_block", 30);
    let f = Fixture::new(DEFAULT_RING_BYTES);
    let mut req1 = SpawnRequest::new(
        vec!["/bin/sh".into(), "-c".into(), "echo FIRST; exec sleep 60".into()],
        f.dir.path(),
    );
    req1.block_id = Some("blk-singleton".into());
    let job1 = f.client.spawn(&req1).unwrap();
    let (r1, mut s1) = f.client.attach(&job1.id).unwrap();
    let seen1 = replay_then_until(r1, &mut s1, "FIRST");
    assert!(has(&seen1, "FIRST"));
    drop(s1);
    assert!(matches!(
        f.status(&job1.id),
        JobStatus::Detached | JobStatus::Running
    ));

    // Spawning a second job for the exact same block_id must kill and remove the first job
    // so two live jobs can never coexist for one pane.
    let mut req2 = SpawnRequest::new(
        vec!["/bin/sh".into(), "-c".into(), "echo SECOND; exec sleep 60".into()],
        f.dir.path(),
    );
    req2.block_id = Some("blk-singleton".into());
    let job2 = f.client.spawn(&req2).unwrap();
    assert_ne!(job1.id, job2.id);
    assert!(
        matches!(f.client.job(&job1.id), Err(JobError::NotFound(_))),
        "superseded job for same block_id must be killed and removed"
    );
    let (r2, mut s2) = f.client.attach(&job2.id).unwrap();
    let seen2 = replay_then_until(r2, &mut s2, "SECOND");
    assert!(has(&seen2, "SECOND"));
    let live_for_block: Vec<_> = f
        .client
        .list_jobs()
        .unwrap()
        .into_iter()
        .filter(|j| {
            j.block_id.as_ref().map(|b| b.as_str()) == Some("blk-singleton")
                || j.meta.get("block_id").and_then(|v| v.as_str()) == Some("blk-singleton")
        })
        .collect();
    assert_eq!(live_for_block.len(), 1);
    assert_eq!(live_for_block[0].id, job2.id);
}
