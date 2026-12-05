//! The russh client handler: strict host-key verification (before any
//! authentication) and agent-forwarding channel policy.

use crate::error::ConnError;
use crate::known_hosts::{HostKeyVerdict, KnownHosts, fingerprint_sha256};
use russh::client::{self, ChannelOpenHandle, Msg, Session};
use russh::keys::{PublicKey, PublicKeyOrCertificate};
use russh::{Channel, ChannelOpenFailure};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::oneshot;

/// Asks the user whether to trust a host that is not in `known_hosts`
/// (trust-on-first-use). Called from a blocking thread; may block on UI.
pub trait HostKeyPrompt: Send + Sync {
    /// Return `true` to trust and remember the key, `false` to abort the connection.
    fn confirm_unknown(&self, host: &str, port: u16, fingerprint: &str) -> bool;
}

/// A prompt that never trusts unknown hosts (strict mode / non-interactive use).
#[derive(Clone, Copy, Debug, Default)]
pub struct RejectUnknownHosts;

impl HostKeyPrompt for RejectUnknownHosts {
    fn confirm_unknown(&self, _host: &str, _port: u16, _fingerprint: &str) -> bool {
        false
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
}

impl ClientHandler {
    pub(crate) fn new(
        host: String,
        port: u16,
        known_hosts: PathBuf,
        prompt: Arc<dyn HostKeyPrompt>,
        agent_forwarding: bool,
        reached_host_key: oneshot::Sender<()>,
    ) -> Self {
        Self {
            host,
            port,
            known_hosts,
            prompt,
            agent_forwarding,
            pinned: None,
            reached_host_key: Some(reached_host_key),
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
            // The user explicitly trusted the key: keep this session (pinned in
            // memory) but surface that it was not persisted.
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

#[cfg(not(unix))]
async fn bridge_agent(_channel: Channel<Msg>, reply: ChannelOpenHandle) {
    reply.reject(ChannelOpenFailure::ConnectFailed).await;
}
