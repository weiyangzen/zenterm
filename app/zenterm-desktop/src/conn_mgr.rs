//! Desktop Connection Manager (`MST-014` / `MST-015`, `V15` §2.6 & §3.5):
//!
//! Owns the shared Tokio multi-thread runtime, active multiplexed `SshConnection` pool,
//! `TunnelManager` (`-L`/`-R`/`-D`), `ConnVfsFactory` (shared with `FilesViewFactory` for
//! Hot-CWD & Dual-Pane SFTP), `RemoteTelemetryProbe` cache (shared with `Sysinfo` / `Processes`),
//! `InteractiveChallenge` bridge to `WindowShell`, and bridges for `zenterm-hosts-view`
//! (`TunnelBridge` and `BatchRunnerBridge`).
#![forbid(unsafe_code)]

use parking_lot::Mutex;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;
use zenterm_conn::{
    Auth, BatchHostResult, BatchTarget, ConnError, ConnOptions, DEFAULT_BATCH_CONCURRENCY, HostKeyPrompt,
    InteractiveAuthPrompt, PassphraseAuthPrompt, PasswordAuthPrompt, ProxyConfig, RejectUnknownHosts,
    RemoteTelemetryProbe, SshConnection, SshHop, SshTarget, TunnelManager, TunnelSpec, TunnelStatus,
    load_ssh_config_full, run_parallel_exec, system_ssh_command,
};
use zenterm_files_model::{ConnVfsFactory, canonical_conn_key};
use zenterm_hosts_view::{BatchRunnerBridge, TunnelBridge};
use zenterm_pty::{Pty, RemoteSession, SpawnSpec};
use zenterm_secrets::{SecretStore, SecretString};
use zenterm_side_widgets::RemoteProbeLookup;
use zenterm_term_view::{GridSize, PtyBackend, RemoteOpener, local::ProcessBackend, shell::ShellKind};
use zenterm_vault::{
    AuthKind, EffectiveHost, HostProtocol, PortForwardKind, PortForwardRule, ProxySpec, VAULT_SECRET_SERVICE,
    VaultSnapshot, VaultStore, resolve_host, resolve_jump_chain,
};
use zenterm_view_api::{
    BlockSpec, ConnectionRef, EnvOverride, InteractiveChallenge, InteractiveResponse, KeyboardPrompt,
};

/// UI callback resolving an [`InteractiveChallenge`] (TOFU / MITM / Password / 2FA OTP).
pub type ChallengeHandler = Arc<dyn Fn(InteractiveChallenge) -> InteractiveResponse + Send + Sync>;

/// Production desktop connection manager bridging `zenterm-conn`, `zenterm-vault`,
/// `zenterm-files-model`, `zenterm-term-view`, `zenterm-side-widgets`, and `zenterm-hosts-view`.
pub struct ConnManager {
    rt: Arc<tokio::runtime::Runtime>,
    vault: Arc<VaultStore>,
    secrets: Arc<dyn SecretStore>,
    vfs_factory: Arc<ConnVfsFactory>,
    tunnels: Arc<TunnelManager>,
    connections: Mutex<HashMap<ConnectionRef, Arc<SshConnection>>>,
    probes: Mutex<HashMap<ConnectionRef, Arc<RemoteTelemetryProbe>>>,
    known_hosts_path: Mutex<Option<PathBuf>>,
    challenge_handler: Mutex<Option<ChallengeHandler>>,
}

