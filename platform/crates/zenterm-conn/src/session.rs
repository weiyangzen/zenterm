//! `SshConnection`: connect (strict host key → auth), exec, PTY shell, SFTP.

use crate::error::ConnError;
use crate::handler::{ClientHandler, HostKeyPrompt};
use crate::ssh_config::SshTarget;
use russh::client::{self, Handle, Msg};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg};
use russh::{Channel, ChannelMsg, Disconnect};
use secrecy::{ExposeSecret, SecretString};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;
use zenterm_view_api::ConnectionRef;

/// Upper bound on buffered `exec` output per stream.
pub const MAX_EXEC_OUTPUT: usize = 64 * 1024 * 1024;

/// Connection policy.
#[derive(Clone, Debug)]
pub struct ConnOptions {
    /// `known_hosts` file consulted (and appended to on TOFU acceptance).
    pub known_hosts: PathBuf,
    /// Request SSH agent forwarding for interactive shells. Default `false`.
    pub agent_forwarding: bool,
    /// Keepalive interval; `Duration::ZERO` disables keepalives.
    pub keepalive: Duration,
    /// Deadline for TCP connect + protocol handshake (and, separately, for
    /// authentication). Time spent in the TOFU prompt is not counted.
    pub connect_timeout: Duration,
}

impl Default for ConnOptions {
    fn default() -> Self {
        Self {
            known_hosts: dirs::home_dir()
                .unwrap_or_default()
                .join(".ssh")
                .join("known_hosts"),
            agent_forwarding: false,
            keepalive: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(15),
        }
    }
}

/// Credentials. Secrets are wrapped in [`SecretString`] and never logged.
#[derive(Debug)]
pub enum Auth {
    /// Password authentication.
    Password(SecretString),
    /// Public-key authentication with a private key file.
    KeyFile {
        /// Path to the private key (OpenSSH, PEM or PPK).
        path: PathBuf,
        /// Passphrase for encrypted keys.
        passphrase: Option<SecretString>,
    },
    /// Public-key authentication through the local SSH agent (`SSH_AUTH_SOCK`).
    Agent,
}

/// Result of a non-interactive remote command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecOutput {
    /// Captured standard output.
    pub stdout: Vec<u8>,
    /// Captured standard error.
    pub stderr: Vec<u8>,
    /// Exit status, if the server reported one (absent when killed by a signal).
    pub exit_status: Option<u32>,
}

/// Event read from a [`RemotePty`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PtyEvent {
    /// Terminal output.
    Data(Vec<u8>),
    /// The remote process exited with this status.
    Exit(u32),
    /// The remote side will send no more data.
    Eof,
}

/// An interactive remote shell on a server-side PTY.
pub struct RemotePty {
    channel: Channel<Msg>,
}

impl RemotePty {
    /// Send keyboard input.
    pub async fn write(&self, data: &[u8]) -> Result<(), ConnError> {
        Ok(self.channel.data_bytes(data.to_vec()).await?)
    }

    /// Notify the server of a terminal size change.
    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), ConnError> {
        Ok(self
            .channel
            .window_change(u32::from(cols), u32::from(rows), 0, 0)
            .await?)
    }

    /// Next output/exit event; `None` once the channel is closed.
    pub async fn next_event(&mut self) -> Option<PtyEvent> {
        loop {
            match self.channel.wait().await? {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    return Some(PtyEvent::Data(data.to_vec()));
                }
                ChannelMsg::ExitStatus { exit_status } => return Some(PtyEvent::Exit(exit_status)),
                ChannelMsg::Eof => return Some(PtyEvent::Eof),
                ChannelMsg::Close => return None,
                _ => {}
            }
        }
    }

    /// Close the channel (hangs up the remote shell).
    pub async fn close(&self) -> Result<(), ConnError> {
        Ok(self.channel.close().await?)
    }

    /// Escape hatch: the underlying russh channel.
    pub fn into_channel(self) -> Channel<Msg> {
        self.channel
    }
}

/// An authenticated, multiplexed SSH connection.
pub struct SshConnection {
    handle: Handle<ClientHandler>,
    target: SshTarget,
    agent_forwarding: bool,
}

