//! Loopback SSH tests against an in-process `russh::server` on 127.0.0.1:0.
//! (Loopback TCP is confined to tests; the library itself never listens.)

use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{PrivateKey, PublicKey};
use russh::server::{self, Auth as SrvAuth, Msg, Session};
use russh::{Channel, ChannelId};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use zenterm_conn::*;

const PASSWORD: &str = "correct horse";

fn host_key(seed: u8) -> PrivateKey {
    PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))
}

#[derive(Clone)]
struct TestServer {
    auth_attempts: Arc<AtomicUsize>,
}

impl TestServer {
    fn saw_auth(&self) {
        self.auth_attempts.fetch_add(1, Ordering::SeqCst);
    }
}

impl server::Handler for TestServer {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<SrvAuth, Self::Error> {
        self.saw_auth();
        Ok(SrvAuth::reject())
    }

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<SrvAuth, Self::Error> {
        self.saw_auth();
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
        self.saw_auth();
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

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        session.data(
            channel,
            format!("ran:{}", String::from_utf8_lossy(data)).into_bytes(),
        )?;
        session.exit_status_request(channel, 7)?;
        session.eof(channel)?;
        session.close(channel)?;
        Ok(())
    }
}

/// Start a server presenting `key`; returns (port, auth-attempt counter).
async fn spawn_server(key: PrivateKey) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = Arc::new(server::Config {
        keys: vec![key],
        auth_rejection_time: Duration::from_millis(5),
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let attempts = Arc::new(AtomicUsize::new(0));
    let handler = TestServer {
        auth_attempts: attempts.clone(),
    };
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let (cfg, h) = (config.clone(), handler.clone());
            tokio::spawn(async move {
                if let Ok(running) = server::run_stream(cfg, sock, h).await {
                    let _ = running.await;
                }
            });
        }
    });
    (port, attempts)
}

#[derive(Default)]
struct RecordingPrompt {
    answer: bool,
    calls: Mutex<Vec<(String, u16, String)>>,
}

impl RecordingPrompt {
    fn answering(answer: bool) -> Arc<Self> {
        Arc::new(Self {
            answer,
            calls: Mutex::default(),
        })
    }
    fn calls(&self) -> Vec<(String, u16, String)> {
        self.calls.lock().unwrap().clone()
    }
}

impl HostKeyPrompt for RecordingPrompt {
    fn confirm_unknown(&self, host: &str, port: u16, fingerprint: &str) -> bool {
        self.calls
            .lock()
            .unwrap()
            .push((host.to_owned(), port, fingerprint.to_owned()));
        self.answer
    }
}

fn target(port: u16) -> SshTarget {
    SshTarget {
        host: "loop".into(),
        hostname: "127.0.0.1".into(),
        user: "tester".into(),
        port,
        identity_files: vec![],
    }
}

fn opts(known_hosts: &Path) -> ConnOptions {
    ConnOptions {
        known_hosts: known_hosts.to_path_buf(),
        connect_timeout: Duration::from_secs(10),
        ..ConnOptions::default()
    }
}

fn pw(s: &str) -> Auth {
    Auth::Password(SecretString::from(s.to_owned()))
}

async fn connect(
    port: u16,
    kh: &Path,
    auth: Auth,
    prompt: Arc<RecordingPrompt>,
) -> Result<SshConnection, ConnError> {
    tokio::time::timeout(
        Duration::from_secs(20),
        SshConnection::connect(&target(port), auth, &opts(kh), prompt),
    )
    .await
    .expect("connect must not hang")
}

fn openssh(k: &PublicKey) -> String {
    k.to_openssh().unwrap()
}

/// Give the server a moment to process anything the client may have sent.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(150)).await;
}

#[tokio::test]
async fn mitm_mismatched_host_key_fails_closed_before_auth() {
    let attacker = host_key(1);
    let pinned = host_key(2);
    let (port, attempts) = spawn_server(attacker.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let kh = dir.path().join("known_hosts");
    let original = format!("[127.0.0.1]:{port} {}\n", openssh(pinned.public_key()));
    std::fs::write(&kh, &original).unwrap();
    let prompt = RecordingPrompt::answering(true);

    let err = connect(port, &kh, pw(PASSWORD), prompt.clone())
        .await
        .err()
        .expect("MITM connection must fail");
    match err {
        ConnError::HostKeyMismatch {
            expected_fingerprint,
            presented_fingerprint,
            port: p,
            ..
        } => {
            assert_eq!(p, port);
            assert_eq!(
                expected_fingerprint.as_deref(),
                Some(fingerprint_sha256(pinned.public_key()).as_str())
            );
            assert_eq!(presented_fingerprint, fingerprint_sha256(attacker.public_key()));
        }
        other => panic!("expected HostKeyMismatch, got {other:?}"),
    }
    settle().await;
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        0,
        "server must never see an auth attempt"
    );
    assert!(
        prompt.calls().is_empty(),
        "mismatch must never fall back to the TOFU prompt"
    );
    assert_eq!(
        std::fs::read_to_string(&kh).unwrap(),
        original,
        "known_hosts untouched"
    );
}

