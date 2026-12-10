//! `SshConnection`: connect (strict host key → auth chain / 2FA / cert / FIDO2),
//! multi-hop Jump Hosts (`connect_chain`), HTTP/SOCKS5 proxies, exec, PTY shell,
//! SFTP, and direct/remote TCP forwarding (`V15` §2.2, `DEC-12`).
use crate::error::ConnError;
use crate::handler::{
    ClientHandler, HostKeyPrompt, InteractiveAuthPrompt, PassphraseAuthPrompt, PasswordAuthPrompt,
    RemoteForwardRegistry,
};
use crate::proxy::{ProxyConfig, connect_via_proxy};
use crate::ssh_config::SshTarget;
use russh::client::{self, Handle, KeyboardInteractiveAuthResponse, Msg};
use russh::keys::{Certificate, HashAlg, PrivateKeyWithHashAlg};
use russh::{Channel, ChannelMsg, Disconnect};
use secrecy::{ExposeSecret, SecretString};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use zenterm_view_api::{ConnectionRef, KeyboardPrompt};

/// Upper bound on buffered `exec` output per stream.
pub const MAX_EXEC_OUTPUT: usize = 64 * 1024 * 1024;
/// Maximum jump-host hops in a single SSH chain (`V15` §2.2).
pub const MAX_JUMP_HOPS: usize = 8;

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
    /// Public-key authentication using PEM/OpenSSH private key bytes stored in OS Keychain.
    KeyPem {
        pem: SecretString,
        passphrase: Option<SecretString>,
    },
    /// Keychain-stored PEM/OpenSSH key with interactive passphrase fallback (`PLT-017`, `R2-2`).
    KeyPemWithPrompt {
        pem: SecretString,
        passphrase: Option<SecretString>,
        label: String,
        prompt: Arc<dyn PassphraseAuthPrompt>,
    },
    /// OpenSSH user certificate authentication (`key_path` + `cert_path`).
    Certificate {
        key_path: PathBuf,
        cert_path: PathBuf,
        passphrase: Option<SecretString>,
    },
    /// Public-key authentication through the local SSH agent (`SSH_AUTH_SOCK`,
    /// including FIDO2/SK hardware keys like `sk-ssh-ed25519@openssh.com`).
    Agent,
    /// RFC 4256 `keyboard-interactive` authentication (2FA / TOTP / Duo / PAM).
    KeyboardInteractive(Arc<dyn InteractiveAuthPrompt>),
    /// Interactive password prompt fallback (invoked only if prior methods failed, `PLT-017`).
    PasswordPrompt {
        host: String,
        prompt: Arc<dyn PasswordAuthPrompt>,
    },
    /// Public-key authentication with an interactive passphrase fallback when the key is encrypted.
    KeyFileWithPrompt {
        path: PathBuf,
        passphrase: Option<SecretString>,
        prompt: Arc<dyn PassphraseAuthPrompt>,
    },
    /// Try multiple methods in order, stopping on first success or explicit cancel.
    Chain(Vec<Auth>),
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Auth::Password(_) => f.write_str("Auth::Password(\"••••\")"),
            Auth::KeyFile { path, .. } => f.debug_struct("Auth::KeyFile").field("path", path).finish(),
            Auth::KeyPem { .. } | Auth::KeyPemWithPrompt { .. } => f.write_str("Auth::KeyPem(\"••••\")"),
            Auth::Certificate {
                key_path, cert_path, ..
            } => f
                .debug_struct("Auth::Certificate")
                .field("key_path", key_path)
                .field("cert_path", cert_path)
                .finish(),
            Auth::Agent => f.write_str("Auth::Agent"),
            Auth::KeyboardInteractive(_) => f.write_str("Auth::KeyboardInteractive(..)"),
            Auth::PasswordPrompt { host, .. } => f
                .debug_struct("Auth::PasswordPrompt")
                .field("host", host)
                .finish(),
            Auth::KeyFileWithPrompt { path, .. } => f
                .debug_struct("Auth::KeyFileWithPrompt")
                .field("path", path)
                .finish(),
            Auth::Chain(v) => f.debug_tuple("Auth::Chain").field(&v.len()).finish(),
        }
    }
}

