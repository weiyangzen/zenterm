//! `hotcwd`: terminal + files split. A real shell (zenterm integration) `cd`s; the files
//! pane must follow within budget while keyboard focus stays in the terminal — locally and
//! through a loopback SSH session.

use super::ssh;
use super::{Probe, open, pct, sleep, until};
use crate::app::{Proc, term_factory};
use crate::hub::Hub;
use gpui::{App, AppContext as _, AsyncApp, Entity, Focusable as _, WindowHandle};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use zenterm_files_model::VfsFactory;
use zenterm_files_view::{FilesView, FilesViewFactory};
use zenterm_fs::{FsError, LocalVfs, Vfs};
use zenterm_pty::RemoteSession;
use zenterm_srv::Server;
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend, TermBlockView, local};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{BlockId, BlockSpec, ConnectionRef, Placement, ShellState, view_kind};
use zenterm_window_shell::WindowShell;

/// `cd`s per connection.
const ROUNDS: usize = 5;

/// The loopback "remote" shares this machine's filesystem.
struct LocalEverywhere;

impl VfsFactory for LocalEverywhere {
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
        let proc = lb.rt.block_on(RemoteSession::open(&lb.conn, size.into(), &env))?;
        Ok(Box::new(Proc {
            proc,
            shell: ShellKind::Zsh,
            bytes: None,
        }) as Box<dyn PtyBackend>)
    })
}

/// Wait until `block` is mounted as a terminal whose shell reports a ready prompt.
async fn ready_term(cx: &mut AsyncApp, hub: &Hub, block: &BlockId) -> anyhow::Result<Entity<TermBlockView>> {
    let ok = until(cx, 20_000, |cx| {
        hub.entity::<TermBlockView>(block)
            .is_some_and(|t| *t.read(cx).session().shell_state() == ShellState::Ready)
    })
    .await;
    match hub.entity::<TermBlockView>(block) {
        Some(t) if ok => Ok(t),
        _ => anyhow::bail!("terminal {block} never reached a ready prompt"),
    }
}

/// Run `cd` rounds in `term`; returns per-round sync ms and whether focus ever left it.
async fn rounds(
    cx: &mut AsyncApp,
    handle: WindowHandle<WindowShell>,
    files: &Entity<FilesView>,
    term: &Entity<TermBlockView>,
    conn: &ConnectionRef,
    dirs: &[String],
) -> anyhow::Result<(Vec<f64>, bool)> {
    let (mut out, mut stole) = (Vec::new(), false);
    for d in dirs {
        let t0 = Instant::now();
        term.update(cx, |t, cx| t.write_input(format!("cd '{d}'\r").into_bytes(), cx))?;
        let synced = until(cx, 5_000, |cx| {
            let c = files.read(cx).controller();
            let (lc, lp) = c.model().location();
            &lc == conn && lp.ends_with(d.rsplit('/').next().unwrap_or_default())
        })
        .await;
        if !synced {
            let (at, cwd) = cx.update(|cx| {
                let c = files.read(cx).controller();
                (
                    format!("{:?} {:?}", c.model().location(), c.pill()),
                    term.read(cx).session().cwd().map(str::to_owned),
                )
            })?;
            anyhow::bail!(
                "files pane never followed `cd {d}` on {conn} (files at {at}, terminal cwd {cwd:?})"
            );
        }
        out.push(t0.elapsed().as_secs_f64() * 1e3);
        stole |= !cx.update_window(handle.into(), |_, window, cx| {
            term.read(cx).focus_handle(cx).is_focused(window)
        })?;
        sleep(cx, 250).await;
    }
    Ok((out, stole))
}

/// Run the probe.
pub fn run(server: &Server, hub: &Rc<Hub>, cx: &mut App) -> anyhow::Result<Probe> {
    let tmp = tempfile::tempdir()?;
    let mk = |tag: &str| -> std::io::Result<Vec<String>> {
        (0..ROUNDS)
            .map(|i| {
                let d = tmp.path().join(format!("{tag}-hot-{i}"));
                std::fs::create_dir_all(&d).map(|()| d.to_string_lossy().into_owned())
            })
            .collect()
    };
    let (local_dirs, ssh_dirs) = (mk("local")?, mk("ssh")?);
    let lb = Arc::new(ssh::start(&tmp.path().join("known_hosts"))?);
    let ssh_conn = lb.conn.connection_ref();
    let files = FilesViewFactory::default()
        .with_bus(server.cwd.clone())
        .with_vfs(Arc::new(LocalEverywhere));
    let facs: Vec<Rc<dyn zenterm_view_api::host::BlockViewFactory>> = vec![
        Rc::new(term_factory(hub, backend(lb.clone()), super::quiet_opts())),
        Rc::new(files),
    ];
    let handle = open(cx, server, hub, facs)?;
    let hub = hub.clone();
    Ok(cx.spawn(async move |cx| {
        let _keep = (tmp, lb);
        let local_id = super::first_term(cx, &hub)
            .await?
            .read_with(cx, |t, _| t.block_id().clone())?;
        let term = ready_term(cx, &hub, &local_id).await?;
        let request = |cx: &mut AsyncApp, req: HostRequest| {
            cx.update_window(handle.into(), |_, window, cx| hub.request(req, window, cx))
        };
        let files_id = BlockId::new(zenterm_core::new_id(BlockId::PREFIX));
        let spec = BlockSpec::new(files_id.clone(), view_kind::FILES);
        request(
            cx,
            HostRequest::OpenBlock {
                spec,
                placement: Placement::SplitRight,
            },
        )??;
        until(cx, 5_000, |_| hub.entity::<FilesView>(&files_id).is_some()).await;
        let files = hub
            .entity::<FilesView>(&files_id)
            .ok_or_else(|| anyhow::anyhow!("files pane did not mount"))?;
        request(
            cx,
            HostRequest::FocusBlock {
                block_id: local_id.clone(),
            },
        )??;
        sleep(cx, 300).await;
        let (mut local, stole_l) =
            rounds(cx, handle, &files, &term, &ConnectionRef::Local, &local_dirs).await?;

        let ssh_id = BlockId::new(zenterm_core::new_id(BlockId::PREFIX));
        let spec = BlockSpec::new(ssh_id.clone(), view_kind::TERM)
            .with_connection(ssh_conn.clone())
            .with_cwd(std::env::temp_dir().to_string_lossy());
        request(
            cx,
            HostRequest::OpenBlock {
                spec,
                placement: Placement::SplitDown,
            },
        )??;
        let remote = ready_term(cx, &hub, &ssh_id).await?;
        request(cx, HostRequest::FocusBlock { block_id: ssh_id })??;
        sleep(cx, 300).await;
        let (mut ssh, stole_s) = rounds(cx, handle, &files, &remote, &ssh_conn, &ssh_dirs).await?;
        let detail = format!(
            "ZT_HOTCWD_DETAIL local_p50_ms={:.0} ssh_p50_ms={:.0} local={local:.0?} ssh={ssh:.0?}",
            pct(&mut local.clone(), 0.5),
            pct(&mut ssh.clone(), 0.5)
        );
        Ok(vec![
            format!("ZT_HOTCWD_LOCAL_MS={:.0}", pct(&mut local, 1.0)),
            format!("ZT_HOTCWD_SSH_MS={:.0}", pct(&mut ssh, 1.0)),
            format!("ZT_FOCUS_STEAL={}", u8::from(stole_l || stole_s)),
            detail,
        ])
    }))
}
