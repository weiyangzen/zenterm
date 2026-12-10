//! The russh client handler: strict host-key verification (before any
//! authentication), agent-forwarding channel policy, and remote port-forward
//! (`-R`) incoming channel dispatch.
use crate::error::ConnError;
use crate::known_hosts::{HostKeyVerdict, KnownHosts, fingerprint_sha256};
use parking_lot::Mutex;
use russh::client::{self, ChannelOpenHandle, Msg, Session};
use russh::keys::{PublicKey, PublicKeyOrCertificate};
use russh::{Channel, ChannelOpenFailure};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use zenterm_view_api::KeyboardPrompt;

/// Asks the user whether to trust a host that is not in `known_hosts`
/// (trust-on-first-use). Called from a blocking thread; may block on UI.
pub trait HostKeyPrompt: Send + Sync {
    /// Return `true` to trust and remember the key, `false` to abort the connection.
    fn confirm_unknown(&self, host: &str, port: u16, fingerprint: &str) -> bool;
}

/// Asks the user to respond to an RFC 4256 `keyboard-interactive` challenge (2FA / OTP / PAM).
pub trait InteractiveAuthPrompt: Send + Sync {
    /// Return `Some(responses)` matching `prompts.len()`, or `None` to cancel auth.
    fn respond(&self, name: &str, instructions: &str, prompts: &[KeyboardPrompt]) -> Option<Vec<String>>;
}

/// Asks the user for a password interactively during SSH authentication (`PLT-017`).
pub trait PasswordAuthPrompt: Send + Sync {
    /// Return `Some(secret)` or `None` if the user cancelled.
    fn prompt_password(&self, host: &str, user: &str) -> Option<secrecy::SecretString>;
}

/// Asks the user for a private-key passphrase interactively (`PLT-017`).
pub trait PassphraseAuthPrompt: Send + Sync {
    /// Return `Some(passphrase)` or `None` if the user cancelled.
    fn prompt_passphrase(&self, key_path: &str) -> Option<secrecy::SecretString>;
}

/// A prompt that never trusts unknown hosts (strict mode / non-interactive use).
#[derive(Clone, Copy, Debug, Default)]
pub struct RejectUnknownHosts;

impl HostKeyPrompt for RejectUnknownHosts {
    fn confirm_unknown(&self, _host: &str, _port: u16, _fingerprint: &str) -> bool {
        false
    }
}

/// Live traffic counters shared between [`ClientHandler`] and [`crate::TunnelManager`].
#[derive(Debug, Default)]
pub struct TunnelCounters {
    pub active_conns: AtomicU64,
    pub bytes_tx: AtomicU64,
    pub bytes_rx: AtomicU64,
}

#[derive(Clone, Debug)]
pub(crate) struct RemoteForwardBinding {
    pub target_host: String,
    pub target_port: u16,
    pub counters: Arc<TunnelCounters>,
}

/// Shared registry mapping remote forwarded `(bind_host, bind_port)` to local targets (`-R`).
#[derive(Clone, Debug, Default)]
pub(crate) struct RemoteForwardRegistry {
    by_port: Arc<Mutex<HashMap<u32, RemoteForwardBinding>>>,
}

impl RemoteForwardRegistry {
    pub(crate) fn insert(&self, port: u32, binding: RemoteForwardBinding) {
        self.by_port.lock().insert(port, binding);
    }

    pub(crate) fn remove(&self, port: u32) -> Option<RemoteForwardBinding> {
        self.by_port.lock().remove(&port)
    }

    pub(crate) fn get(&self, port: u32) -> Option<RemoteForwardBinding> {
        self.by_port.lock().get(&port).cloned()
    }
}

