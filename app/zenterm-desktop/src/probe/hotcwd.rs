//! `hotcwd`: terminal + files split. A real shell (zenterm integration) `cd`s; the files
//! pane must follow within budget while keyboard focus stays in the terminal — locally and
//! through a loopback SSH session: an in-process `russh` server on `127.0.0.1:0` whose
//! sessions run the local login shell with zenterm shell integration, reached through the
//! production client (`zenterm_conn::SshConnection` + `zenterm_pty::RemoteSession`) with a
//! strictly pinned host key and a per-run random password.

use super::{Probe, ms, open, pct, sleep, until};
use crate::hub::Hub;
use gpui::{App, AppContext as _, AsyncApp, Entity, Focusable as _, WindowHandle};
use std::{io::Read, io::Write, path::Path, rc::Rc, sync::Arc, time::Duration, time::Instant};
use zenterm_conn::russh::keys::{PrivateKey, ssh_key::private::Ed25519Keypair};
use zenterm_conn::russh::server::{self, Auth as SrvAuth, ChannelOpenHandle, Msg, Session};
use zenterm_conn::russh::{Channel, ChannelId};
use zenterm_conn::{
    Auth, ConnOptions, KnownHosts, RejectUnknownHosts, SecretString, SshConnection, SshTarget,
};
use zenterm_files_view::{FilesView, FilesViewFactory};
use zenterm_srv::Server;
use zenterm_term_view::local::{self, ProcessBackend};
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermBlockView, shell::ShellKind};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockId, BlockSpec, ConnectionRef, Placement, ShellState, view_kind};
use zenterm_window_shell::WindowShell;

/// `cd`s per connection.
const ROUNDS: usize = 5;

/// Local blocks get the login shell; SSH blocks a shell channel on the loopback connection.
fn backend(lb: Arc<Loopback>) -> BackendFactory {
    let local = local::local_backend();
    Arc::new(move |spec: &BlockSpec, size: GridSize| {
        if spec.connection.is_local() {
            return local(spec, size);
        }
        let env = [(local::ENV_BLOCK.to_owned(), spec.block_id.to_string())];
        let proc = lb.rt.block_on(zenterm_pty::RemoteSession::open(&lb.conn, size.into(), &env))?;
        let shell_kind = if cfg!(target_os = "macos") {
            ShellKind::Zsh
        } else if cfg!(windows) {
            ShellKind::Pwsh
        } else {
            let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
            if sh.ends_with("zsh") {
                ShellKind::Zsh
            } else if sh.ends_with("fish") {
                ShellKind::Fish
            } else {
                ShellKind::Bash
            }
        };
        Ok(Box::new(ProcessBackend::new(proc, shell_kind)) as Box<dyn PtyBackend>)
    })
}

/// Wait until `block` is mounted as a terminal whose shell reports a ready prompt.
async fn ready_term(cx: &mut AsyncApp, hub: &Hub, block: &BlockId) -> anyhow::Result<Entity<TermBlockView>> {
    let ready = |cx: &mut App| {
        let t = hub.entity::<TermBlockView>(block)?;
        (*t.read(cx).session().shell_state() == ShellState::Ready).then_some(t)
    };
    until(cx, 20_000, |cx| ready(cx).is_some()).await;
    cx.update(ready)?.ok_or_else(|| anyhow::anyhow!("terminal {block} never reached a ready prompt"))
}

/// Run `cd` rounds in `term`; returns per-round sync ms and whether focus ever left it.
async fn rounds(
    cx: &mut AsyncApp, (handle, files): (WindowHandle<WindowShell>, &Entity<FilesView>),
    term: &Entity<TermBlockView>, conn: &ConnectionRef, tag: &str,
) -> anyhow::Result<(Vec<f64>, bool)> {
    let (mut out, mut stole, tmp) = (Vec::new(), false, tempfile::tempdir()?);
    for i in 0..ROUNDS {
        let name = format!("{tag}-hot-{i}");
        std::fs::create_dir(tmp.path().join(&name))?;
        let target_dir = tmp.path().join(&name);
        let cmd = if cfg!(windows) {
            format!("Set-Location -LiteralPath '{}'\r", target_dir.display())
        } else {
            format!("cd '{}'\r", target_dir.display())
        };
        let t0 = Instant::now();
        term.update(cx, |t, cx| t.write_input(cmd.into_bytes(), cx))?;
        let synced = until(cx, 5_000, |cx| {
            let (lc, lp) = files.read(cx).controller().model().location();
            &lc == conn && lp.ends_with(&name)
        })
        .await;
        out.push(ms(t0));
        let at = cx.update(|cx| format!("{:?}", files.read(cx).controller().model().location()))?;
        anyhow::ensure!(synced, "files pane never followed `cd {name}` on {conn} (files at {at})");
        stole |= !cx.update_window(handle.into(), |_, w, cx| term.read(cx).focus_handle(cx).is_focused(w))?;
        sleep(cx, 250).await;
    }
    Ok((out, stole))
}