#[tokio::test]
async fn mitm_revoked_host_key_fails_closed_before_auth() {
    let key = host_key(3);
    let (port, attempts) = spawn_server(key.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let kh = dir.path().join("known_hosts");
    std::fs::write(
        &kh,
        format!(
            "@revoked * {k}\n[127.0.0.1]:{port} {k}\n",
            k = openssh(key.public_key())
        ),
    )
    .unwrap();
    let prompt = RecordingPrompt::answering(true);
    let err = connect(port, &kh, pw(PASSWORD), prompt.clone()).await.err();
    assert!(
        matches!(
            err,
            Some(ConnError::HostKeyMismatch {
                expected_fingerprint: None,
                ..
            })
        ),
        "revoked key must fail closed, got {err:?}"
    );
    settle().await;
    assert_eq!(attempts.load(Ordering::SeqCst), 0);
    assert!(prompt.calls().is_empty());
}

#[tokio::test]
async fn tofu_unknown_host_prompts_and_respects_answer() {
    let key = host_key(4);
    let fp = fingerprint_sha256(key.public_key());
    let (port, attempts) = spawn_server(key.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let kh = dir.path().join("known_hosts");
    let original = format!("other.lan {}\n", openssh(host_key(9).public_key()));
    std::fs::write(&kh, &original).unwrap();

    // 1. Declined: connection rejected, nothing persisted, no credentials sent.
    let no = RecordingPrompt::answering(false);
    let err = connect(port, &kh, pw(PASSWORD), no.clone()).await.err();
    match err {
        Some(ConnError::HostKeyRejected { fingerprint, .. }) => assert_eq!(fingerprint, fp),
        other => panic!("expected HostKeyRejected, got {other:?}"),
    }
    assert_eq!(no.calls(), vec![("127.0.0.1".to_owned(), port, fp.clone())]);
    assert_eq!(
        std::fs::read_to_string(&kh).unwrap(),
        original,
        "known_hosts unchanged"
    );
    settle().await;
    assert_eq!(attempts.load(Ordering::SeqCst), 0);

    // 2. Accepted: key appended, authentication proceeds, exec works.
    let yes = RecordingPrompt::answering(true);
    let conn = connect(port, &kh, pw(PASSWORD), yes.clone())
        .await
        .expect("accepted host connects");
    assert_eq!(yes.calls(), vec![("127.0.0.1".to_owned(), port, fp.clone())]);
    assert!(attempts.load(Ordering::SeqCst) >= 1);
    let db = KnownHosts::load(&kh).unwrap();
    assert_eq!(
        db.verify("127.0.0.1", port, key.public_key()),
        HostKeyVerdict::Trusted
    );
    assert!(std::fs::read_to_string(&kh).unwrap().starts_with(&original));
    let out = conn.exec("echo hi").await.unwrap();
    assert_eq!(out.stdout, b"ran:echo hi");
    assert_eq!(out.exit_status, Some(7));
    conn.disconnect().await.unwrap();

    // 3. Now trusted: no prompt at all.
    let never = RecordingPrompt::answering(false);
    let conn = connect(port, &kh, pw(PASSWORD), never.clone())
        .await
        .expect("trusted host connects without prompting");
    assert!(never.calls().is_empty());
    assert_eq!(conn.connection_ref().short_label(), "ssh:loop");
}

#[tokio::test]
async fn wrong_password_is_auth_failed() {
    let key = host_key(5);
    let (port, _) = spawn_server(key.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let kh = dir.path().join("known_hosts");
    KnownHosts::append(&kh, "127.0.0.1", port, key.public_key()).unwrap();
    let err = connect(port, &kh, pw("nope"), RecordingPrompt::answering(false))
        .await
        .err();
    assert!(matches!(err, Some(ConnError::AuthFailed { .. })), "got {err:?}");
}
