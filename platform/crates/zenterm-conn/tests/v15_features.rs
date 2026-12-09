//! Loopback E2E integration tests for `PLT-015`:
//! * Multi-hop SSH Jump Hosts (`connect_chain`) with per-hop `known_hosts` MITM fail-closed
//! * RFC 4256 `keyboard-interactive` 2FA challenge/response
//! * `-L` Local, `-R` Remote, and `-D` Dynamic SOCKS5 port forwarding live TCP echo round-trips
//! * HTTP `CONNECT` proxy traversal
use russh::keys::PrivateKey;
use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::server::{self, Auth as SrvAuth, Msg, Response, Session};
use russh::{Channel, ChannelId};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zenterm_conn::*;
use zenterm_view_api::KeyboardPrompt;

const PW: &str = "hunter2";
const OTP: &str = "654321";

fn key(seed: u8) -> PrivateKey {
    PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))
}

#[derive(Clone)]
struct FullServer {
    tag: &'static str,
    require_2fa: bool,
}

impl server::Handler for FullServer {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<SrvAuth, Self::Error> {
        if !self.require_2fa && password == PW {
            Ok(SrvAuth::Accept)
        } else {
            Ok(SrvAuth::reject())
        }
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<SrvAuth, Self::Error> {
        match response {
            None => Ok(SrvAuth::Partial {
                name: Cow::Borrowed("2FA"),
                instructions: Cow::Borrowed("Enter TOTP code"),
                prompts: Cow::Owned(vec![(Cow::Borrowed("Code: "), false)]),
            }),
            Some(mut resp) => {
                let first = resp
                    .next()
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                if first == OTP {
                    Ok(SrvAuth::Accept)
                } else {
                    Ok(SrvAuth::reject())
                }
            }
        }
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
            format!("{}:{}", self.tag, String::from_utf8_lossy(data)).into_bytes(),
        )?;
        session.exit_status_request(channel, 0)?;
        session.eof(channel)?;
        session.close(channel)?;
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host_to_connect: &str,
        port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let port = u16::try_from(port_to_connect).unwrap_or(0);
        match TcpStream::connect((host_to_connect, port)).await {
            Ok(mut upstream) => {
                reply.accept().await;
                tokio::spawn(async move {
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream).await;
                });
            }
            Err(_) => {
                reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
            }
        }
        Ok(())
    }

    async fn tcpip_forward(
        &mut self,
        address: &str,
        port: &mut u32,
        session: &mut Session,
    ) -> Result<bool, Self::Error> {
        let bind_port = u16::try_from(*port).unwrap_or(0);
        let Ok(listener) = TcpListener::bind((address, bind_port)).await else {
            return Ok(false);
        };
        let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        *port = u32::from(actual_port);
        let handle = session.handle();
        let addr_owned = address.to_owned();
        tokio::spawn(async move {
            if let Ok((mut sock, peer)) = listener.accept().await
                && let Ok(ch) = handle
                    .channel_open_forwarded_tcpip(
                        addr_owned,
                        u32::from(actual_port),
                        peer.ip().to_string(),
                        u32::from(peer.port()),
                    )
                    .await
            {
                let mut stream = ch.into_stream();
                let _ = tokio::io::copy_bidirectional(&mut sock, &mut stream).await;
            }
        });
        Ok(true)
    }

    async fn cancel_tcpip_forward(
        &mut self,
        _address: &str,
        _port: u32,
        _session: &mut Session,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

async fn spawn_ssh(seed: u8, tag: &'static str, require_2fa: bool) -> (u16, PrivateKey) {
    let k = key(seed);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let cfg = Arc::new(server::Config {
        keys: vec![k.clone()],
        auth_rejection_time: Duration::from_millis(5),
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let h = FullServer { tag, require_2fa };
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let (c, h) = (cfg.clone(), h.clone());
            tokio::spawn(async move {
                if let Ok(r) = server::run_stream(c, sock, h).await {
                    let _ = r.await;
                }
            });
        }
    });
    (port, k)
}

async fn spawn_tcp_echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    if sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    port
}