/// Run the probe.
pub fn run(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let tmp = tempfile::tempdir()?;
    let lb = Arc::new(start(&tmp.path().join("known_hosts"))?);
    let ssh_conn = lb.conn.connection_ref();
    let files =
        FilesViewFactory::default().with_bus(server.cwd.clone()).with_vfs(Arc::new(super::LocalFs(None)));
    let term = crate::app::term_factory(hub, backend(lb.clone()), crate::app::quiet_opts());
    let handle = open(cx, server, hub, vec![Rc::new(term), Rc::new(files)])?;
    let hub = hub.clone();
    Ok(cx.spawn(async move |cx| {
        let _keep = (tmp, lb);
        let request =
            |cx: &mut AsyncApp, req| cx.update_window(handle.into(), |_, w, cx| hub.request(req, w, cx));
        let local_id = super::first_term(cx, &hub).await?.read_with(cx, |t, _| t.block_id().clone())?;
        let term = ready_term(cx, &hub, &local_id).await?;
        let files_id = BlockId::new(zenterm_core::new_id(BlockId::PREFIX));
        let spec = BlockSpec::new(files_id.clone(), view_kind::FILES);
        request(cx, HostRequest::OpenBlock { spec, placement: Placement::SplitRight })??;
        until(cx, 5_000, |_| hub.contains(&files_id)).await;
        let files = hub.entity::<FilesView>(&files_id).ok_or_else(|| anyhow::anyhow!("no files pane"))?;
        request(cx, HostRequest::FocusBlock { block_id: local_id })??;
        sleep(cx, 300).await;
        let (mut local, stole_l) =
            rounds(cx, (handle, &files), &term, &ConnectionRef::Local, "local").await?;
        let ssh_id = BlockId::new(zenterm_core::new_id(BlockId::PREFIX));
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let spec =
            BlockSpec::new(ssh_id.clone(), view_kind::TERM).with_connection(ssh_conn.clone()).with_cwd(cwd);
        request(cx, HostRequest::OpenBlock { spec, placement: Placement::SplitDown })??;
        let remote = ready_term(cx, &hub, &ssh_id).await?;
        request(cx, HostRequest::FocusBlock { block_id: ssh_id })??;
        sleep(cx, 300).await;
        let (mut ssh, stole_s) = rounds(cx, (handle, &files), &remote, &ssh_conn, "ssh").await?;
        let detail = format!("ZT_HOTCWD_DETAIL local_ms={local:.0?} ssh_ms={ssh:.0?}");
        Ok(vec![
            format!("ZT_HOTCWD_LOCAL_MS={:.0}", pct(&mut local, 1.0)),
            format!("ZT_HOTCWD_SSH_MS={:.0}", pct(&mut ssh, 1.0)),
            format!("ZT_FOCUS_STEAL={}", u8::from(stole_l || stole_s)),
            detail,
        ])
    }))
}

/// A running loopback server plus an authenticated client connection.
struct Loopback {
    rt: tokio::runtime::Runtime,
    conn: Arc<SshConnection>,
}

/// One server-side SSH connection: at most one shell (fixed 120×40; the PTY dies with it).
struct Peer {
    password: String,
    _pty: Option<Box<dyn PtyBackend>>,
    input: Option<Box<dyn Write + Send>>,
}

impl server::Handler for Peer {
    type Error = zenterm_conn::russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<SrvAuth, Self::Error> {
        Ok(if password == self.password { SrvAuth::Accept } else { SrvAuth::reject() })
    }

    async fn channel_open_session(
        &mut self, _channel: Channel<Msg>, reply: ChannelOpenHandle, _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn shell_request(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        let spec = BlockSpec::new(BlockId::new("ssh-loopback"), view_kind::TERM)
            .with_cwd(std::env::temp_dir().to_string_lossy());
        let size = GridSize { rows: 40, cols: 120, ..GridSize::default() };
        let Ok(mut pty) = local::local_backend()(&spec, size) else {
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
            let _ = rt.block_on(handle.close(channel));
        });
        self._pty = Some(pty);
        self.input = input;
        session.channel_success(channel)
    }

    async fn data(
        &mut self, _channel: ChannelId, data: &[u8], _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(w) = self.input.as_mut() {
            let _ = w.write_all(data).and_then(|()| w.flush());
        }
        Ok(())
    }
}

/// Start the server and connect to it (host key pinned in `known_hosts` beforehand).
fn start(known_hosts: &Path) -> anyhow::Result<Loopback> {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let mut seed = [0u8; 32];
    seed[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    seed[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    let key = PrivateKey::from(Ed25519Keypair::from_seed(&seed));
    let password: String = seed[..16].iter().map(|b| format!("{b:02x}")).collect();
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))?;
    let port = listener.local_addr()?.port();
    KnownHosts::append(known_hosts, "127.0.0.1", port, key.public_key())?;
    let config = Arc::new(server::Config {
        keys: vec![key],
        auth_rejection_time_initial: Some(Duration::ZERO),
        ..Default::default()
    });
    let pw = password.clone();
    rt.spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let peer = Peer { password: pw.clone(), _pty: None, input: None };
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
        user: std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "zenterm".into()),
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
    Ok(Loopback { rt, conn: Arc::new(conn) })
}
