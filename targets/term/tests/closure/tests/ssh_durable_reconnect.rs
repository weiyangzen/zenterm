//! Reconnect / reattach end-to-end.
//!
//! (a) SSH: an in-process `russh::server` on 127.0.0.1:0 whose shell requests run a REAL
//!     `/bin/sh` on a local PTY (`zenterm_pty::Pty`). The client side is the product path:
//!     `zenterm_conn::SshConnection` (strict known_hosts: the host key is pinned up front and
//!     the TOFU prompt must never be consulted) → `zenterm_pty::RemoteSession` → `VtPipeline`
//!     → `Terminal`. A command is run and its *computed* output read off the screen; the
//!     connection is then dropped, the old session must reach EOF, and a fresh connection runs
//!     the command again.
//! (b) Durable jobs: a `JobServer` on a temp socket, a real PTY job, attach → live output,
//!     detach (output keeps buffering), a separate client PROCESS attaches and is SIGKILLed
//!     (a real client crash), then a reattach must replay everything and continue live.
//!
//! Every network/socket/PTY wait is bounded (tokio timeouts, client timeouts, `wait_until`,
//! and a per-test watchdog that aborts the process).

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use russh::keys::PrivateKey;
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::server::{self, Auth as SrvAuth, Msg, Session};
use russh::{Channel, ChannelId};
use tokio::net::TcpListener;
use zenterm_conn::{Auth, ConnOptions, HostKeyPrompt, KnownHosts, SecretString, SshConnection, SshTarget};
use zenterm_durable_job::{JobClient, JobServer, JobServerConfig, JobStatus, JobStream, SpawnRequest};
use zenterm_pty::{Pty, PtySize, RemoteSession, SpawnSpec};
use zenterm_term_closure::{Watchdog, wait_until};
use zenterm_vt::{PipelineConfig, PipelineSink, SanitizerPolicy, Terminal, VtPipeline};

const PASSWORD: &str = "closure-test-password";
const STEP: Duration = Duration::from_secs(10);

// ── (a) SSH ──────────────────────────────────────────────────────────────────────────────

/// Per-connection server state: the shell PTY lives exactly as long as the connection.
#[derive(Clone)]
struct ShellServer {
    shells: Arc<AtomicUsize>,
    size: PtySize,
    pty: Option<Arc<parking_lot::Mutex<Pty>>>,
    input: Option<Arc<parking_lot::Mutex<Box<dyn Write + Send>>>>,
}

impl ShellServer {
    fn start_shell(&mut self, channel: ChannelId, session: &mut Session) -> std::io::Result<()> {
        let home = std::env::temp_dir();
        let mut spec = SpawnSpec::new("/bin/sh", vec![], &home);
        spec.size = self.size;
        spec.env = vec![
            ("PS1".into(), "zt$ ".into()),
            ("ENV".into(), "/dev/null".into()),
            ("HISTFILE".into(), "/dev/null".into()),
        ];
        let mut pty = Pty::spawn(&spec)?;
        let mut reader = pty
            .take_reader()
            .ok_or_else(|| std::io::Error::other("no pty reader"))?;
        let writer = pty
            .take_writer()
            .ok_or_else(|| std::io::Error::other("no pty writer"))?;
        let handle = session.handle();
        let rt = tokio::runtime::Handle::current();
        // PTY output → SSH channel; on EOF report status and close the channel.
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                match std::io::Read::read(&mut reader, &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if rt.block_on(handle.data(channel, buf[..n].to_vec())).is_err() {
                            return;
                        }
                    }
                }
            }
            rt.block_on(async {
                let _ = handle.exit_status_request(channel, 0).await;
                let _ = handle.eof(channel).await;
                let _ = handle.close(channel).await;
            });
        });
        self.shells.fetch_add(1, Ordering::SeqCst);
        self.pty = Some(Arc::new(parking_lot::Mutex::new(pty)));
        self.input = Some(Arc::new(parking_lot::Mutex::new(writer)));
        Ok(())
    }
}