impl ConnManager {
    /// Construct a new [`ConnManager`] with a shared multi-thread Tokio runtime.
    pub fn new(vault: Arc<VaultStore>, secrets: Arc<dyn SecretStore>) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("zenterm-conn")
            .enable_all()
            .build()
            .expect("build zenterm-conn tokio runtime");
        Self {
            rt: Arc::new(rt),
            vault,
            secrets,
            vfs_factory: Arc::new(ConnVfsFactory::new()),
            tunnels: Arc::new(TunnelManager::new()),
            connections: Mutex::new(HashMap::new()),
            probes: Mutex::new(HashMap::new()),
            known_hosts_path: Mutex::new(None),
            challenge_handler: Mutex::new(None),
        }
    }

    /// Override `known_hosts` file path (used by isolated E2E tests).
    pub fn set_known_hosts_path(&self, path: Option<PathBuf>) {
        *self.known_hosts_path.lock() = path;
    }

    /// Attach a UI handler for interactive TOFU / Password / Passphrase / 2FA challenges.
    pub fn set_challenge_handler(&self, handler: ChallengeHandler) {
        *self.challenge_handler.lock() = Some(handler);
    }

    /// Shared Tokio runtime handle.
    pub fn runtime(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
    }

    /// Shared [`VaultStore`].
    pub fn vault(&self) -> &Arc<VaultStore> {
        &self.vault
    }

    /// Attach lazy SFTP auto-connect & live Vault SSH endpoint enumeration hooks onto
    /// [`ConnVfsFactory`] (`FIL-007`, `R5`, `Y6`).
    pub fn wire_vfs_hooks(self: &Arc<Self>) {
        let weak_open = Arc::downgrade(self);
        self.vfs_factory.set_auto_opener(Arc::new(move |cref| {
            let mgr = weak_open.upgrade().ok_or_else(|| "connection manager shut down".to_string())?;
            let target_canon = canonical_conn_key(cref);
            if let Ok(snap) = mgr.vault.snapshot() {
                for h in snap.active_hosts() {
                    if h.protocol == HostProtocol::Ssh
                        && let Ok(eff) = resolve_host(&snap, h.id)
                        && canonical_conn_key(&eff.connection_ref()) == target_canon
                    {
                        return mgr.connect_vault_host(h.id).map_err(|e| e.to_string());
                    }
                }
            }
            let spec = BlockSpec::new(
                zenterm_view_api::BlockId::new("sftp-auto"),
                zenterm_view_api::view_kind::FILES,
            )
            .with_connection(cref.clone());
            mgr.connect_ssh_for_spec(cref, &spec).map_err(|e| e.to_string())
        }));
        let weak_list = Arc::downgrade(self);
        self.vfs_factory.set_endpoint_lister(Arc::new(move || {
            let Some(mgr) = weak_list.upgrade() else {
                return Vec::new();
            };
            let Ok(snap) = mgr.vault.snapshot() else {
                return Vec::new();
            };
            snap.active_hosts()
                .filter(|h| h.protocol == HostProtocol::Ssh)
                .filter_map(|h| resolve_host(&snap, h.id).ok())
                .map(|eff| eff.connection_ref())
                .collect()
        }));
    }

    /// Shared [`ConnVfsFactory`] wired into `FilesViewFactory` (Hot-CWD & Dual-Pane SFTP).
    pub fn vfs_factory(&self) -> Arc<ConnVfsFactory> {
        Arc::clone(&self.vfs_factory)
    }

    /// Execute `zt tunnel start|stop <id-or-label>` off the UI thread (`R4`).
    pub fn control_tunnel_by_ref(&self, action: &str, target: &str) -> Result<serde_json::Value, String> {
        let snap = self.vault.snapshot().map_err(|e| e.to_string())?;
        let parsed = Uuid::parse_str(target).ok();
        let rule = snap
            .active_port_forwards()
            .find(|r| parsed == Some(r.id) || r.label.eq_ignore_ascii_case(target))
            .cloned()
            .ok_or_else(|| format!("tunnel not found: {target}"))?;
        match action {
            "start" => {
                let st = self.start_rule(&rule)?;
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "start",
                    "tunnel_id": st.id,
                    "state": format!("{:?}", st.state),
                }))
            }
            "stop" => {
                self.stop_rule(&rule.id.to_string())?;
                Ok(serde_json::json!({
                    "ok": true,
                    "action": "stop",
                    "tunnel_id": rule.id.to_string(),
                }))
            }
            other => Err(format!("unsupported tunnel action: {other}")),
        }
    }

    /// Shared [`TunnelManager`] managing active `-L`/`-R`/`-D` port forwards.
    pub fn tunnels(&self) -> Arc<TunnelManager> {
        Arc::clone(&self.tunnels)
    }

    /// Register an already-established [`SshConnection`] into the pool, SFTP VFS, and telemetry cache.
    pub fn register_connection(&self, conn: Arc<SshConnection>) {
        let cref = conn.connection_ref();
        self.register_connection_for_ref(cref, conn);
    }

    /// Register [`SshConnection`] under its canonical endpoint, port-normalized `:22`/`None` key,
    /// and an optional alias [`ConnectionRef`] (e.g. Vault label/IP or `~/.ssh/config` `Host` alias,
    /// `R2-2`, `R3-1`).
    pub fn register_connection_for_ref(&self, alias: ConnectionRef, conn: Arc<SshConnection>) {
        let canonical = conn.connection_ref();
        self.vfs_factory.register_ssh_alias(alias.clone(), Arc::clone(&conn));
        let probe = Arc::new(RemoteTelemetryProbe::new(Arc::clone(&conn)));
        let keys =
            [canonical.clone(), canonical_conn_key(&canonical), alias.clone(), canonical_conn_key(&alias)];
        {
            let mut probes = self.probes.lock();
            let mut conns = self.connections.lock();
            for k in keys {
                probes.insert(k.clone(), Arc::clone(&probe));
                conns.insert(k, Arc::clone(&conn));
            }
        }
    }

    /// Evict a stale or closed connection cleanly before reconnecting (`R2-4`, `R3-1`).
    pub fn invalidate_connection(&self, cref: &ConnectionRef) {
        let canon = canonical_conn_key(cref);
        let removed = self.connections.lock().remove(cref).or_else(|| self.connections.lock().remove(&canon));
        if let Some(conn) = &removed {
            let actual = conn.connection_ref();
            let actual_canon = canonical_conn_key(&actual);
            let mut conns = self.connections.lock();
            let mut probes = self.probes.lock();
            conns.retain(|_, v| !Arc::ptr_eq(v, conn));
            probes.remove(&actual);
            probes.remove(&actual_canon);
        }
        self.connections.lock().remove(&canon);
        self.probes.lock().remove(cref);
        self.probes.lock().remove(&canon);
        self.vfs_factory.unregister(cref);
    }

    /// Look up a live pooled [`SshConnection`], evicting it if closed.
    pub fn get_connection(&self, cref: &ConnectionRef) -> Option<Arc<SshConnection>> {
        let canon = canonical_conn_key(cref);
        let existing = {
            let conns = self.connections.lock();
            conns.get(cref).or_else(|| conns.get(&canon)).cloned()
        };
        match existing {
            Some(c) if !c.is_closed() => Some(c),
            Some(_) => {
                self.invalidate_connection(cref);
                None
            }
            None => None,
        }
    }

    /// Look up the [`RemoteTelemetryProbe`] for a connected SSH endpoint.
    pub fn get_probe(&self, cref: &ConnectionRef) -> Option<Arc<RemoteTelemetryProbe>> {
        self.get_connection(cref)?;
        let canon = canonical_conn_key(cref);
        let probes = self.probes.lock();
        probes.get(cref).or_else(|| probes.get(&canon)).cloned()
    }

    /// List all live connected SSH [`ConnectionRef`]s.
    pub fn connected_ssh(&self) -> Vec<ConnectionRef> {
        self.vfs_factory.connected_ssh()
    }

    fn known_hosts_file(&self) -> PathBuf {
        self.known_hosts_path.lock().clone().unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(default_fallback_dir)
                .join(".ssh")
                .join("known_hosts")
        })
    }

    fn host_key_prompt(&self) -> Arc<dyn HostKeyPrompt> {
        let handler = self.challenge_handler.lock().clone();
        match handler {
            Some(cb) => Arc::new(UiHostKeyPrompt(cb)),
            None => Arc::new(RejectUnknownHosts),
        }
    }

    fn handle_connect_error(&self, err: ConnError) -> io::Error {
        if let ConnError::HostKeyMismatch {
            ref host,
            port,
            ref expected_fingerprint,
            ref presented_fingerprint,
        } = err
            && let Some(cb) = self.challenge_handler.lock().clone()
        {
            // Dispatch the strict fail-closed Red-Alert MITM modal (`R2`, `DEC-12`).
            let _ = cb(InteractiveChallenge::HostKeyMismatch {
                host: host.clone(),
                port,
                expected: expected_fingerprint.clone().unwrap_or_else(|| "<revoked in known_hosts>".into()),
                presented: presented_fingerprint.clone(),
            });
        }
        io::Error::other(err.to_string())
    }

    fn build_auth_for_effective(&self, eff: &EffectiveHost) -> Auth {
        let mut methods = Vec::new();
        let handler = self.challenge_handler.lock().clone();
        if let Some(ident) = &eff.identity {
            match ident.auth_kind {
                AuthKind::KeyFile => {
                    if let Some(path) = &ident.key_path {
                        let pass = ident
                            .secret_ref
                            .as_deref()
                            .and_then(|r| self.secrets.get(VAULT_SECRET_SERVICE, r).ok().flatten());
                        if pass.is_none()
                            && let Some(cb) = handler.clone()
                        {
                            methods.push(Auth::KeyFileWithPrompt {
                                path: PathBuf::from(path),
                                passphrase: None,
                                prompt: Arc::new(UiPassphrasePrompt(cb)),
                            });
                        } else {
                            methods.push(Auth::KeyFile { path: PathBuf::from(path), passphrase: pass });
                        }
                    }
                }
                AuthKind::KeyKeychain => {
                    if let Some(pem_ref) = &ident.secret_ref
                        && let Ok(Some(pem)) = self.secrets.get(VAULT_SECRET_SERVICE, pem_ref)
                    {
                        if let Some(cb) = handler.clone() {
                            methods.push(Auth::KeyPemWithPrompt {
                                pem,
                                passphrase: None,
                                label: ident.label.clone(),
                                prompt: Arc::new(UiPassphrasePrompt(cb)),
                            });
                        } else {
                            methods.push(Auth::KeyPem { pem, passphrase: None });
                        }
                    }
                }
                AuthKind::Cert => {
                    if let (Some(kp), Some(cp)) = (&ident.key_path, &ident.cert_path) {
                        methods.push(Auth::Certificate {
                            key_path: PathBuf::from(kp),
                            cert_path: PathBuf::from(cp),
                            passphrase: None,
                        });
                    }
                }
                AuthKind::Password => {
                    if let Some(pw_ref) = &ident.secret_ref
                        && let Ok(Some(pw)) = self.secrets.get(VAULT_SECRET_SERVICE, pw_ref)
                    {
                        methods.push(Auth::Password(pw));
                    }
                }
                AuthKind::Agent => methods.push(Auth::Agent),
            }
        }
        // Always allow SSH agent, keyboard-interactive, and interactive password fallback if handler is attached.
        if !methods.iter().any(|m| matches!(m, Auth::Agent)) {
            methods.push(Auth::Agent);
        }
        if let Some(cb) = handler.clone()
            && !methods.iter().any(|m| matches!(m, Auth::KeyboardInteractive(_)))
        {
            methods.push(Auth::KeyboardInteractive(Arc::new(UiKbdPrompt(cb))));
        }
        if let Some(cb) = handler {
            methods.push(Auth::PasswordPrompt {
                host: eff.hostname.clone(),
                prompt: Arc::new(UiPasswordPrompt(cb)),
            });
        }
        if methods.len() == 1 { methods.pop().unwrap() } else { Auth::Chain(methods) }
    }

    fn proxy_config_for(&self, proxy: &Option<ProxySpec>) -> Option<ProxyConfig> {
        match proxy {
            None | Some(ProxySpec::ProxyCommand { .. }) => None,
            Some(ProxySpec::Http { host, port, username, secret_ref }) => {
                let password = secret_ref
                    .as_deref()
                    .and_then(|r| self.secrets.get(VAULT_SECRET_SERVICE, r).ok().flatten());
                Some(ProxyConfig::Http {
                    host: host.clone(),
                    port: *port,
                    username: username.clone(),
                    password,
                })
            }
            Some(ProxySpec::Socks5 { host, port, username, secret_ref }) => {
                let password = secret_ref
                    .as_deref()
                    .and_then(|r| self.secrets.get(VAULT_SECRET_SERVICE, r).ok().flatten());
                Some(ProxyConfig::Socks5 {
                    host: host.clone(),
                    port: *port,
                    username: username.clone(),
                    password,
                })
            }
        }
    }

    fn build_hop(&self, eff: &EffectiveHost) -> SshHop {
        let user = eff.username.clone().unwrap_or_else(default_os_user);
        let mut id_files = Vec::new();
        if let Some(ident) = &eff.identity
            && let Some(kp) = &ident.key_path
        {
            id_files.push(PathBuf::from(kp));
        }
        let target = SshTarget {
            host: eff.host.label.clone(),
            hostname: eff.hostname.clone(),
            user,
            port: if eff.port == 0 { 22 } else { eff.port },
            identity_files: id_files,
        };
        let opts = ConnOptions {
            known_hosts: self.known_hosts_file(),
            agent_forwarding: eff.agent_forwarding,
            connect_timeout: Duration::from_secs(u64::from(eff.timeout_secs.max(5))),
            keepalive: Duration::from_secs(u64::from(eff.keepalive_secs)),
        };
        SshHop {
            target,
            auth: self.build_auth_for_effective(eff),
            opts,
            proxy: self.proxy_config_for(&eff.proxy),
        }
    }

    /// Connect (or reuse a pooled multiplexed connection) for a Vault host UUID.
    pub fn connect_vault_host(&self, host_id: Uuid) -> io::Result<Arc<SshConnection>> {
        let snap: VaultSnapshot = self.vault.snapshot().map_err(|e| io::Error::other(e.to_string()))?;
        let eff = resolve_host(&snap, host_id).map_err(|e| io::Error::other(e.to_string()))?;
        let cref = eff.connection_ref();
        if let Some(live) = self.get_connection(&cref) {
            return Ok(live);
        }
        let chain = resolve_jump_chain(&snap, host_id).map_err(|e| io::Error::other(e.to_string()))?;
        let hops: Vec<SshHop> = chain.iter().map(|h| self.build_hop(h)).collect();
        let prompt = self.host_key_prompt();
        let conn = self
            .rt
            .block_on(SshConnection::connect_chain(hops, prompt))
            .map_err(|e| self.handle_connect_error(e))?;
        let arc = Arc::new(conn);
        self.register_connection_for_ref(cref, Arc::clone(&arc));
        Ok(arc)
    }

    /// Connect (or reuse a pooled connection) for a [`BlockSpec`]'s [`ConnectionRef::Ssh`].
    pub fn connect_ssh_for_spec(
        &self, cref: &ConnectionRef, spec: &BlockSpec,
    ) -> io::Result<Arc<SshConnection>> {
        if let Some(live) = self.get_connection(cref) {
            return Ok(live);
        }
        if let Some(hid) =
            spec.meta.get("vault:host_id").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s).ok())
        {
            return self.connect_vault_host(hid);
        }
        let ConnectionRef::Ssh { user, host, port } = cref else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not an SSH connection"));
        };
        let cfg_path = dirs::home_dir()
            .unwrap_or_else(default_fallback_dir)
            .join(".ssh")
            .join("config");
        let resolved = load_ssh_config_full(&cfg_path, host).ok();
        if let Some(r) = &resolved
            && r.proxy_command.is_some()
        {
            return Err(io::Error::other(format!(
                "Host '{host}' uses ~/.ssh/config ProxyCommand; enable 'Use system ssh(1)' or run `zt ssh --system-ssh {host}`"
            )));
        }
        let mut target = resolved.as_ref().map(|r| r.target.clone()).unwrap_or_else(|| SshTarget {
            host: host.clone(),
            hostname: host.clone(),
            user: default_os_user(),
            port: 22,
            identity_files: Vec::new(),
        });
        if let Some(u) = user {
            target.user = u.clone();
        }
        if let Some(p) = port {
            target.port = *p;
        }
        if let Some(extra_ids) = spec.meta.get("ssh:identity_files").and_then(|v| v.as_array()) {
            for item in extra_ids.iter().filter_map(|v| v.as_str()) {
                let pb = PathBuf::from(item);
                if !target.identity_files.contains(&pb) {
                    target.identity_files.push(pb);
                }
            }
        }
        let handler = self.challenge_handler.lock().clone();
        let auth_for = |t: &SshTarget| {
            let mut methods = Vec::new();
            for kf in &t.identity_files {
                if let Some(cb) = handler.clone() {
                    methods.push(Auth::KeyFileWithPrompt {
                        path: kf.clone(),
                        passphrase: None,
                        prompt: Arc::new(UiPassphrasePrompt(cb)),
                    });
                } else {
                    methods.push(Auth::KeyFile { path: kf.clone(), passphrase: None });
                }
            }
            methods.push(Auth::Agent);
            if let Some(cb) = handler.clone() {
                methods.push(Auth::KeyboardInteractive(Arc::new(UiKbdPrompt(cb))));
            }
            if let Some(cb) = handler.clone() {
                methods.push(Auth::PasswordPrompt {
                    host: t.hostname.clone(),
                    prompt: Arc::new(UiPasswordPrompt(cb)),
                });
            }
            Auth::Chain(methods)
        };
        let opts = ConnOptions {
            known_hosts: self.known_hosts_file(),
            agent_forwarding: false,
            ..ConnOptions::default()
        };
        let prompt = self.host_key_prompt();
        let jump_list = resolved.as_ref().map(|r| r.proxy_jump.clone()).unwrap_or_default();
        let conn = if !jump_list.is_empty() {
            // Resolve every `~/.ssh/config` ProxyJump hop into a hardened russh chain (`R2-2`).
            let mut hops = Vec::with_capacity(jump_list.len() + 1);
            for jump_alias in &jump_list {
                let jt =
                    load_ssh_config_full(&cfg_path, jump_alias).map(|jr| jr.target).unwrap_or_else(|_| {
                        SshTarget {
                            host: jump_alias.clone(),
                            hostname: jump_alias.clone(),
                            user: target.user.clone(),
                            port: 22,
                            identity_files: Vec::new(),
                        }
                    });
                let auth = auth_for(&jt);
                hops.push(SshHop { target: jt, auth, opts: opts.clone(), proxy: None });
            }
            let auth = auth_for(&target);
            hops.push(SshHop { target, auth, opts, proxy: None });
            self.rt
                .block_on(SshConnection::connect_chain(hops, prompt))
                .map_err(|e| self.handle_connect_error(e))?
        } else {
            let auth = auth_for(&target);
            self.rt
                .block_on(SshConnection::connect(&target, auth, &opts, prompt))
                .map_err(|e| self.handle_connect_error(e))?
        };
        let arc = Arc::new(conn);
        self.register_connection_for_ref(cref.clone(), Arc::clone(&arc));
        Ok(arc)
    }

    /// Build a [`RemoteOpener`] for [`zenterm_term_view::TermViewFactory::with_remote_opener`].
    pub fn remote_opener(self: &Arc<Self>) -> RemoteOpener {
        let mgr = Arc::clone(self);
        Arc::new(move |cref: &ConnectionRef, spec: &BlockSpec, size: GridSize| {
            // Explicit opt-in fallback to system ssh(1) (`DEC-12`).
            if spec.meta.get("ssh:use_system_ssh").and_then(|v| v.as_bool()) == Some(true)
                && let ConnectionRef::Ssh { user, host, port } = cref
            {
                let cfg_path = dirs::home_dir()
                    .unwrap_or_else(default_fallback_dir)
                    .join(".ssh")
                    .join("config");
                let resolved = load_ssh_config_full(&cfg_path, host).ok();
                let mut target = resolved.as_ref().map(|r| r.target.clone()).unwrap_or_else(|| SshTarget {
                    host: host.clone(),
                    hostname: host.clone(),
                    user: default_os_user(),
                    port: 22,
                    identity_files: Vec::new(),
                });
                if let Some(u) = user {
                    target.user = u.clone();
                }
                if let Some(p) = port {
                    target.port = *p;
                }
                let pj = resolved.as_ref().map(|r| r.proxy_jump.as_slice()).unwrap_or(&[]);
                let pc = resolved.as_ref().and_then(|r| r.proxy_command.as_deref());
                let argv =
                    system_ssh_command(&target, pj, pc).map_err(|e| io::Error::other(e.to_string()))?;
                let cwd = dirs::home_dir().unwrap_or_else(default_fallback_dir);
                let mut spawn = SpawnSpec::new(argv[0].clone(), argv[1..].to_vec(), cwd);
                spawn.size = size.into();
                let pty = Pty::spawn(&spawn)?;
                return Ok(Box::new(ProcessBackend::new(pty, ShellKind::Bash)) as Box<dyn PtyBackend>);
            }
            let ssh = mgr.connect_ssh_for_spec(cref, spec)?;
            let env_pairs: Vec<(String, String)> = spec
                .env
                .iter()
                .filter_map(|ov| match ov {
                    EnvOverride::Set(k, v) => Some((k.clone(), v.clone())),
                    EnvOverride::Unset(_) => None,
                })
                .collect();
            let session = match mgr.rt.block_on(RemoteSession::open(&ssh, size.into(), &env_pairs)) {
                Ok(s) => s,
                Err(_) => {
                    // Evict stale dead connection and retry once (`R2-4`).
                    mgr.invalidate_connection(cref);
                    let fresh = mgr.connect_ssh_for_spec(cref, spec)?;
                    mgr.rt.block_on(RemoteSession::open(&fresh, size.into(), &env_pairs))?
                }
            };
            Ok(Box::new(ProcessBackend::new(session, ShellKind::Bash)) as Box<dyn PtyBackend>)
        })
    }

    /// Build a [`RemoteProbeLookup`] for `SysinfoFactory` and `ProcessesFactory`.
    pub fn probe_lookup(self: &Arc<Self>) -> RemoteProbeLookup {
        let mgr = Arc::clone(self);
        Arc::new(move |cref: &ConnectionRef| mgr.get_probe(cref))
    }
}