/// One hop in a multi-hop [`SshConnection::connect_chain`] connection.
pub struct SshHop {
    pub target: SshTarget,
    pub auth: Auth,
    pub opts: ConnOptions,
    pub proxy: Option<ProxyConfig>,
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
    remote_forwards: RemoteForwardRegistry,
    /// Keeps intermediate jump-host connections alive while this tunneled session lives.
    _jump_parents: Vec<Arc<SshConnection>>,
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

/// Build an argv-only system `ssh(1)` fallback invocation for exotic `ProxyCommand` /
/// GSSAPI hosts (`DEC-12`). Never invokes a shell; rejects option injection in host/user.
pub fn system_ssh_command(
    target: &SshTarget,
    proxy_jump: &[String],
    proxy_command: Option<&str>,
) -> Result<Vec<String>, ConnError> {
    validate_target(target)?;
    let mut argv = vec!["ssh".to_string()];
    if target.port != 22 {
        argv.push("-p".into());
        argv.push(target.port.to_string());
    }
    if !proxy_jump.is_empty() {
        argv.push("-J".into());
        argv.push(proxy_jump.join(","));
    }
    if let Some(pc) = proxy_command {
        if pc.chars().any(|c| c.is_control()) {
            return Err(ConnError::InvalidTarget(
                "ProxyCommand contains control chars".into(),
            ));
        }
        argv.push("-o".into());
        argv.push(format!("ProxyCommand={pc}"));
    }
    for id in &target.identity_files {
        argv.push("-i".into());
        argv.push(id.to_string_lossy().into_owned());
    }
    argv.push("--".into());
    argv.push(format!("{}@{}", target.user, target.hostname));
    Ok(argv)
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
        Self::connect_with_proxy(target, auth, opts, None, prompt).await
    }

    /// Connect to `target` optionally traversing an HTTP CONNECT or SOCKS5 proxy.
    pub async fn connect_with_proxy(
        target: &SshTarget,
        auth: Auth,
        opts: &ConnOptions,
        proxy: Option<&ProxyConfig>,
        prompt: Arc<dyn HostKeyPrompt>,
    ) -> Result<SshConnection, ConnError> {
        validate_target(target)?;
        let stream = match proxy {
            Some(p) => connect_via_proxy(p, &target.hostname, target.port, opts.connect_timeout).await?,
            None => tokio::time::timeout(
                opts.connect_timeout,
                TcpStream::connect((target.hostname.as_str(), target.port)),
            )
            .await
            .map_err(|_| ConnError::Timeout)??,
        };
        let _ = stream.set_nodelay(true);
        Self::connect_over_stream(target, auth, opts, stream, prompt, Vec::new()).await
    }

    /// Connect through an ordered chain of SSH jump hops `[bastion_0, ..., target]`.
    /// Every hop independently verifies its host key against `known_hosts` (`V15` §1).
    pub async fn connect_chain(
        hops: Vec<SshHop>,
        prompt: Arc<dyn HostKeyPrompt>,
    ) -> Result<SshConnection, ConnError> {
        if hops.is_empty() {
            return Err(ConnError::InvalidTarget("empty jump chain".into()));
        }
        if hops.len() > MAX_JUMP_HOPS {
            return Err(ConnError::InvalidTarget(format!(
                "jump chain length {} exceeds max {MAX_JUMP_HOPS}",
                hops.len()
            )));
        }
        let mut iter = hops.into_iter();
        let first = iter
            .next()
            .ok_or_else(|| ConnError::InvalidTarget("empty".into()))?;
        let mut current = Self::connect_with_proxy(
            &first.target,
            first.auth,
            &first.opts,
            first.proxy.as_ref(),
            Arc::clone(&prompt),
        )
        .await?;
        let mut parents: Vec<Arc<SshConnection>> = Vec::new();
        for hop in iter {
            validate_target(&hop.target)?;
            let parent_arc = Arc::new(current);
            let channel = parent_arc
                .open_direct_tcpip(&hop.target.hostname, hop.target.port, "127.0.0.1", 0)
                .await?;
            parents.push(parent_arc);
            current = Self::connect_over_stream(
                &hop.target,
                hop.auth,
                &hop.opts,
                channel.into_stream(),
                Arc::clone(&prompt),
                parents.clone(),
            )
            .await?;
        }
        Ok(current)
    }