impl server::Handler for ShellServer {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<SrvAuth, Self::Error> {
        Ok(SrvAuth::reject())
    }

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<SrvAuth, Self::Error> {
        Ok(if password == PASSWORD {
            SrvAuth::Accept
        } else {
            SrvAuth::reject()
        })
    }

    async fn auth_publickey_offered(
        &mut self,
        _user: &str,
        _offer: server::PublicKeyOffer<'_>,
    ) -> Result<SrvAuth, Self::Error> {
        Ok(SrvAuth::reject())
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        cols: u32,
        rows: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let clamp = |v: u32| u16::try_from(v).unwrap_or(u16::MAX).max(1);
        self.size = PtySize::cells(clamp(rows), clamp(cols));
        session.channel_success(channel)?;
        Ok(())
    }

    async fn shell_request(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        match self.start_shell(channel, session) {
            Ok(()) => session.channel_success(channel)?,
            Err(_) => session.channel_failure(channel)?,
        }
        Ok(())
    }

    async fn data(
        &mut self,
        _channel: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(input) = &self.input {
            let mut w = input.lock();
            let _ = w.write_all(data);
            let _ = w.flush();
        }
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        _channel: ChannelId,
        cols: u32,
        rows: u32,
        _pix_width: u32,
        _pix_height: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(pty) = &self.pty {
            let clamp = |v: u32| u16::try_from(v).unwrap_or(u16::MAX).max(1);
            let _ = pty.lock().resize(PtySize::cells(clamp(rows), clamp(cols)));
        }
        Ok(())
    }
}

/// Starts the loopback server; returns its port and the count of shells it started.
async fn spawn_server(key: PrivateKey) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let port = listener.local_addr().expect("local addr").port();
    let config = Arc::new(server::Config {
        keys: vec![key],
        auth_rejection_time: Duration::from_millis(5),
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let shells = Arc::new(AtomicUsize::new(0));
    let template = ShellServer {
        shells: Arc::clone(&shells),
        size: PtySize::default(),
        pty: None,
        input: None,
    };
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let (cfg, handler) = (Arc::clone(&config), template.clone());
            tokio::spawn(async move {
                if let Ok(running) = server::run_stream(cfg, sock, handler).await {
                    let _ = running.await;
                }
            });
        }
    });
    (port, shells)
}

/// The host key is pinned in known_hosts before connecting: any prompt is a failure.
struct NoPrompt(AtomicUsize);

impl HostKeyPrompt for NoPrompt {
    fn confirm_unknown(&self, _host: &str, _port: u16, _fingerprint: &str) -> bool {
        self.0.fetch_add(1, Ordering::SeqCst);
        false
    }
}

struct NullSink;
impl PipelineSink for NullSink {}

fn screen_has_line(pipeline: &VtPipeline, want: &str) -> bool {
    let term = pipeline.terminal().lock();
    (0..term.rows()).any(|r| term.line_text(r).trim_end() == want)
}