impl TunnelBridge for ConnManager {
    fn list_active(&self) -> Vec<TunnelStatus> {
        self.tunnels.list()
    }

    fn start_rule(&self, rule: &PortForwardRule) -> Result<TunnelStatus, String> {
        let ssh = self.connect_vault_host(rule.host_id).map_err(|e| e.to_string())?;
        let spec = match rule.kind {
            PortForwardKind::Local => TunnelSpec::Local {
                id: rule.id.to_string(),
                bind_host: rule.bind_host.clone(),
                bind_port: rule.bind_port,
                target_host: rule.target_host.clone().unwrap_or_else(|| "127.0.0.1".into()),
                target_port: rule.target_port.unwrap_or(rule.bind_port),
            },
            PortForwardKind::Remote => TunnelSpec::Remote {
                id: rule.id.to_string(),
                bind_host: rule.bind_host.clone(),
                bind_port: rule.bind_port,
                target_host: rule.target_host.clone().unwrap_or_else(|| "127.0.0.1".into()),
                target_port: rule.target_port.unwrap_or(rule.bind_port),
            },
            PortForwardKind::Dynamic => TunnelSpec::Dynamic {
                id: rule.id.to_string(),
                bind_host: rule.bind_host.clone(),
                bind_port: rule.bind_port,
            },
        };
        self.rt.block_on(self.tunnels.start(ssh, spec)).map_err(|e| e.to_string())
    }

