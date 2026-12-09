//! Visual-ready SSH Port Forwarding Manager (`-L` Local, `-R` Remote, `-D` Dynamic SOCKS5)
//! with live active connection and TX/RX byte telemetry (`V15` §2.2, `DEC-12`).
use crate::error::ConnError;
use crate::handler::{RemoteForwardBinding, TunnelCounters};
use crate::session::SshConnection;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

/// Port forwarding direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelKind {
    Local,
    Remote,
    Dynamic,
}

/// Lifecycle state of a tunnel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelState {
    Starting,
    Active,
    Stopped,
    Error,
}

/// Specification to start a port-forwarding tunnel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TunnelSpec {
    /// Local port forward (`-L`): binds locally and tunnels to `(target_host, target_port)` via SSH.
    Local {
        id: String,
        bind_host: String,
        bind_port: u16,
        target_host: String,
        target_port: u16,
    },
    /// Remote port forward (`-R`): asks SSH server to bind `(bind_host, bind_port)` and forward to local target.
    Remote {
        id: String,
        bind_host: String,
        bind_port: u16,
        target_host: String,
        target_port: u16,
    },
    /// Dynamic SOCKS5 forward (`-D`): local RFC 1928 SOCKS5 server piping `CONNECT` over SSH.
    Dynamic {
        id: String,
        bind_host: String,
        bind_port: u16,
    },
}

impl TunnelSpec {
    pub fn id(&self) -> &str {
        match self {
            TunnelSpec::Local { id, .. } | TunnelSpec::Remote { id, .. } | TunnelSpec::Dynamic { id, .. } => {
                id
            }
        }
    }

    pub fn kind(&self) -> TunnelKind {
        match self {
            TunnelSpec::Local { .. } => TunnelKind::Local,
            TunnelSpec::Remote { .. } => TunnelKind::Remote,
            TunnelSpec::Dynamic { .. } => TunnelKind::Dynamic,
        }
    }
}

/// Live status snapshot of a managed tunnel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunnelStatus {
    pub id: String,
    pub kind: TunnelKind,
    pub bind_host: String,
    pub bind_port: u16,
    pub target_host: Option<String>,
    pub target_port: Option<u16>,
    pub state: TunnelState,
    pub active_conns: u64,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
    pub last_error: Option<String>,
}

struct ActiveTunnel {
    kind: TunnelKind,
    bind_host: String,
    bind_port: u16,
    target_host: Option<String>,
    target_port: Option<u16>,
    state: TunnelState,
    last_error: Option<String>,
    counters: Arc<TunnelCounters>,
    cancel_tx: Option<oneshot::Sender<()>>,
    remote_cleanup: Option<(Arc<SshConnection>, String, u32)>,
}

impl ActiveTunnel {
    fn snapshot(&self, id: &str) -> TunnelStatus {
        TunnelStatus {
            id: id.to_owned(),
            kind: self.kind,
            bind_host: self.bind_host.clone(),
            bind_port: self.bind_port,
            target_host: self.target_host.clone(),
            target_port: self.target_port,
            state: self.state,
            active_conns: self.counters.active_conns.load(Ordering::Relaxed),
            bytes_tx: self.counters.bytes_tx.load(Ordering::Relaxed),
            bytes_rx: self.counters.bytes_rx.load(Ordering::Relaxed),
            last_error: self.last_error.clone(),
        }
    }
}

/// Manages active `-L`, `-R`, and `-D` tunnels across SSH connections.
#[derive(Clone, Default)]
pub struct TunnelManager {
    inner: Arc<Mutex<HashMap<String, ActiveTunnel>>>,
}

impl std::fmt::Debug for TunnelManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TunnelManager")
            .field("count", &self.inner.lock().len())
            .finish()
    }
}