fn validate_target(t: &SshTarget) -> Result<(), ConnError> {
    let bad = |s: &str| {
        s.is_empty() || s.starts_with('-') || s.chars().any(|c| c.is_whitespace() || c.is_control())
    };
    if bad(&t.hostname) {
        return Err(ConnError::InvalidTarget("host name".into()));
    }
    if bad(&t.user) {
        return Err(ConnError::InvalidTarget("user name".into()));
    }
    if t.port == 0 {
        return Err(ConnError::InvalidTarget("port 0".into()));
    }
    Ok(())
}

impl SshConnection {
    /// Connect to `target`, verify the host key against `opts.known_hosts`
    /// (fail closed: mismatch/revoked → [`ConnError::HostKeyMismatch`] before any
    /// credential is sent; unknown → `prompt`, appended on accept, else
    /// [`ConnError::HostKeyRejected`]), then authenticate with `auth`.
    pub async fn connect(
        target: &SshTarget,
        auth: Auth,
        opts: &ConnOptions,
        prompt: Arc<dyn HostKeyPrompt>,
    ) -> Result<SshConnection, ConnError> {
        validate_target(target)?;
        let config = client::Config {
            keepalive_interval: (!opts.keepalive.is_zero()).then_some(opts.keepalive),
            keepalive_max: 3,
            inactivity_timeout: None,
            nodelay: true,
            ..Default::default()
        };
        let (reached_tx, reached_rx) = oneshot::channel();
        let handler = ClientHandler::new(
            target.hostname.clone(),
            target.port,
            opts.known_hosts.clone(),
            prompt,
            opts.agent_forwarding,
            reached_tx,
        );
        tracing::debug!(host = %target.hostname, port = target.port, "ssh connect");
        let connecting = client::connect(Arc::new(config), (target.hostname.as_str(), target.port), handler);
        tokio::pin!(connecting);
        // Phase 1 (bounded): TCP + version exchange + key exchange up to host-key
        // verification. Phase 2 (unbounded): the TOFU prompt waits for the user.
        let early = tokio::select! {
            r = &mut connecting => Some(r),
            _ = reached_rx => None,
            _ = tokio::time::sleep(opts.connect_timeout) => return Err(ConnError::Timeout),
        };
        let mut handle = match early {
            Some(r) => r?,
            None => connecting.await?,
        };
        match tokio::time::timeout(
            opts.connect_timeout,
            authenticate(&mut handle, &target.user, auth),
        )
        .await
        {
            Ok(Ok(true)) => {}
            Ok(Ok(false)) => {
                let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
                return Err(ConnError::AuthFailed {
                    user: target.user.clone(),
                });
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err(ConnError::Timeout),
        }
        tracing::info!(host = %target.hostname, port = target.port, user = %target.user, "ssh connected");
        Ok(SshConnection {
            handle,
            target: target.clone(),
            agent_forwarding: opts.agent_forwarding,
        })
    }

    /// The target this connection was opened for.
    pub fn target(&self) -> &SshTarget {
        &self.target
    }

    /// Shared connection identity (`ssh://user@host:port`).
    pub fn connection_ref(&self) -> ConnectionRef {
        self.target.connection_ref()
    }

    /// `true` once the transport has closed (callers should reconnect).
    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    /// Run `cmd` without a PTY and collect its output.
    pub async fn exec(&self, cmd: &str) -> Result<ExecOutput, ConnError> {
        let mut ch = self.handle.channel_open_session().await?;
        ch.exec(true, cmd).await?;
        let mut out = ExecOutput::default();
        while let Some(msg) = ch.wait().await {
            match msg {
                ChannelMsg::Data { data } => push_capped(&mut out.stdout, &data)?,
                ChannelMsg::ExtendedData { data, ext: 1 } => push_capped(&mut out.stderr, &data)?,
                ChannelMsg::ExitStatus { exit_status } => out.exit_status = Some(exit_status),
                ChannelMsg::Failure => {
                    return Err(ConnError::Channel("exec request refused".into()));
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// Open an interactive login shell on a remote PTY of `cols`×`rows`.
    /// `env` is sent as `env` requests (subject to the server's `AcceptEnv`).
    pub async fn open_shell(
        &self,
        cols: u16,
        rows: u16,
        env: &[(String, String)],
    ) -> Result<RemotePty, ConnError> {
        let channel = self.handle.channel_open_session().await?;
        // Agent forwarding is only ever requested when explicitly enabled.
        if self.agent_forwarding {
            channel.agent_forward(false).await?;
        }
        for (k, v) in env {
            channel.set_env(false, k.as_str(), v.as_str()).await?;
        }
        channel
            .request_pty(
                false,
                "xterm-256color",
                u32::from(cols),
                u32::from(rows),
                0,
                0,
                &[],
            )
            .await?;
        channel.request_shell(true).await?;
        Ok(RemotePty { channel })
    }

    /// Open the `sftp` subsystem on a new channel.
    pub async fn sftp(&self) -> Result<russh_sftp::client::SftpSession, ConnError> {
        let channel = self.handle.channel_open_session().await?;
        channel.request_subsystem(true, "sftp").await?;
        russh_sftp::client::SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| ConnError::Sftp(e.to_string()))
    }

    /// Politely close the connection.
    pub async fn disconnect(&self) -> Result<(), ConnError> {
        Ok(self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await?)
    }
}

fn push_capped(buf: &mut Vec<u8>, data: &[u8]) -> Result<(), ConnError> {
    if buf.len() + data.len() > MAX_EXEC_OUTPUT {
        return Err(ConnError::Channel("exec output exceeds limit".into()));
    }
    buf.extend_from_slice(data);
    Ok(())
}

/// Returns `Ok(false)` when the server rejected the credentials.
async fn authenticate(handle: &mut Handle<ClientHandler>, user: &str, auth: Auth) -> Result<bool, ConnError> {
    match auth {
        Auth::Password(pw) => Ok(handle
            .authenticate_password(user, pw.expose_secret())
            .await?
            .success()),
        Auth::KeyFile { path, passphrase } => {
            let key = tokio::task::spawn_blocking(move || {
                russh::keys::load_secret_key(&path, passphrase.as_ref().map(|p| p.expose_secret()))
            })
            .await
            .map_err(|e| ConnError::Key(e.to_string()))?
            .map_err(|e| ConnError::Key(e.to_string()))?;
            let hash = rsa_hash(handle).await?;
            let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
            Ok(handle.authenticate_publickey(user, key).await?.success())
        }
        Auth::Agent => authenticate_agent(handle, user).await,
    }
}

async fn rsa_hash(handle: &Handle<ClientHandler>) -> Result<Option<HashAlg>, ConnError> {
    Ok(handle.best_supported_rsa_hash().await?.flatten())
}

#[cfg(unix)]
async fn authenticate_agent(handle: &mut Handle<ClientHandler>, user: &str) -> Result<bool, ConnError> {
    let mut agent = russh::keys::agent::client::AgentClient::connect_env()
        .await
        .map_err(|e| ConnError::Agent(e.to_string()))?;
    let identities = agent
        .request_identities()
        .await
        .map_err(|e| ConnError::Agent(e.to_string()))?;
    let hash = rsa_hash(handle).await?;
    for id in identities {
        let key = id.public_key().into_owned();
        let hash_alg = key.algorithm().is_rsa().then_some(hash).flatten();
        match handle
            .authenticate_publickey_with(user, key, hash_alg, &mut agent)
            .await
        {
            Ok(r) if r.success() => return Ok(true),
            Ok(_) => {}
            Err(e) => tracing::debug!(error = %e, "agent identity failed"),
        }
    }
    Ok(false)
}

#[cfg(not(unix))]
async fn authenticate_agent(_handle: &mut Handle<ClientHandler>, _user: &str) -> Result<bool, ConnError> {
    Err(ConnError::Unsupported(
        "ssh agent authentication on this platform".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_fail_safe() {
        let o = ConnOptions::default();
        assert!(!o.agent_forwarding);
        assert!(o.known_hosts.ends_with(".ssh/known_hosts"));
        assert!(!o.keepalive.is_zero());
    }

    #[test]
    fn rejects_option_like_targets() {
        let mut t = SshTarget::new("-oProxyCommand=evil");
        t.user = "u".into();
        assert!(matches!(validate_target(&t), Err(ConnError::InvalidTarget(_))));
        let mut t = SshTarget::new("ok");
        t.user = "bad user".into();
        assert!(validate_target(&t).is_err());
        t.user = "good".into();
        assert!(validate_target(&t).is_ok());
    }

    #[test]
    fn exec_output_is_capped() {
        let mut b = vec![0u8; MAX_EXEC_OUTPUT - 1];
        assert!(push_capped(&mut b, b"x").is_ok());
        assert!(push_capped(&mut b, b"y").is_err());
    }
}