    fn stop_rule(&self, rule_id: &str) -> Result<(), String> {
        self.rt.block_on(self.tunnels.stop(rule_id)).map_err(|e| e.to_string())
    }
}

impl BatchRunnerBridge for ConnManager {
    fn run_on_hosts(&self, host_ids: &[Uuid], rendered_command: &str) -> Vec<BatchHostResult> {
        let snap = self.vault.snapshot().unwrap_or_default();
        let mut targets = Vec::new();
        let mut early_errors = Vec::new();
        for hid in host_ids {
            let label = snap
                .active_hosts()
                .find(|h| h.id == *hid)
                .map(|h| h.label.clone())
                .unwrap_or_else(|| hid.to_string());
            match self.connect_vault_host(*hid) {
                Ok(conn) => targets.push(BatchTarget { host_id: hid.to_string(), host_label: label, conn }),
                Err(e) => early_errors.push(BatchHostResult {
                    host_id: hid.to_string(),
                    host_label: label,
                    exit_code: None,
                    stdout: String::new(),
                    stderr: String::new(),
                    duration_ms: 0,
                    error: Some(e.to_string()),
                }),
            }
        }
        let mut results = if targets.is_empty() {
            Vec::new()
        } else {
            self.rt.block_on(run_parallel_exec(
                targets,
                rendered_command.to_string(),
                DEFAULT_BATCH_CONCURRENCY,
                Duration::from_secs(30),
            ))
        };
        results.extend(early_errors);
        results
    }
}