    async fn connect_over_stream<R>(
        target: &SshTarget,
        auth: Auth,
        opts: &ConnOptions,
        stream: R,
        prompt: Arc<dyn HostKeyPrompt>,
        jump_parents: Vec<Arc<SshConnection>>,
    ) -> Result<SshConnection, ConnError>
    where
        R: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        validate_target(target)?;
        let config = client::Config {
            keepalive_interval: (!opts.keepalive.is_zero()).then_some(opts.keepalive),
            keepalive_max: 3,
            inactivity_timeout: None,
            nodelay: true,
            ..Default::default()
        };
        let (reached_tx, reached_rx) = oneshot::channel();
        let remote_forwards = RemoteForwardRegistry::default();
        let handler = ClientHandler::new(
            target.hostname.clone(),
            target.port,
            opts.known_hosts.clone(),
            prompt,
            opts.agent_forwarding,
            reached_tx,
            remote_forwards.clone(),
        );
        tracing::debug!(host = %target.hostname, port = target.port, "ssh connect");
        let connecting = client::connect_stream(Arc::new(config), stream, handler);
        tokio::pin!(connecting);
        let early = tokio::select! {
            r = &mut connecting => Some(r),
            _ = reached_rx => None,
            _ = tokio::time::sleep(opts.connect_timeout) => return Err(ConnError::Timeout),
        };
        let mut handle = match early {
            Some(r) => r?,
            None => connecting.await?,
        };
        // Interactive 2FA prompts can wait for a human; non-interactive auth respects connect_timeout.
        let is_interactive = matches!(&auth, Auth::KeyboardInteractive(_) | Auth::Chain(_));
        let auth_res = if is_interactive {
            authenticate(&mut handle, &target.user, auth).await
        } else {
            tokio::time::timeout(
                opts.connect_timeout,
                authenticate(&mut handle, &target.user, auth),
            )
            .await
            .map_err(|_| ConnError::Timeout)?
        };
        match auth_res {
            Ok(true) => {}
            Ok(false) => {
                let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
                return Err(ConnError::AuthFailed {
                    user: target.user.clone(),
                });
            }
            Err(e) => {
                let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
                return Err(e);
            }
        }
        tracing::info!(host = %target.hostname, port = target.port, user = %target.user, "ssh connected");
        Ok(SshConnection {
            handle,
            target: target.clone(),
            agent_forwarding: opts.agent_forwarding,
            remote_forwards,
            _jump_parents: jump_parents,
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

    /// Open a `direct-tcpip` channel (`-L`, `-D` SOCKS5, and jump-host tunneling).
    pub async fn open_direct_tcpip(
        &self,
        host_to_connect: &str,
        port_to_connect: u16,
        originator_address: &str,
        originator_port: u16,
    ) -> Result<Channel<Msg>, ConnError> {
        Ok(self
            .handle
            .channel_open_direct_tcpip(
                host_to_connect,
                u32::from(port_to_connect),
                originator_address,
                u32::from(originator_port),
            )
            .await?)
    }

    /// Ask the server to listen for remote forwarding (`-R`).
    pub async fn request_tcpip_forward(&self, address: &str, port: u32) -> Result<u32, ConnError> {
        Ok(self.handle.tcpip_forward(address, port).await?)
    }

    /// Cancel a previously requested remote forward (`-R`).
    pub async fn cancel_tcpip_forward(&self, address: &str, port: u32) -> Result<(), ConnError> {
        Ok(self.handle.cancel_tcpip_forward(address, port).await?)
    }

    pub(crate) fn remote_forwards(&self) -> &RemoteForwardRegistry {
        &self.remote_forwards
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
#[allow(clippy::manual_async_fn)]
fn authenticate<'a>(
    handle: &'a mut Handle<ClientHandler>,
    user: &'a str,
    auth: Auth,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<bool, ConnError>> + Send + 'a>> {
    Box::pin(async move {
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
            Auth::KeyPem { pem, passphrase } => {
                let key = tokio::task::spawn_blocking(move || {
                    russh::keys::decode_secret_key(
                        pem.expose_secret(),
                        passphrase.as_ref().map(|p| p.expose_secret()),
                    )
                })
                .await
                .map_err(|e| ConnError::Key(e.to_string()))?
                .map_err(|e| ConnError::Key(e.to_string()))?;
                let hash = rsa_hash(handle).await?;
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                Ok(handle.authenticate_publickey(user, key).await?.success())
            }
            Auth::KeyPemWithPrompt {
                pem,
                passphrase,
                label,
                prompt,
            } => {
                let pem_first = pem.clone();
                let pass_first = passphrase.clone();
                let first = tokio::task::spawn_blocking(move || {
                    russh::keys::decode_secret_key(
                        pem_first.expose_secret(),
                        pass_first.as_ref().map(|p| p.expose_secret()),
                    )
                })
                .await
                .map_err(|e| ConnError::Key(e.to_string()))?;
                let key = match first {
                    Ok(k) => k,
                    Err(_) => {
                        let lbl = label.clone();
                        let pass = tokio::task::spawn_blocking(move || prompt.prompt_passphrase(&lbl))
                            .await
                            .map_err(|_| ConnError::AuthCancelled)?
                            .ok_or(ConnError::AuthCancelled)?;
                        tokio::task::spawn_blocking(move || {
                            russh::keys::decode_secret_key(pem.expose_secret(), Some(pass.expose_secret()))
                        })
                        .await
                        .map_err(|e| ConnError::Key(e.to_string()))?
                        .map_err(|e| ConnError::Key(e.to_string()))?
                    }
                };
                let hash = rsa_hash(handle).await?;
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                Ok(handle.authenticate_publickey(user, key).await?.success())
            }
            Auth::Certificate {
                key_path,
                cert_path,
                passphrase,
            } => {
                let (key, cert) = tokio::task::spawn_blocking(move || {
                    let key = russh::keys::load_secret_key(
                        &key_path,
                        passphrase.as_ref().map(|p| p.expose_secret()),
                    )
                    .map_err(|e| ConnError::Key(e.to_string()))?;
                    let cert_str = std::fs::read_to_string(&cert_path)
                        .map_err(|e| ConnError::Key(format!("read cert: {e}")))?;
                    let cert = Certificate::from_openssh(cert_str.trim())
                        .map_err(|e| ConnError::Key(format!("parse cert: {e}")))?;
                    Ok::<_, ConnError>((key, cert))
                })
                .await
                .map_err(|e| ConnError::Key(e.to_string()))??;
                let hash = rsa_hash(handle).await?;
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                Ok(handle.authenticate_openssh_cert(user, key, cert).await?.success())
            }
            Auth::Agent => authenticate_agent(handle, user).await,
            Auth::KeyboardInteractive(prompt) => {
                authenticate_keyboard_interactive(handle, user, prompt).await
            }
            Auth::PasswordPrompt { host, prompt } => {
                let user_owned = user.to_owned();
                let pw = tokio::task::spawn_blocking(move || prompt.prompt_password(&host, &user_owned))
                    .await
                    .map_err(|_| ConnError::AuthCancelled)?
                    .ok_or(ConnError::AuthCancelled)?;
                Ok(handle
                    .authenticate_password(user, pw.expose_secret())
                    .await?
                    .success())
            }
            Auth::KeyFileWithPrompt {
                path,
                passphrase,
                prompt,
            } => {
                let path_clone = path.clone();
                let first = tokio::task::spawn_blocking(move || {
                    russh::keys::load_secret_key(&path_clone, passphrase.as_ref().map(|p| p.expose_secret()))
                })
                .await
                .map_err(|e| ConnError::Key(e.to_string()))?;
                let key = match first {
                    Ok(k) => k,
                    Err(_) if path.exists() => {
                        let key_str = path.display().to_string();
                        let pass = tokio::task::spawn_blocking(move || prompt.prompt_passphrase(&key_str))
                            .await
                            .map_err(|_| ConnError::AuthCancelled)?
                            .ok_or(ConnError::AuthCancelled)?;
                        let path_retry = path.clone();
                        tokio::task::spawn_blocking(move || {
                            russh::keys::load_secret_key(&path_retry, Some(pass.expose_secret()))
                        })
                        .await
                        .map_err(|e| ConnError::Key(e.to_string()))?
                        .map_err(|e| ConnError::Key(e.to_string()))?
                    }
                    Err(e) => return Err(ConnError::Key(e.to_string())),
                };
                let hash = rsa_hash(handle).await?;
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                Ok(handle.authenticate_publickey(user, key).await?.success())
            }
            Auth::Chain(methods) => {
                for method in methods {
                    match authenticate(handle, user, method).await {
                        Ok(true) => return Ok(true),
                        Ok(false) => continue,
                        Err(ConnError::AuthCancelled) => return Err(ConnError::AuthCancelled),
                        Err(ConnError::Agent(_)) | Err(ConnError::Key(_)) => {
                            // Try remaining methods in the chain before failing.
                            continue;
                        }
                        Err(e) => return Err(e),
                    }
                }
                Ok(false)
            }
        }
    })
}

async fn authenticate_keyboard_interactive(
    handle: &mut Handle<ClientHandler>,
    user: &str,
    prompt: Arc<dyn InteractiveAuthPrompt>,
) -> Result<bool, ConnError> {
    let mut reply = handle
        .authenticate_keyboard_interactive_start(user, None::<String>)
        .await?;
    for _ in 0..16 {
        match reply {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest {
                name,
                instructions,
                prompts,
            } => {
                let wire_prompts: Vec<KeyboardPrompt> = prompts
                    .into_iter()
                    .map(|p| KeyboardPrompt {
                        prompt: p.prompt,
                        echo: p.echo,
                    })
                    .collect();
                let answers = if wire_prompts.is_empty() {
                    Vec::new()
                } else {
                    let p_cb = Arc::clone(&prompt);
                    let resp = tokio::task::spawn_blocking(move || {
                        p_cb.respond(&name, &instructions, &wire_prompts)
                    })
                    .await
                    .map_err(|_| ConnError::AuthCancelled)?;
                    resp.ok_or(ConnError::AuthCancelled)?
                };
                reply = handle.authenticate_keyboard_interactive_respond(answers).await?;
            }
        }
    }
    Ok(false)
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
        // FIDO2/SK keys (`sk-ssh-ed25519@openssh.com`, `sk-ecdsa-sha2-nistp256@openssh.com`)
        // pass `None` for hash_alg and are signed directly by the agent/security key.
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

#[cfg(windows)]
async fn authenticate_agent(handle: &mut Handle<ClientHandler>, user: &str) -> Result<bool, ConnError> {
    let pipe = std::env::var("SSH_AUTH_SOCK")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| r"\\.\pipe\openssh-ssh-agent".into());
    let mut agent = russh::keys::agent::client::AgentClient::connect_named_pipe(&pipe)
        .await
        .map_err(|e| ConnError::Agent(e.to_string()))?;
    let identities = agent
        .request_identities()
        .await
        .map_err(|e| ConnError::Agent(e.to_string()))?;
    let hash = rsa_hash(handle).await?;
    for id in identities {
        let key = id.public_key().into_owned();
        // FIDO2/SK keys (`sk-ssh-ed25519@openssh.com`, `sk-ecdsa-sha2-nistp256@openssh.com`)
        // pass `None` for hash_alg and are signed directly by the agent/security key.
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

#[cfg(not(any(unix, windows)))]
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
    fn system_ssh_fallback_uses_argv_and_double_dash() {
        let mut t = SshTarget::new("prod.internal");
        t.user = "ops".into();
        t.port = 2222;
        let argv =
            system_ssh_command(&t, &["bastion".into()], Some("nc -X connect -x proxy:3128 %h %p")).unwrap();
        assert_eq!(argv[0], "ssh");
        assert!(argv.contains(&"--".to_string()));
        assert_eq!(argv.last().unwrap(), "ops@prod.internal");
    }

    #[test]
    fn exec_output_is_capped() {
        let mut b = vec![0u8; MAX_EXEC_OUTPUT - 1];
        assert!(push_capped(&mut b, b"x").is_ok());
        assert!(push_capped(&mut b, b"y").is_err());
    }
}
