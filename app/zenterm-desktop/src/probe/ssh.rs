//! Loopback SSH for the hot-CWD probe: an in-process `russh` server on `127.0.0.1:0` whose
//! sessions run the local login shell with zenterm shell integration, reached through the
//! production client (`zenterm_conn::SshConnection` + `zenterm_pty::RemoteSession`) with a
//! strictly pinned host key and a per-run random password.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use zenterm_conn::russh::keys::PrivateKey;
use zenterm_conn::russh::keys::ssh_key::private::Ed25519Keypair;
use zenterm_conn::russh::server::{self, Auth as SrvAuth, ChannelOpenHandle, Msg, Session};
use zenterm_conn::russh::{Channel, ChannelId};
use zenterm_conn::{Auth, ConnOptions, KnownHosts, RejectUnknownHosts, SecretString, SshConnection, SshTarget};
use zenterm_pty::{Pty, PtySize, RemoteSession};
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{GridSize, PtyBackend};
use zenterm_view_api::{BlockId, BlockSpec, view_kind};

/// A running loopback server plus an authenticated client connection.
pub struct Loopback {
    pub rt: tokio::runtime::Runtime,
    pub conn: Arc<SshConnection>,
}

/// One server-side SSH connection: at most one PTY shell.
struct Peer {
    password: String,
    size: PtySize,
    pty: Option<Pty>,
    input: Option<Box<dyn Write + Send>>,
}

impl server::Handler for Peer {
    type Error = zenterm_conn::russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<SrvAuth, Self::Error> {
        Ok(if password == self.password {
            SrvAuth::Accept
        } else {
            SrvAuth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(zenterm_conn::russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.size = pty_size(cols, rows);
        session.channel_success(channel)
    }

    async fn shell_request(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        let spec = BlockSpec::new(BlockId::new("ssh-loopback"), view_kind::TERM)
            .with_cwd(std::env::temp_dir().to_string_lossy());
        let size = GridSize {
            rows: self.size.rows,
            cols: self.size.cols,
            ..GridSize::default()
        };
        let run = zenterm_config::paths::runtime_dir().join("ssh-loopback");
        let spawned = zenterm_config::paths::ensure_private_dir(&run)
            .and_then(|()| zenterm_term_view::local::spawn_spec(&spec, size, &zenterm_term_view::local::user_shell(), &run))
            .and_then(|(s, _)| Pty::spawn(&s));
        let Ok(mut pty) = spawned else {
            return session.channel_failure(channel);
        };
        let (Some(mut out), input) = (pty.take_reader(), pty.take_writer()) else {
            return session.channel_failure(channel);
        };
        let (handle, rt) = (session.handle(), tokio::runtime::Handle::current());
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            while let Ok(n @ 1..) = out.read(&mut buf) {
                if rt.block_on(handle.data(channel, buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            rt.block_on(async {
                let _ = handle.exit_status_request(channel, 0).await;
                let _ = handle.eof(channel).await;
                let _ = handle.close(channel).await;
            });
        });
        self.pty = Some(pty);
        self.input = input;
        session.channel_success(channel)
    }

    async fn data(&mut self, _channel: ChannelId, data: &[u8], _session: &mut Session) -> Result<(), Self::Error> {
        if let Some(w) = self.input.as_mut() {
            let _ = w.write_all(data).and_then(|()| w.flush());
        }
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        _channel: ChannelId,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(p) = &self.pty {
            let _ = p.resize(pty_size(cols, rows));
        }
        Ok(())
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        if let Some(p) = self.pty.as_mut() {
            let _ = p.kill();
        }
    }
}

fn pty_size(cols: u32, rows: u32) -> PtySize {
    PtySize {
        rows: u16::try_from(rows).unwrap_or(24).max(1),
        cols: u16::try_from(cols).unwrap_or(80).max(2),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Start the server and connect to it (host key pinned in `known_hosts` beforehand).
pub fn start(known_hosts: &Path) -> anyhow::Result<Loopback> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let mut seed = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
    let key = PrivateKey::from(Ed25519Keypair::from_seed(&seed));
    let password: String = seed[..16].iter().map(|b| format!("{b:02x}")).collect();
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))?;
    let port = listener.local_addr()?.port();
    KnownHosts::append(known_hosts, "127.0.0.1", port, key.public_key())?;
    let config = Arc::new(server::Config {
        keys: vec![key],
        auth_rejection_time: Duration::from_millis(5),
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let pw = password.clone();
    rt.spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let peer = Peer {
                password: pw.clone(),
                size: pty_size(80, 24),
                pty: None,
                input: None,
            };
            let cfg = config.clone();
            tokio::spawn(async move {
                if let Ok(running) = server::run_stream(cfg, sock, peer).await {
                    let _ = running.await;
                }
            });
        }
    });
    let target = SshTarget {
        host: "loopback".into(),
        hostname: "127.0.0.1".into(),
        user: std::env::var("USER").unwrap_or_else(|_| "zenterm".into()),
        port,
        identity_files: vec![],
    };
    let opts = ConnOptions {
        known_hosts: known_hosts.to_path_buf(),
        keepalive: Duration::ZERO,
        connect_timeout: Duration::from_secs(10),
        ..ConnOptions::default()
    };
    let auth = Auth::Password(SecretString::from(password));
    let conn = rt.block_on(SshConnection::connect(&target, auth, &opts, Arc::new(RejectUnknownHosts)))?;
    Ok(Loopback {
        rt,
        conn: Arc::new(conn),
    })
}

/// A terminal backend on a remote shell channel.
pub struct Remote(pub RemoteSession);

impl PtyBackend for Remote {
    fn take_reader(&mut self) -> Option<Box<dyn Read + Send>> {
        self.0.take_reader()
    }
    fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.0.take_writer()
    }
    fn resize(&self, s: GridSize) -> std::io::Result<()> {
        self.0.resize(pty_size(u32::from(s.cols), u32::from(s.rows)))
    }
    fn shell(&self) -> ShellKind {
        ShellKind::Zsh
    }
    fn try_wait(&mut self) -> Option<i32> {
        self.0.try_wait().ok().flatten()
    }
    fn kill(&mut self) {
        let _ = self.0.kill();
    }
}