/// Bridges `zenterm-conn`'s `HostKeyPrompt` trait onto our [`ChallengeHandler`].
struct UiHostKeyPrompt(ChallengeHandler);

impl HostKeyPrompt for UiHostKeyPrompt {
    fn confirm_unknown(&self, host: &str, port: u16, fingerprint: &str) -> bool {
        matches!(
            (self.0)(InteractiveChallenge::HostKeyTofu {
                host: host.to_owned(),
                port,
                algo: "ssh".to_owned(),
                fingerprint_sha256: fingerprint.to_owned(),
            }),
            InteractiveResponse::AcceptTofu
        )
    }
}

/// Bridges `zenterm-conn`'s RFC 4256 `InteractiveAuthPrompt` onto our [`ChallengeHandler`].
struct UiKbdPrompt(ChallengeHandler);

impl InteractiveAuthPrompt for UiKbdPrompt {
    fn respond(&self, name: &str, instructions: &str, prompts: &[KeyboardPrompt]) -> Option<Vec<String>> {
        match (self.0)(InteractiveChallenge::KeyboardInteractive {
            name: name.to_owned(),
            instructions: instructions.to_owned(),
            prompts: prompts.to_vec(),
        }) {
            InteractiveResponse::KeyboardResponses(ans) => Some(ans),
            _ => None,
        }
    }
}