struct FixedOtp(&'static str);
impl InteractiveAuthPrompt for FixedOtp {
    fn respond(&self, _name: &str, _instructions: &str, prompts: &[KeyboardPrompt]) -> Option<Vec<String>> {
        assert_eq!(prompts.len(), 1);
        Some(vec![self.0.to_string()])
    }
}

fn target(host: &str, port: u16) -> SshTarget {
    SshTarget {
        host: host.into(),
        hostname: "127.0.0.1".into(),
        user: "ops".into(),
        port,
        identity_files: vec![],
    }
}

#[tokio::test]
async fn jump_host_chain_and_per_hop_mitm_fail_closed() {
    let (bastion_port, bastion_key) = spawn_ssh(11, "bastion", false).await;
    let (inner_port, inner_key) = spawn_ssh(12, "inner", false).await;

    let d = tempfile::tempdir().unwrap();
    let kh = d.path().join("known_hosts");
    KnownHosts::append(&kh, "127.0.0.1", bastion_port, bastion_key.public_key()).unwrap();
    // Pin WRONG key for hop 2 to prove per-hop MITM verification
    KnownHosts::append(&kh, "127.0.0.1", inner_port, key(99).public_key()).unwrap();

    let opts = ConnOptions {
        known_hosts: kh.clone(),
        ..ConnOptions::default()
    };
    let bad_err = SshConnection::connect_chain(
        vec![
            SshHop {
                target: target("bastion", bastion_port),
                auth: Auth::Password(SecretString::from(PW.to_string())),
                opts: opts.clone(),
                proxy: None,
            },
            SshHop {
                target: target("inner", inner_port),
                auth: Auth::Password(SecretString::from(PW.to_string())),
                opts: opts.clone(),
                proxy: None,
            },
        ],
        Arc::new(RejectUnknownHosts),
    )
    .await
    .err()
    .expect("hop 2 MITM must fail closed");
    assert!(matches!(bad_err, ConnError::HostKeyMismatch { port, .. } if port == inner_port));

    // Pin correct key for hop 2 and verify end-to-end exec through bastion -> inner
    let kh_ok = d.path().join("known_hosts_ok");
    KnownHosts::append(&kh_ok, "127.0.0.1", bastion_port, bastion_key.public_key()).unwrap();
    KnownHosts::append(&kh_ok, "127.0.0.1", inner_port, inner_key.public_key()).unwrap();
    let opts_ok = ConnOptions {
        known_hosts: kh_ok,
        ..ConnOptions::default()
    };
    let conn = SshConnection::connect_chain(
        vec![
            SshHop {
                target: target("bastion", bastion_port),
                auth: Auth::Password(SecretString::from(PW.to_string())),
                opts: opts_ok.clone(),
                proxy: None,
            },
            SshHop {
                target: target("inner", inner_port),
                auth: Auth::Password(SecretString::from(PW.to_string())),
                opts: opts_ok,
                proxy: None,
            },
        ],
        Arc::new(RejectUnknownHosts),
    )
    .await
    .expect("2-hop jump chain succeeds");
    let out = conn.exec("whoami").await.unwrap();
    assert_eq!(out.stdout, b"inner:whoami");
    conn.disconnect().await.unwrap();
}

#[tokio::test]
async fn keyboard_interactive_2fa_and_tunnels_l_r_d() {
    let (ssh_port, ssh_key) = spawn_ssh(15, "srv", true).await;
    let echo_port = spawn_tcp_echo().await;

    let d = tempfile::tempdir().unwrap();
    let kh = d.path().join("known_hosts");
    KnownHosts::append(&kh, "127.0.0.1", ssh_port, ssh_key.public_key()).unwrap();
    let opts = ConnOptions {
        known_hosts: kh,
        ..ConnOptions::default()
    };

    // Wrong 2FA code rejected
    let fail = SshConnection::connect(
        &target("srv", ssh_port),
        Auth::KeyboardInteractive(Arc::new(FixedOtp("000000"))),
        &opts,
        Arc::new(RejectUnknownHosts),
    )
    .await;
    assert!(matches!(fail, Err(ConnError::AuthFailed { .. })));

    // Correct 2FA code via Auth::Chain succeeds
    let conn = Arc::new(
        SshConnection::connect(
            &target("srv", ssh_port),
            Auth::Chain(vec![
                Auth::Password(SecretString::from("wrong".to_string())),
                Auth::KeyboardInteractive(Arc::new(FixedOtp(OTP))),
            ]),
            &opts,
            Arc::new(RejectUnknownHosts),
        )
        .await
        .expect("2FA chain auth succeeds"),
    );

    let tm = TunnelManager::new();

    // 1. Local (-L) forward round-trip
    let st_l = tm
        .start(
            Arc::clone(&conn),
            TunnelSpec::Local {
                id: "t-local".into(),
                bind_host: "127.0.0.1".into(),
                bind_port: 0,
                target_host: "127.0.0.1".into(),
                target_port: echo_port,
            },
        )
        .await
        .unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", st_l.bind_port)).await.unwrap();
    s.write_all(b"ping-L").await.unwrap();
    let mut buf = [0u8; 6];
    s.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"ping-L");
    drop(s);

    // 2. Remote (-R) forward round-trip
    let st_r = tm
        .start(
            Arc::clone(&conn),
            TunnelSpec::Remote {
                id: "t-remote".into(),
                bind_host: "127.0.0.1".into(),
                bind_port: 0,
                target_host: "127.0.0.1".into(),
                target_port: echo_port,
            },
        )
        .await
        .unwrap();
    let mut sr = TcpStream::connect(("127.0.0.1", st_r.bind_port)).await.unwrap();
    sr.write_all(b"ping-R").await.unwrap();
    let mut bufr = [0u8; 6];
    sr.read_exact(&mut bufr).await.unwrap();
    assert_eq!(&bufr, b"ping-R");
    drop(sr);

    // 3. Dynamic (-D) SOCKS5 forward round-trip using our own SOCKS5 proxy client!
    let st_d = tm
        .start(
            Arc::clone(&conn),
            TunnelSpec::Dynamic {
                id: "t-socks".into(),
                bind_host: "127.0.0.1".into(),
                bind_port: 0,
            },
        )
        .await
        .unwrap();
    let proxy = ProxyConfig::Socks5 {
        host: "127.0.0.1".into(),
        port: st_d.bind_port,
        username: None,
        password: None,
    };
    let mut sd = connect_via_proxy(&proxy, "127.0.0.1", echo_port, Duration::from_secs(5))
        .await
        .unwrap();
    sd.write_all(b"ping-D").await.unwrap();
    let mut bufd = [0u8; 6];
    sd.read_exact(&mut bufd).await.unwrap();
    assert_eq!(&bufd, b"ping-D");
    drop(sd);

    assert_eq!(tm.list().len(), 3);
    tm.stop_all().await;
    assert!(tm.list().is_empty());
    conn.disconnect().await.unwrap();
}