pub(crate) struct ClientHandler {
    host: String,
    port: u16,
    known_hosts: PathBuf,
    prompt: Arc<dyn HostKeyPrompt>,
    agent_forwarding: bool,
    /// Key accepted for this session; re-keys must present the same key.
    pinned: Option<PublicKey>,
    /// Fired once the transport reaches host-key verification (ends the
    /// connect-timeout phase so a human prompt is never cut short).
    reached_host_key: Option<oneshot::Sender<()>>,
    /// Registered `-R` remote port-forward local targets.
    remote_forwards: RemoteForwardRegistry,
}

impl ClientHandler {
    pub(crate) fn new(
        host: String,
        port: u16,
        known_hosts: PathBuf,
        prompt: Arc<dyn HostKeyPrompt>,
        agent_forwarding: bool,
        reached_host_key: oneshot::Sender<()>,
        remote_forwards: RemoteForwardRegistry,
    ) -> Self {
        Self {
            host,
            port,
            known_hosts,
            prompt,
            agent_forwarding,
            pinned: None,
            reached_host_key: Some(reached_host_key),
            remote_forwards,
        }
    }

    fn mismatch(&self, expected: Option<String>, presented: String) -> ConnError {
        tracing::error!(
            host = %self.host,
            port = self.port,
            presented = %presented,
            expected = ?expected,
            "host key verification failed; refusing to authenticate"
        );
        ConnError::HostKeyMismatch {
            host: self.host.clone(),
            port: self.port,
            expected_fingerprint: expected,
            presented_fingerprint: presented,
        }
    }

    /// Decide whether `key` is trusted. `Ok(())` accepts; any `Err` aborts the
    /// handshake before user authentication starts.
    async fn verify(&mut self, key: PublicKey) -> Result<(), ConnError> {
        let presented = fingerprint_sha256(&key);
        if let Some(pinned) = &self.pinned {
            if pinned.key_data() == key.key_data() {
                return Ok(());
            }
            let expected = fingerprint_sha256(pinned);
            return Err(self.mismatch(Some(expected), presented));
        }
        let path = self.known_hosts.clone();
        let db = tokio::task::spawn_blocking(move || KnownHosts::load(&path))
            .await
            .map_err(|e| ConnError::KnownHosts(e.to_string()))?
            .map_err(|e| ConnError::KnownHosts(e.to_string()))?;
        match db.verify(&self.host, self.port, &key) {
            HostKeyVerdict::Trusted => {}
            HostKeyVerdict::Mismatch {
                expected_fingerprint,
                presented_fingerprint,
            } => return Err(self.mismatch(Some(expected_fingerprint), presented_fingerprint)),
            HostKeyVerdict::Revoked => return Err(self.mismatch(None, presented)),
            HostKeyVerdict::Unknown => self.trust_on_first_use(&key, presented).await?,
        }
        self.pinned = Some(key);
        Ok(())
    }

    async fn trust_on_first_use(&self, key: &PublicKey, fp: String) -> Result<(), ConnError> {
        let (prompt, host, port) = (self.prompt.clone(), self.host.clone(), self.port);
        let fp_for_prompt = fp.clone();
        let accepted =
            tokio::task::spawn_blocking(move || prompt.confirm_unknown(&host, port, &fp_for_prompt))
                .await
                .unwrap_or(false);
        if !accepted {
            tracing::info!(host = %self.host, port = self.port, fingerprint = %fp, "unknown host key rejected");
            return Err(ConnError::HostKeyRejected {
                host: self.host.clone(),
                port: self.port,
                fingerprint: fp,
            });
        }
        let (path, host, port, key) = (
            self.known_hosts.clone(),
            self.host.clone(),
            self.port,
            key.clone(),
        );
        match tokio::task::spawn_blocking(move || KnownHosts::append(&path, &host, port, &key)).await {
            Ok(Ok(())) => {
                tracing::info!(host = %self.host, port = self.port, fingerprint = %fp, "host key added to known_hosts");
            }
            Ok(Err(e)) => {
                tracing::warn!(host = %self.host, error = %e, "accepted host key could not be saved");
            }
            Err(e) => {
                tracing::warn!(host = %self.host, error = %e, "accepted host key could not be saved");
            }
        }
        Ok(())
    }
}