impl TunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a port-forwarding tunnel on `conn` and return its active [`TunnelStatus`].
    pub async fn start(&self, conn: Arc<SshConnection>, spec: TunnelSpec) -> Result<TunnelStatus, ConnError> {
        let id = spec.id().to_owned();
        if self.inner.lock().contains_key(&id) {
            return Err(ConnError::Tunnel(format!("tunnel {id:?} is already active")));
        }

        match spec {
            TunnelSpec::Local {
                id,
                bind_host,
                bind_port,
                target_host,
                target_port,
            } => {
                let bind = if bind_host.is_empty() {
                    "127.0.0.1".to_string()
                } else {
                    bind_host
                };
                let listener = TcpListener::bind((bind.as_str(), bind_port))
                    .await
                    .map_err(|e| ConnError::Tunnel(format!("bind {bind}:{bind_port} failed: {e}")))?;
                let actual_port = listener
                    .local_addr()
                    .map_err(|e| ConnError::Tunnel(e.to_string()))?
                    .port();
                let counters = Arc::new(TunnelCounters::default());
                let (cancel_tx, mut cancel_rx) = oneshot::channel();
                let task_counters = Arc::clone(&counters);
                let task_target_host = target_host.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            _ = &mut cancel_rx => break,
                            accepted = listener.accept() => {
                                let Ok((mut stream, peer)) = accepted else { break };
                                let c = Arc::clone(&conn);
                                let th = task_target_host.clone();
                                let cnt = Arc::clone(&task_counters);
                                tokio::spawn(async move {
                                    let orig_ip = peer.ip().to_string();
                                    let orig_port = peer.port();
                                    let Ok(ch) = c.open_direct_tcpip(&th, target_port, &orig_ip, orig_port).await else {
                                        return;
                                    };
                                    cnt.active_conns.fetch_add(1, Ordering::Relaxed);
                                    let mut ssh_stream = ch.into_stream();
                                    if let Ok((tx, rx)) = tokio::io::copy_bidirectional(&mut stream, &mut ssh_stream).await {
                                        cnt.bytes_tx.fetch_add(tx, Ordering::Relaxed);
                                        cnt.bytes_rx.fetch_add(rx, Ordering::Relaxed);
                                    }
                                    cnt.active_conns.fetch_sub(1, Ordering::Relaxed);
                                });
                            }
                        }
                    }
                });

                let entry = ActiveTunnel {
                    kind: TunnelKind::Local,
                    bind_host: bind,
                    bind_port: actual_port,
                    target_host: Some(target_host),
                    target_port: Some(target_port),
                    state: TunnelState::Active,
                    last_error: None,
                    counters,
                    cancel_tx: Some(cancel_tx),
                    remote_cleanup: None,
                };
                let status = entry.snapshot(&id);
                self.inner.lock().insert(id, entry);
                Ok(status)
            }

            TunnelSpec::Remote {
                id,
                bind_host,
                bind_port,
                target_host,
                target_port,
            } => {
                let bind = if bind_host.is_empty() {
                    "127.0.0.1".to_string()
                } else {
                    bind_host
                };
                let counters = Arc::new(TunnelCounters::default());
                let bound_port = conn.request_tcpip_forward(&bind, u32::from(bind_port)).await?;
                let effective_port = if bound_port != 0 {
                    bound_port
                } else {
                    u32::from(bind_port)
                };
                conn.remote_forwards().insert(
                    effective_port,
                    RemoteForwardBinding {
                        target_host: target_host.clone(),
                        target_port,
                        counters: Arc::clone(&counters),
                    },
                );
                let entry = ActiveTunnel {
                    kind: TunnelKind::Remote,
                    bind_host: bind.clone(),
                    bind_port: u16::try_from(effective_port).unwrap_or(bind_port),
                    target_host: Some(target_host),
                    target_port: Some(target_port),
                    state: TunnelState::Active,
                    last_error: None,
                    counters,
                    cancel_tx: None,
                    remote_cleanup: Some((conn, bind, effective_port)),
                };
                let status = entry.snapshot(&id);
                self.inner.lock().insert(id, entry);
                Ok(status)
            }

            TunnelSpec::Dynamic {
                id,
                bind_host,
                bind_port,
            } => {
                let bind = if bind_host.is_empty() {
                    "127.0.0.1".to_string()
                } else {
                    bind_host
                };
                let listener = TcpListener::bind((bind.as_str(), bind_port))
                    .await
                    .map_err(|e| ConnError::Tunnel(format!("bind {bind}:{bind_port} failed: {e}")))?;
                let actual_port = listener
                    .local_addr()
                    .map_err(|e| ConnError::Tunnel(e.to_string()))?
                    .port();
                let counters = Arc::new(TunnelCounters::default());
                let (cancel_tx, mut cancel_rx) = oneshot::channel();
                let task_counters = Arc::clone(&counters);
                tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            _ = &mut cancel_rx => break,
                            accepted = listener.accept() => {
                                let Ok((stream, peer)) = accepted else { break };
                                let c = Arc::clone(&conn);
                                let cnt = Arc::clone(&task_counters);
                                tokio::spawn(async move {
                                    let _ = serve_socks5_client(stream, peer, c, cnt).await;
                                });
                            }
                        }
                    }
                });

                let entry = ActiveTunnel {
                    kind: TunnelKind::Dynamic,
                    bind_host: bind,
                    bind_port: actual_port,
                    target_host: None,
                    target_port: None,
                    state: TunnelState::Active,
                    last_error: None,
                    counters,
                    cancel_tx: Some(cancel_tx),
                    remote_cleanup: None,
                };
                let status = entry.snapshot(&id);
                self.inner.lock().insert(id, entry);
                Ok(status)
            }
        }
    }

    /// Stop one tunnel by ID (cancelling listeners and remote forwards cleanly).
    pub async fn stop(&self, id: &str) -> Result<(), ConnError> {
        let removed = self.inner.lock().remove(id);
        let Some(mut entry) = removed else {
            return Ok(());
        };
        if let Some(tx) = entry.cancel_tx.take() {
            let _ = tx.send(());
        }
        if let Some((conn, bind_host, port)) = entry.remote_cleanup.take() {
            conn.remote_forwards().remove(port);
            let _ = conn.cancel_tcpip_forward(&bind_host, port).await;
        }
        Ok(())
    }

    /// Stop every active tunnel.
    pub async fn stop_all(&self) {
        let ids: Vec<String> = self.inner.lock().keys().cloned().collect();
        for id in ids {
            let _ = self.stop(&id).await;
        }
    }

    /// Snapshot status for every active tunnel.
    pub fn list(&self) -> Vec<TunnelStatus> {
        let map = self.inner.lock();
        let mut out: Vec<TunnelStatus> = map.iter().map(|(k, v)| v.snapshot(k)).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Snapshot status for a specific tunnel.
    pub fn status(&self, id: &str) -> Option<TunnelStatus> {
        self.inner.lock().get(id).map(|v| v.snapshot(id))
    }
}