/// One connect → remote shell → command → output → drop cycle.
fn ssh_round(
    rt: &tokio::runtime::Runtime,
    port: u16,
    known_hosts: &Path,
    prompt: &Arc<NoPrompt>,
    round: u32,
) {
    let target = SshTarget {
        host: "closure-loop".into(),
        hostname: "127.0.0.1".into(),
        user: "tester".into(),
        port,
        identity_files: vec![],
    };
    let opts = ConnOptions {
        known_hosts: known_hosts.to_path_buf(),
        connect_timeout: STEP,
        keepalive: Duration::ZERO,
        ..ConnOptions::default()
    };
    let auth = Auth::Password(SecretString::from(PASSWORD.to_owned()));
    let p: Arc<dyn HostKeyPrompt> = prompt.clone();
    let conn = rt
        .block_on(async { tokio::time::timeout(STEP, SshConnection::connect(&target, auth, &opts, p)).await })
        .expect("connect deadline")
        .expect("ssh connect with pinned host key");
    let mut session = rt
        .block_on(async {
            tokio::time::timeout(STEP, RemoteSession::open(&conn, PtySize::cells(24, 100), &[])).await
        })
        .expect("open shell deadline")
        .expect("remote pty session");
    let mut writer = session.take_writer().expect("remote writer");
    let reader = session.take_reader().expect("remote reader");
    let pipeline = VtPipeline::spawn(
        reader,
        Terminal::new(24, 100, 1000, SanitizerPolicy::default()),
        NullSink,
        PipelineConfig::default(),
    )
    .expect("pipeline");

    // The output line differs from the echoed command line: the shell must really run it.
    let cmd = format!("echo ZT_SSH_$((40+2))_round{round}\r");
    let want = format!("ZT_SSH_42_round{round}");
    writer.write_all(cmd.as_bytes()).expect("send command");
    wait_until(&format!("remote output {want:?}"), STEP, || {
        screen_has_line(&pipeline, &want)
    });
    println!("ssh round {round}: remote /bin/sh printed {want:?} (port {port})");
    assert!(
        conn.connection_ref().short_label().contains("closure-loop"),
        "connection identity"
    );

    // Drop the connection: the session's output stream must end (no hang).
    rt.block_on(async { tokio::time::timeout(STEP, conn.disconnect()).await })
        .expect("disconnect deadline")
        .expect("disconnect");
    drop(writer);
    wait_until("old session to reach EOF after disconnect", STEP, || {
        pipeline.is_finished()
    });
    wait_until("transport closed", STEP, || conn.is_closed());
    let _ = session.kill();
    drop(session);
    pipeline.shutdown();
}

fn ssh_reconnect() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio runtime");
    let key = PrivateKey::from(Ed25519Keypair::from_seed(&[42; 32]));
    let (port, shells) = rt.block_on(spawn_server(key.clone()));
    let dir = tempfile::tempdir().expect("tempdir");
    let known_hosts = dir.path().join("known_hosts");
    KnownHosts::append(&known_hosts, "127.0.0.1", port, key.public_key()).expect("pin host key");
    let prompt = Arc::new(NoPrompt(AtomicUsize::new(0)));

    ssh_round(&rt, port, &known_hosts, &prompt, 1);
    ssh_round(&rt, port, &known_hosts, &prompt, 2);

    assert_eq!(
        shells.load(Ordering::SeqCst),
        2,
        "one remote shell per connection"
    );
    assert_eq!(
        prompt.0.load(Ordering::SeqCst),
        0,
        "pinned host must never prompt"
    );
    rt.shutdown_timeout(Duration::from_secs(2));
}

// ── (b) Durable job reattach ────────────────────────────────────────────────────────────

const CRASH_SOCKET_ENV: &str = "ZT_CLOSURE_CRASH_SOCKET";
const CRASH_JOB_ENV: &str = "ZT_CLOSURE_CRASH_JOB";
const CRASH_READY: &str = "ZT_CRASH_CLIENT_ATTACHED";

fn has(hay: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(hay).contains(needle)
}

/// The replay plus, if `needle` is not in it yet, live output up to `needle`.
fn replay_then_until(replay: Vec<u8>, stream: &mut JobStream, needle: &str) -> Vec<u8> {
    let mut seen = replay;
    if !has(&seen, needle) {
        seen.extend(stream.read_until(needle.as_bytes(), STEP).expect("live output"));
    }
    assert!(
        has(&seen, needle),
        "never saw {needle:?} in {:?}",
        String::from_utf8_lossy(&seen)
    );
    seen
}

fn wait_status(client: &JobClient, id: &str, want: JobStatus) {
    wait_until(&format!("job status {want:?}"), STEP, || {
        client.job(id).map(|j| j.status == want).unwrap_or(false)
    });
}

/// Not a real test: the crash-client half of `ssh_durable_reconnect`, run in a child process
/// (re-exec of this binary). Without its environment variables it does nothing.
#[test]
fn durable_crash_client_helper() {
    let (Ok(socket), Ok(job)) = (std::env::var(CRASH_SOCKET_ENV), std::env::var(CRASH_JOB_ENV)) else {
        return;
    };
    let _w = Watchdog::new("durable_crash_client_helper", 30);
    let client = JobClient::connect(&socket)
        .expect("crash client connect")
        .with_timeout(STEP);
    let (replay, mut stream) = client.attach(&job).expect("crash client attach");
    let _ = replay_then_until(replay, &mut stream, "GOT-detached");
    println!("{CRASH_READY}");
    std::io::stdout().flush().expect("flush");
    // Stay attached, consuming output, until the parent SIGKILLs this process.
    loop {
        let _ = stream.next_event(Duration::from_millis(200));
    }
}