impl client::Handler for ClientHandler {
    type Error = ConnError;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        if let Some(tx) = self.reached_host_key.take() {
            let _ = tx.send(());
        }
        let key = match server_public_key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            // @cert-authority is not supported: a host certificate is only trusted
            // if its underlying key is pinned in known_hosts.
            PublicKeyOrCertificate::Certificate(cert) => PublicKey::from(cert.public_key().clone()),
        };
        self.verify(key).await?;
        Ok(true)
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.agent_forwarding {
            tracing::warn!(host = %self.host, "server opened an agent channel without agent forwarding enabled; rejecting");
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        }
        bridge_agent(channel, reply).await;
        Ok(())
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<Msg>,
        _connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let Some(binding) = self.remote_forwards.get(connected_port) else {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        match TcpStream::connect((binding.target_host.as_str(), binding.target_port)).await {
            Ok(mut local_stream) => {
                reply.accept().await;
                let counters = Arc::clone(&binding.counters);
                counters.active_conns.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(async move {
                    let mut ssh_stream = channel.into_stream();
                    if let Ok((from_ssh, to_ssh)) =
                        tokio::io::copy_bidirectional(&mut ssh_stream, &mut local_stream).await
                    {
                        counters.bytes_rx.fetch_add(from_ssh, Ordering::Relaxed);
                        counters.bytes_tx.fetch_add(to_ssh, Ordering::Relaxed);
                    }
                    counters.active_conns.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Err(e) => {
                tracing::debug!(error = %e, port = connected_port, "remote forward local target unreachable");
                reply.reject(ChannelOpenFailure::ConnectFailed).await;
            }
        }
        Ok(())
    }
}

/// Pipe a server-initiated agent channel to the local agent (`SSH_AUTH_SOCK`).
#[cfg(unix)]
async fn bridge_agent(channel: Channel<Msg>, reply: ChannelOpenHandle) {
    let Some(sock) = std::env::var_os("SSH_AUTH_SOCK") else {
        reply.reject(ChannelOpenFailure::ConnectFailed).await;
        return;
    };
    match tokio::net::UnixStream::connect(&sock).await {
        Ok(mut agent) => {
            reply.accept().await;
            tokio::spawn(async move {
                let mut stream = channel.into_stream();
                if let Err(e) = tokio::io::copy_bidirectional(&mut stream, &mut agent).await {
                    tracing::debug!(error = %e, "agent forwarding channel ended");
                }
            });
        }
        Err(e) => {
            tracing::warn!(error = %e, "local ssh agent unreachable");
            reply.reject(ChannelOpenFailure::ConnectFailed).await;
        }
    }
}

/// Pipe a server-initiated agent channel to the local Windows OpenSSH agent named pipe
/// (`SSH_AUTH_SOCK`, defaulting to `\\.\pipe\openssh-ssh-agent`).
#[cfg(windows)]
async fn bridge_agent(channel: Channel<Msg>, reply: ChannelOpenHandle) {
    let pipe = std::env::var_os("SSH_AUTH_SOCK")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| std::ffi::OsString::from(r"\\.\pipe\openssh-ssh-agent"));
    match tokio::net::windows::named_pipe::ClientOptions::new().open(&pipe) {
        Ok(mut agent) => {
            reply.accept().await;
            tokio::spawn(async move {
                let mut stream = channel.into_stream();
                if let Err(e) = tokio::io::copy_bidirectional(&mut stream, &mut agent).await {
                    tracing::debug!(error = %e, "agent forwarding channel ended");
                }
            });
        }
        Err(e) => {
            tracing::warn!(error = %e, "local ssh agent unreachable");
            reply.reject(ChannelOpenFailure::ConnectFailed).await;
        }
    }
}

#[cfg(not(any(unix, windows)))]
async fn bridge_agent(_channel: Channel<Msg>, reply: ChannelOpenHandle) {
    reply.reject(ChannelOpenFailure::ConnectFailed).await;
}