/// Minimal RFC 1928 SOCKS5 CONNECT handler for `-D` Dynamic Port Forwarding.
async fn serve_socks5_client(
    mut client: TcpStream,
    peer: std::net::SocketAddr,
    conn: Arc<SshConnection>,
    counters: Arc<TunnelCounters>,
) -> Result<(), ConnError> {
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 0x05 {
        return Err(ConnError::Tunnel("not socks5".into()));
    }
    let mut methods = vec![0u8; usize::from(head[1])];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&0x00) {
        let _ = client.write_all(&[0x05, 0xff]).await;
        return Err(ConnError::Tunnel(
            "socks5 client requires unsupported auth".into(),
        ));
    }
    client.write_all(&[0x05, 0x00]).await?;

    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 0x05 || req[1] != 0x01 {
        let _ = client
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await;
        return Err(ConnError::Tunnel("unsupported socks5 command".into()));
    }
    let dst_host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            client.read_exact(&mut ip).await?;
            Ipv4Addr::from(ip).to_string()
        }
        0x03 => {
            let mut l = [0u8; 1];
            client.read_exact(&mut l).await?;
            let mut name = vec![0u8; usize::from(l[0])];
            client.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| ConnError::Tunnel("invalid domain utf8".into()))?
        }
        0x04 => {
            let mut ip = [0u8; 16];
            client.read_exact(&mut ip).await?;
            Ipv6Addr::from(ip).to_string()
        }
        _ => {
            let _ = client
                .write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err(ConnError::Tunnel("unsupported socks5 atyp".into()));
        }
    };
    let mut port_buf = [0u8; 2];
    client.read_exact(&mut port_buf).await?;
    let dst_port = u16::from_be_bytes(port_buf);

    let channel = match conn
        .open_direct_tcpip(&dst_host, dst_port, &peer.ip().to_string(), peer.port())
        .await
    {
        Ok(ch) => ch,
        Err(e) => {
            let _ = client
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err(e);
        }
    };

    // Success reply (REP = 0x00, bound 0.0.0.0:0)
    client
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;
    counters.active_conns.fetch_add(1, Ordering::Relaxed);
    let mut ssh_stream = channel.into_stream();
    if let Ok((tx, rx)) = tokio::io::copy_bidirectional(&mut client, &mut ssh_stream).await {
        counters.bytes_tx.fetch_add(tx, Ordering::Relaxed);
        counters.bytes_rx.fetch_add(rx, Ordering::Relaxed);
    }
    counters.active_conns.fetch_sub(1, Ordering::Relaxed);
    Ok(())
}