struct UiPasswordPrompt(ChallengeHandler);

impl PasswordAuthPrompt for UiPasswordPrompt {
    fn prompt_password(&self, host: &str, user: &str) -> Option<SecretString> {
        match (self.0)(InteractiveChallenge::Password {
            prompt: format!("Password for {user}@{host}:"),
            host: host.to_owned(),
        }) {
            InteractiveResponse::Secret(s) => Some(SecretString::from(s)),
            _ => None,
        }
    }
}

struct UiPassphrasePrompt(ChallengeHandler);

impl PassphraseAuthPrompt for UiPassphrasePrompt {
    fn prompt_passphrase(&self, key_path: &str) -> Option<SecretString> {
        match (self.0)(InteractiveChallenge::Passphrase { key_path: key_path.to_owned() }) {
            InteractiveResponse::Secret(s) => Some(SecretString::from(s)),
            _ => None,
        }
    }
}

fn default_os_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "root".into())
}

fn default_fallback_dir() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\")
    } else {
        PathBuf::from("/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_secrets::MemoryStore;

    #[test]
    fn conn_manager_initializes_runtime_vfs_and_empty_tunnels() {
        let vault = Arc::new(VaultStore::open_in_memory().unwrap());
        let secrets = Arc::new(MemoryStore::new());
        let mgr = Arc::new(ConnManager::new(vault, secrets));
        assert!(mgr.connected_ssh().is_empty());
        assert!(mgr.list_active().is_empty());
        let lookup = mgr.probe_lookup();
        assert!(lookup(&ConnectionRef::Local).is_none());
    }
}
