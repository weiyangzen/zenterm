//! `hotcwd`: terminal + files split. A real shell (zenterm integration) `cd`s; the files
//! pane must follow within budget while keyboard focus stays in the terminal — locally and
//! through a loopback SSH session.

use super::{Probe, ms, open, pct, sleep, ssh, until};
use crate::{app::Proc, hub::Hub};
use gpui::{App, AppContext as _, AsyncApp, Entity, Focusable as _, WindowHandle};
use std::{rc::Rc, sync::Arc, time::Instant};
use zenterm_files_view::{FilesView, FilesViewFactory};
use zenterm_fs::{FsError, LocalVfs, Vfs};
use zenterm_srv::Server;
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermBlockView, local, shell::ShellKind};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockId, BlockSpec, ConnectionRef, Placement, ShellState, view_kind};
use zenterm_window_shell::WindowShell;

/// `cd`s per connection.
const ROUNDS: usize = 5;

/// The loopback "remote" shares this machine's filesystem.
struct LocalEverywhere;

impl zenterm_files_model::VfsFactory for LocalEverywhere {
    fn vfs_for(&self, _conn: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        Ok(Arc::new(LocalVfs::new()))
    }
}

/// Local blocks get the login shell; SSH blocks a shell channel on the loopback connection.
fn backend(lb: Arc<ssh::Loopback>) -> BackendFactory {
    let local = local::local_backend();
    Arc::new(move |spec: &BlockSpec, size: GridSize| {
        if spec.connection.is_local() {
            return local(spec, size);
        }
        let env = [(local::ENV_BLOCK.to_owned(), spec.block_id.to_string())];
        let proc = lb.rt.block_on(zenterm_pty::RemoteSession::open(&lb.conn, size.into(), &env))?;
        Ok(Box::new(Proc { proc, shell: ShellKind::Zsh, bytes: None }) as Box<dyn PtyBackend>)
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
    cx: &mut AsyncApp,
    (handle, files): (WindowHandle<WindowShell>, &Entity<FilesView>),
    term: &Entity<TermBlockView>,
    conn: &ConnectionRef,
    tag: &str,
) -> anyhow::Result<(Vec<f64>, bool)> {
    let (mut out, mut stole, tmp) = (Vec::new(), false, tempfile::tempdir()?);
    for i in 0..ROUNDS {
        let name = format!("{tag}-hot-{i}");
        std::fs::create_dir(tmp.path().join(&name))?;
        let (cmd, t0) = (format!("cd '{}'\r", tmp.path().join(&name).display()), Instant::now());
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
    let lb = Arc::new(ssh::start(&tmp.path().join("known_hosts"))?);
    let ssh_conn = lb.conn.connection_ref();
    let files = FilesViewFactory::default().with_bus(server.cwd.clone()).with_vfs(Arc::new(LocalEverywhere));
    let term = crate::app::term_factory(hub, backend(lb.clone()), super::quiet_opts());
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
