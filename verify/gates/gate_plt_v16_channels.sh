#!/usr/bin/env bash
# PLT-016 oracle: Multi-Protocol Transports (Serial / Telnet / Mosh),
# Multi-Host Parallel Runner, and Remote SSH Telemetry Probe in zenterm-conn.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh

zt_crate_checks zenterm-conn
zt_step "unsafe audit PLT-016" python3 verify/lib/unsafe_audit.py zenterm-conn

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-conn = { path = "@ROOT@/platform/crates/zenterm-conn" }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "io-util", "time"] }
russh = "*"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;
use zenterm_conn::*;

#[test]
fn telnet_loopback_negotiates_and_marks_cleartext() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        // Ask client for NAWS & send banner
        sock.write_all(&[255, 253, 31]).unwrap();
        sock.write_all(b"Welcome Telnet\r\n").unwrap();
        let mut buf = [0u8; 64];
        let n = sock.read(&mut buf).unwrap();
        assert!(buf[..n].windows(3).any(|w| w == [255, 251, 31]), "client replies WILL NAWS");
    });

    let client = TelnetClient::connect("127.0.0.1", port, Duration::from_secs(3)).unwrap();
    assert!(client.is_cleartext(), "telnet must always report cleartext = true");
    let (mut r, mut w) = client.split(100, 30).unwrap();
    let mut got = vec![0u8; 32];
    let n = r.read(&mut got).unwrap();
    assert_eq!(&got[..n], b"Welcome Telnet\r\n");
    w.write_all(b"help\r\n").unwrap();
    client.close();
    srv.join().unwrap();
}

#[test]
fn serial_and_mosh_validation() {
    assert!(list_serial_ports().is_ok());
    assert!(SerialConfig::new("/dev/cu.usbserial-0001", 115_200).validate().is_ok());
    assert!(SerialConfig::new("/dev/../../etc/passwd", 115_200).validate().is_err());

    let argv = mosh_command(&MoshOptions {
        user: Some("deploy".into()),
        host: "prod-1".into(),
        ssh_port: Some(2222),
        udp_port: Some(60001),
        identity_file: None,
    }).unwrap();
    assert!(argv.contains(&"--".to_string()));
    assert!(mosh_command(&MoshOptions {
        user: None,
        host: "-oBad".into(),
        ssh_port: None,
        udp_port: None,
        identity_file: None,
    }).is_err());
}

#[tokio::test]
async fn batch_parallel_runner_and_remote_telemetry_loopback() {
    use russh::keys::PrivateKey;
    use russh::keys::ssh_key::private::Ed25519Keypair;
    use russh::server::{self, Auth as SrvAuth, Msg, Session};
    use russh::{Channel, ChannelId};
    use tokio::net::TcpListener as AsyncListener;

    #[derive(Clone)]
    struct StatsSrv(&'static str);
    impl server::Handler for StatsSrv {
        type Error = russh::Error;
        async fn auth_password(&mut self, _u: &str, pw: &str) -> Result<SrvAuth, Self::Error> {
            Ok(if pw == "pw" { SrvAuth::Accept } else { SrvAuth::reject() })
        }
        async fn channel_open_session(&mut self, _c: Channel<Msg>, reply: server::ChannelOpenHandle, _s: &mut Session) -> Result<(), Self::Error> {
            reply.accept().await;
            Ok(())
        }
        async fn exec_request(&mut self, ch: ChannelId, data: &[u8], s: &mut Session) -> Result<(), Self::Error> {
            s.channel_success(ch)?;
            let cmd = String::from_utf8_lossy(data);
            let out = if cmd.contains("===STAT===") {
                "===STAT===\ncpu  100 0 100 800 0 0 0 0\n===MEM===\nMemTotal: 8192000 kB\nMemAvailable: 2048000 kB\n===LOAD===\n0.50 0.40 0.30\n===NET===\neth0: 500 0 0 0 0 0 0 0 700 0 0 0 0 0 0 0\n===DISK===\n/dev/sda1 50000 10000 40000 20% /\n===PS===\n  42 root 2.5 0.5 2048 sshd\n".to_string()
            } else {
                format!("{}:ok", self.0)
            };
            s.data(ch, out.into_bytes())?;
            s.exit_status_request(ch, 0)?;
            s.eof(ch)?;
            s.close(ch)?;
            Ok(())
        }
    }

    async fn spawn(seed: u8, tag: &'static str) -> (u16, PrivateKey) {
        let k = PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]));
        let l = AsyncListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let cfg = Arc::new(server::Config { keys: vec![k.clone()], ..Default::default() });
        tokio::spawn(async move {
            while let Ok((sock, _)) = l.accept().await {
                let (c, h) = (cfg.clone(), StatsSrv(tag));
                tokio::spawn(async move {
                    if let Ok(r) = server::run_stream(c, sock, h).await { let _ = r.await; }
                });
            }
        });
        (port, k)
    }

    let (p1, k1) = spawn(21, "node-a").await;
    let (p2, k2) = spawn(22, "node-b").await;
    let d = tempfile::tempdir().unwrap();
    let kh = d.path().join("known_hosts");
    KnownHosts::append(&kh, "127.0.0.1", p1, k1.public_key()).unwrap();
    KnownHosts::append(&kh, "127.0.0.1", p2, k2.public_key()).unwrap();
    let opts = ConnOptions { known_hosts: kh, ..ConnOptions::default() };

    let mk = |name: &str, port: u16| SshTarget { host: name.into(), hostname: "127.0.0.1".into(), user: "u".into(), port, identity_files: vec![] };
    let c1 = Arc::new(SshConnection::connect(&mk("a", p1), Auth::Password(SecretString::from("pw".to_string())), &opts, Arc::new(RejectUnknownHosts)).await.unwrap());
    let c2 = Arc::new(SshConnection::connect(&mk("b", p2), Auth::Password(SecretString::from("pw".to_string())), &opts, Arc::new(RejectUnknownHosts)).await.unwrap());

    let res = run_parallel_exec(
        vec![
            BatchTarget { host_id: "1".into(), host_label: "node-a".into(), conn: Arc::clone(&c1) },
            BatchTarget { host_id: "2".into(), host_label: "node-b".into(), conn: Arc::clone(&c2) },
        ],
        "uptime".into(),
        4,
        Duration::from_secs(5),
    ).await;
    assert_eq!(res.len(), 2);
    assert_eq!(res[0].stdout, "node-a:ok");
    assert_eq!(res[1].stdout, "node-b:ok");
    assert_eq!(res[0].exit_code, Some(0));

    let probe = RemoteTelemetryProbe::new(Arc::clone(&c1));
    let stats = probe.poll().await.unwrap();
    assert_eq!(stats.mem_total_bytes, 8_192_000 * 1024);
    assert_eq!(stats.processes.len(), 1);
    assert_eq!(stats.processes[0].pid, 42);
}
EOF
zt_blackbox plt_v16_channels "$T/deps.toml" "$T/t.rs"

echo "PASS gate_plt_v16_channels"