fn durable_reattach() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut cfg = JobServerConfig::new(dir.path().join("run").join("jobs.sock"));
    cfg.db_path = Some(dir.path().join("jobs.db"));
    let server = JobServer::bind(cfg)
        .expect("bind job server")
        .start()
        .expect("start job server");
    let client = JobClient::connect(server.socket_path())
        .expect("connect job server")
        .with_timeout(STEP);
    let script = "printf 'EARLY\\n'; while read l; do printf 'GOT-%s\\n' \"$l\"; done";
    let job = client
        .spawn(&SpawnRequest::new(
            vec!["/bin/sh".into(), "-c".into(), script.into()],
            dir.path(),
        ))
        .expect("spawn job");
    let id = job.id.clone();

    // Attach: replay + live.
    let (replay, mut stream) = client.attach(&id).expect("attach");
    let _ = replay_then_until(replay, &mut stream, "EARLY");
    wait_status(&client, &id, JobStatus::Running);
    client.write(&id, b"one\n").expect("write");
    let _ = replay_then_until(Vec::new(), &mut stream, "GOT-one");

    // Detach: the job keeps running and buffering.
    stream.detach();
    wait_status(&client, &id, JobStatus::Detached);
    client.write(&id, b"detached\n").expect("write while detached");

    // A client process attaches, then crashes (SIGKILL, no goodbye on the socket).
    let mut child = Command::new(std::env::current_exe().expect("current exe"))
        .args([
            "--exact",
            "durable_crash_client_helper",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CRASH_SOCKET_ENV, server.socket_path())
        .env(CRASH_JOB_ENV, &id)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn crash client");
    let stdout = child.stdout.take().expect("child stdout");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.contains(CRASH_READY) {
                let _ = tx.send(());
            }
        }
    });
    if rx.recv_timeout(Duration::from_secs(20)).is_err() {
        let _ = child.kill();
        panic!("crash client never attached");
    }
    wait_status(&client, &id, JobStatus::Running);
    client
        .write(&id, b"crash\n")
        .expect("write while crash client attached");
    std::thread::sleep(Duration::from_millis(100));
    child.kill().expect("SIGKILL crash client");
    let status = child.wait().expect("reap crash client");
    println!("durable: crash client (pid {}) ended by {status:?}", child.id());
    wait_status(&client, &id, JobStatus::Detached);
    client.write(&id, b"after-crash\n").expect("write after crash");

    // Reattach: everything is replayed in order, then output continues live.
    let (replay, mut stream) = client.attach(&id).expect("reattach");
    let seen = replay_then_until(replay, &mut stream, "GOT-after-crash");
    let text = String::from_utf8_lossy(&seen);
    let order = ["EARLY", "GOT-one", "GOT-detached", "GOT-crash", "GOT-after-crash"];
    let mut at = 0;
    for needle in order {
        let pos = text[at..]
            .find(needle)
            .unwrap_or_else(|| panic!("reattach replay lacks {needle:?} (in order): {text:?}"));
        at += pos + needle.len();
    }
    println!(
        "durable: reattach replayed {} bytes containing {order:?} in order",
        seen.len()
    );
    client.write(&id, b"live\n").expect("write live");
    let _ = replay_then_until(Vec::new(), &mut stream, "GOT-live");
    drop(stream);

    client.kill(&id).expect("kill job");
    server.shutdown().expect("shutdown job server");
}

#[test]
fn ssh_durable_reconnect() {
    let _w = Watchdog::new("ssh_durable_reconnect", 120);
    ssh_reconnect();
    durable_reattach();
    println!(
        "ssh_durable_reconnect: ssh 2 rounds (connect/run/drop) + durable attach/detach/crash/reattach ok"
    );
}
