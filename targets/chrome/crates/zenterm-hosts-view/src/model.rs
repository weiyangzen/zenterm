//! Headless ViewModel for Hosts, Groups, Identities, Known Hosts, BYO Vault Sync,
//! Port Forwarding Tunnels, Snippets + Multi-Host Runner, Group → Bento Grid, and
//! Workspace Templates (`V15` §2.4 & §3.3, `CHR-014`, `CHR-015`).
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;
use zenterm_conn::{
    BatchHostResult, DiscoveredHost, ExportedSshHost, TunnelStatus, discover_ssh_config_hosts,
    export_hosts_to_ssh_config, generate_ed25519_keypair, list_serial_ports,
};
use zenterm_secrets::{SecretStore, SecretString};
use zenterm_vault::{
    AuthKind, EffectiveHost, Host, HostGroup, HostProtocol, Identity, KdfParams, MergeReport,
    PortForwardKind, PortForwardRule, Snippet, VaultSnapshot, VaultStore, WorkspaceTemplate, resolve_host,
};
use zenterm_view_api::{BlockId, BlockSpec, ConnectionRef, DualSftpTarget, view_kind};

/// Top-level section inside the Hosts / Tunnels / Snippets workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostsSection {
    Hosts,
    Identities,
    KnownHosts,
    Sync,
    Tunnels,
    Snippets,
    Templates,
}

/// Parsed entry from `~/.ssh/known_hosts` for inspection & removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownHostRow {
    pub line_index: usize,
    pub host_pattern: String,
    pub key_type: String,
    pub fingerprint: String,
}

/// Pluggable live tunnel bridge supplied by `app/zenterm-desktop` (`ConnManager`).
pub trait TunnelBridge: Send + Sync {
    fn list_active(&self) -> Vec<TunnelStatus>;
    fn start_rule(&self, rule: &PortForwardRule) -> Result<TunnelStatus, String>;
    fn stop_rule(&self, rule_id: &str) -> Result<(), String>;
}

/// Pluggable Multi-Host Parallel Snippet Runner bridge supplied by `app/zenterm-desktop`.
pub trait BatchRunnerBridge: Send + Sync {
    fn run_on_hosts(&self, host_ids: &[Uuid], rendered_command: &str) -> Vec<BatchHostResult>;
}

/// No-op fallback bridge for headless/unit contexts without live SSH connections.
#[derive(Default)]
pub struct NullBridges;

impl TunnelBridge for NullBridges {
    fn list_active(&self) -> Vec<TunnelStatus> {
        Vec::new()
    }
    fn start_rule(&self, _rule: &PortForwardRule) -> Result<TunnelStatus, String> {
        Err("no active SSH connection manager attached".into())
    }
    fn stop_rule(&self, _rule_id: &str) -> Result<(), String> {
        Ok(())
    }
}

impl BatchRunnerBridge for NullBridges {
    fn run_on_hosts(&self, host_ids: &[Uuid], _rendered_command: &str) -> Vec<BatchHostResult> {
        host_ids
            .iter()
            .map(|id| BatchHostResult {
                host_id: id.to_string(),
                host_label: id.to_string(),
                exit_code: None,
                stdout: String::new(),
                stderr: String::new(),
                duration_ms: 0,
                error: Some("not connected".into()),
            })
            .collect()
    }
}

/// Editable draft for creating or editing a [`Host`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostDraft {
    pub editing_id: Option<Uuid>,
    pub label: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub protocol: HostProtocol,
    pub group_id: Option<Uuid>,
    pub identity_id: Option<Uuid>,
    pub jump_host_id: Option<Uuid>,
    pub tags_csv: String,
    pub favorite: bool,
    pub agent_forwarding: bool,
    pub use_system_ssh: bool,
    pub auto_reconnect: bool,
    pub session_logging: bool,
    pub serial_baud: u32,
    pub serial_local_echo: bool,
}

impl Default for HostDraft {
    fn default() -> Self {
        Self {
            editing_id: None,
            label: String::new(),
            hostname: String::new(),
            port: 22,
            username: String::new(),
            protocol: HostProtocol::Ssh,
            group_id: None,
            identity_id: None,
            jump_host_id: None,
            tags_csv: String::new(),
            favorite: false,
            agent_forwarding: false,
            use_system_ssh: false,
            auto_reconnect: true,
            session_logging: false,
            serial_baud: 115_200,
            serial_local_echo: false,
        }
    }
}

impl HostDraft {
    pub fn from_host(h: &Host) -> Self {
        Self {
            editing_id: Some(h.id),
            label: h.label.clone(),
            hostname: h.hostname.clone(),
            port: h.port,
            username: h.username.clone().unwrap_or_default(),
            protocol: h.protocol,
            group_id: h.group_id,
            identity_id: h.identity_id,
            jump_host_id: h.jump_host_id,
            tags_csv: h.tags.join(", "),
            favorite: h.favorite,
            agent_forwarding: h.options.agent_forwarding.unwrap_or(false),
            use_system_ssh: h.options.use_system_ssh,
            auto_reconnect: h.options.auto_reconnect.unwrap_or(true),
            session_logging: h.options.session_logging,
            serial_baud: h.options.serial_baud.unwrap_or(115_200),
            serial_local_echo: h.options.serial_local_echo,
        }
    }
}

/// Inline draft for creating a Host Group (`CHR-016`, `R3`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupDraft {
    pub name: String,
    pub default_user: String,
    pub default_port: String,
}

/// Inline draft for creating a Port Forwarding rule (`CHR-016`, `R3`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelDraft {
    pub label: String,
    pub host_id: Option<Uuid>,
    pub kind: PortForwardKind,
    pub bind_host: String,
    pub bind_port: String,
    pub target_host: String,
    pub target_port: String,
}

impl Default for TunnelDraft {
    fn default() -> Self {
        Self {
            label: String::new(),
            host_id: None,
            kind: PortForwardKind::Local,
            bind_host: "127.0.0.1".into(),
            bind_port: "5432".into(),
            target_host: "127.0.0.1".into(),
            target_port: "5432".into(),
        }
    }
}

/// Inline draft for creating/editing a Snippet (`CHR-016`, `R3`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnippetDraft {
    pub editing_id: Option<Uuid>,
    pub folder: String,
    pub label: String,
    pub body: String,
}

/// Inline draft for creating a Credential Identity (`CHR-016`, `R3`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityDraft {
    pub label: String,
    pub username: String,
    pub auth_kind: AuthKind,
    pub key_path: String,
    pub secret: String,
}

impl Default for IdentityDraft {
    fn default() -> Self {
        Self {
            label: String::new(),
            username: String::new(),
            auth_kind: AuthKind::Password,
            key_path: String::new(),
            secret: String::new(),
        }
    }
}

/// Inline draft for Pure-Rust Ed25519 SSH Keygen (`CHR-016`, `R3`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeygenDraft {
    pub label: String,
    pub comment: String,
    pub passphrase: String,
    pub generated_public_key: Option<String>,
    pub generated_fingerprint: Option<String>,
}

/// State for `.ztvault` BYO AEAD export/import controls (`CHR-016`, `R3`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncDraft {
    pub path: String,
    pub passphrase: String,
    pub include_secrets: bool,
}

impl Default for SyncDraft {
    fn default() -> Self {
        let path = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("zenterm-backup.ztvault")
            .to_string_lossy()
            .into_owned();
        Self {
            path,
            passphrase: String::new(),
            include_secrets: true,
        }
    }
}

/// Headless controller backing `HostsView`, `TunnelsView`, and `SnippetsView`.
pub struct HostsModel {
    vault: Arc<VaultStore>,
    secrets: Arc<dyn SecretStore>,
    tunnels: Arc<dyn TunnelBridge>,
    batch: Arc<dyn BatchRunnerBridge>,
    ssh_config_path: PathBuf,
    known_hosts_path: PathBuf,
    pub section: HostsSection,
    pub snapshot: VaultSnapshot,
    pub discovered: Vec<DiscoveredHost>,
    pub known_hosts: Vec<KnownHostRow>,
    pub active_tunnels: Vec<TunnelStatus>,
    pub search: String,
    pub selected_group: Option<Uuid>,
    pub selected_tag: Option<String>,
    pub favorites_only: bool,
    pub host_draft: Option<HostDraft>,
    pub group_draft: Option<GroupDraft>,
    pub tunnel_draft: Option<TunnelDraft>,
    pub snippet_draft: Option<SnippetDraft>,
    pub identity_draft: Option<IdentityDraft>,
    pub keygen_draft: Option<KeygenDraft>,
    pub template_name: String,
    pub sync_draft: SyncDraft,
    pub serial_ports: Vec<String>,
    pub selected_snippet: Option<Uuid>,
    pub snippet_var_values: BTreeMap<String, String>,
    pub batch_selected_hosts: Vec<Uuid>,
    pub batch_report: Vec<BatchHostResult>,
    pub pending_tunnels: BTreeSet<Uuid>,
    pub batch_running: bool,
    pub last_status: Option<String>,
}

impl HostsModel {
    pub fn new(
        vault: Arc<VaultStore>,
        secrets: Arc<dyn SecretStore>,
        tunnels: Arc<dyn TunnelBridge>,
        batch: Arc<dyn BatchRunnerBridge>,
        initial_section: HostsSection,
    ) -> Self {
        let ssh_dir = dirs::home_dir().unwrap_or_default().join(".ssh");
        Self::with_paths(
            vault,
            secrets,
            tunnels,
            batch,
            initial_section,
            ssh_dir.join("config"),
            ssh_dir.join("known_hosts"),
        )
    }

    pub fn with_paths(
        vault: Arc<VaultStore>,
        secrets: Arc<dyn SecretStore>,
        tunnels: Arc<dyn TunnelBridge>,
        batch: Arc<dyn BatchRunnerBridge>,
        initial_section: HostsSection,
        ssh_config_path: PathBuf,
        known_hosts_path: PathBuf,
    ) -> Self {
        let mut this = Self {
            vault,
            secrets,
            tunnels,
            batch,
            ssh_config_path,
            known_hosts_path,
            section: initial_section,
            snapshot: VaultSnapshot::default(),
            discovered: Vec::new(),
            known_hosts: Vec::new(),
            active_tunnels: Vec::new(),
            search: String::new(),
            selected_group: None,
            selected_tag: None,
            favorites_only: false,
            host_draft: None,
            group_draft: None,
            tunnel_draft: None,
            snippet_draft: None,
            identity_draft: None,
            keygen_draft: None,
            template_name: "Saved Layout".into(),
            sync_draft: SyncDraft::default(),
            serial_ports: list_serial_ports()
                .unwrap_or_default()
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            selected_snippet: None,
            snippet_var_values: BTreeMap::new(),
            batch_selected_hosts: Vec::new(),
            batch_report: Vec::new(),
            pending_tunnels: BTreeSet::new(),
            batch_running: false,
            last_status: None,
        };
        this.refresh();
        this
    }

    pub fn refresh(&mut self) {
        if let Ok(snap) = self.vault.snapshot() {
            self.snapshot = snap;
        }
        self.discovered = discover_ssh_config_hosts(&self.ssh_config_path).unwrap_or_default();
        self.known_hosts = load_known_host_rows(&self.known_hosts_path);
        self.active_tunnels = self.tunnels.list_active();
        self.serial_ports = list_serial_ports()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
    }

    pub fn refresh_active_tunnels(&mut self) {
        self.active_tunnels = self.tunnels.list_active();
    }

    pub fn default_vault_id(&self) -> Option<Uuid> {
        self.snapshot
            .vaults
            .iter()
            .find(|v| !v.meta.is_deleted())
            .map(|v| v.id)
    }

    /// Filter active hosts by search text, group, tag, and favorites toggle, resolving
    /// inherited group defaults cleanly.
    pub fn filtered_hosts(&self) -> Vec<EffectiveHost> {
        let q = self.search.trim().to_ascii_lowercase();
        self.snapshot
            .active_hosts()
            .filter(|h| !self.favorites_only || h.favorite)
            .filter(|h| self.selected_group.is_none() || h.group_id == self.selected_group)
            .filter(|h| {
                self.selected_tag
                    .as_ref()
                    .is_none_or(|tag| h.tags.iter().any(|t| t == tag))
            })
            .filter(|h| {
                if q.is_empty() {
                    return true;
                }
                h.label.to_ascii_lowercase().contains(&q)
                    || h.hostname.to_ascii_lowercase().contains(&q)
                    || h.username
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&q)
                    || h.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
                    || h.protocol.as_str().contains(&q)
            })
            .filter_map(|h| resolve_host(&self.snapshot, h.id).ok())
            .collect()
    }

    /// Collect all unique tags across active hosts.
    pub fn all_tags(&self) -> Vec<String> {
        let mut set = std::collections::BTreeSet::new();
        for h in self.snapshot.active_hosts() {
            for t in &h.tags {
                if !t.is_empty() {
                    set.insert(t.clone());
                }
            }
        }
        set.into_iter().collect()
    }

    /// Persist a [`HostDraft`] into the Vault and refresh.
    pub fn save_host_draft(&mut self, draft: HostDraft) -> Result<Host, String> {
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let mut host = draft
            .editing_id
            .and_then(|id| self.snapshot.hosts.iter().find(|h| h.id == id).cloned())
            .unwrap_or_else(|| Host::new_ssh(vid, &draft.label, &draft.hostname));
        host.label = if draft.label.trim().is_empty() {
            draft.hostname.clone()
        } else {
            draft.label.trim().to_owned()
        };
        host.hostname = draft.hostname.trim().to_owned();
        host.port = if draft.port == 0 {
            draft.protocol.default_port()
        } else {
            draft.port
        };
        host.username = (!draft.username.trim().is_empty()).then(|| draft.username.trim().to_owned());
        host.protocol = draft.protocol;
        host.group_id = draft.group_id;
        host.identity_id = draft.identity_id;
        host.jump_host_id = draft.jump_host_id;
        host.tags = draft
            .tags_csv
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        host.favorite = draft.favorite;
        host.options.agent_forwarding = Some(draft.agent_forwarding);
        host.options.use_system_ssh = draft.use_system_ssh;
        host.options.auto_reconnect = Some(draft.auto_reconnect);
        host.options.session_logging = draft.session_logging;
        host.options.serial_baud = Some(draft.serial_baud);
        host.options.serial_local_echo = draft.serial_local_echo;
        host.meta.touch();
        self.vault.upsert_host(&host).map_err(|e| e.to_string())?;
        self.host_draft = None;
        self.refresh();
        self.last_status = Some(format!("Saved host {}", host.label));
        Ok(host)
    }

    /// Toggle `favorite` star on a saved Vault host (`R3`).
    pub fn toggle_host_favorite(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(mut h) = self.snapshot.hosts.iter().find(|h| h.id == id).cloned() {
            h.favorite = !h.favorite;
            h.meta.touch();
            self.vault.upsert_host(&h).map_err(|e| e.to_string())?;
            self.refresh();
        }
        Ok(())
    }

    /// Soft-delete a host (CRDT tombstone) and refresh.
    pub fn delete_host(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(mut h) = self.snapshot.hosts.iter().find(|h| h.id == id).cloned() {
            h.meta.mark_deleted();
            self.vault.upsert_host(&h).map_err(|e| e.to_string())?;
            self.refresh();
            self.last_status = Some(format!("Deleted host {}", h.label));
        }
        Ok(())
    }

    /// Create a nested Host Group (`parent_id` optional) with optional inherited defaults (`R3`).
    pub fn save_group_draft(&mut self, draft: GroupDraft) -> Result<HostGroup, String> {
        let name = draft.name.trim();
        if name.is_empty() {
            return Err("Group name cannot be empty".into());
        }
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let mut g = HostGroup::new(vid, name);
        if !draft.default_user.trim().is_empty() {
            g.defaults.username = Some(draft.default_user.trim().to_owned());
        }
        if let Ok(port) = draft.default_port.trim().parse::<u16>()
            && port > 0
        {
            g.defaults.port = Some(port);
        }
        self.vault.upsert_group(&g).map_err(|e| e.to_string())?;
        self.group_draft = None;
        self.refresh();
        self.last_status = Some(format!("Created group {}", g.name));
        Ok(g)
    }

    /// Soft-delete a Host Group and clear filter if selected (`R3`).
    pub fn delete_group(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(mut g) = self.snapshot.host_groups.iter().find(|g| g.id == id).cloned() {
            g.meta.mark_deleted();
            self.vault.upsert_group(&g).map_err(|e| e.to_string())?;
            if self.selected_group == Some(id) {
                self.selected_group = None;
            }
            self.refresh();
            self.last_status = Some(format!("Deleted group {}", g.name));
        }
        Ok(())
    }

    /// Create a nested Host Group (`parent_id` optional).
    pub fn create_group(&mut self, name: &str, parent_id: Option<Uuid>) -> Result<HostGroup, String> {
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let mut g = HostGroup::new(vid, name.trim());
        g.parent_id = parent_id;
        self.vault.upsert_group(&g).map_err(|e| e.to_string())?;
        self.refresh();
        Ok(g)
    }

    /// Create an Identity storing its secret exclusively in `zenterm-secrets` (`DEC-02`, `DEC-11`).
    pub fn create_identity(
        &mut self,
        label: &str,
        username: Option<String>,
        auth_kind: AuthKind,
        key_path: Option<String>,
        cert_path: Option<String>,
        secret: Option<SecretString>,
    ) -> Result<Identity, String> {
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let mut id = Identity::new(vid, label.trim(), auth_kind);
        id.username = username.filter(|u| !u.trim().is_empty());
        id.key_path = key_path.filter(|p| !p.trim().is_empty());
        id.cert_path = cert_path.filter(|p| !p.trim().is_empty());
        if let Some(sec) = secret {
            self.vault
                .put_identity_secret(&mut id, &sec, self.secrets.as_ref())
                .map_err(|e| e.to_string())?;
        } else {
            self.vault.upsert_identity(&id).map_err(|e| e.to_string())?;
        }
        self.refresh();
        Ok(id)
    }

    /// Persist an [`IdentityDraft`] into the Vault + OS Keychain (`R3`).
    pub fn save_identity_draft(&mut self, draft: IdentityDraft) -> Result<Identity, String> {
        let label = draft.label.trim();
        if label.is_empty() {
            return Err("Identity label cannot be empty".into());
        }
        let sec = (!draft.secret.is_empty()).then(|| SecretString::from(draft.secret));
        let id = self.create_identity(
            label,
            Some(draft.username),
            draft.auth_kind,
            Some(draft.key_path),
            None,
            sec,
        )?;
        self.identity_draft = None;
        self.last_status = Some(format!("Saved identity {}", id.label));
        Ok(id)
    }

    /// Soft-delete an Identity (`R3`).
    pub fn delete_identity(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(mut ident) = self.snapshot.identities.iter().find(|i| i.id == id).cloned() {
            ident.meta.mark_deleted();
            self.vault.upsert_identity(&ident).map_err(|e| e.to_string())?;
            self.refresh();
            self.last_status = Some(format!("Deleted identity {}", ident.label));
        }
        Ok(())
    }

    /// Generate a pure-Rust Ed25519 SSH keypair, store its private key PEM in `zenterm-secrets`,
    /// save the Vault `Identity`, and return `(identity, public_openssh, fingerprint)` (`R3`, `PLT-017`).
    pub fn generate_ed25519_identity(
        &mut self,
        label: &str,
        comment: &str,
        passphrase: Option<&str>,
    ) -> Result<(Identity, String, String), String> {
        let label = if label.trim().is_empty() {
            "Generated Ed25519 Key"
        } else {
            label.trim()
        };
        let kp = generate_ed25519_keypair(comment, passphrase).map_err(|e| e.to_string())?;
        let ident = self.create_identity(
            label,
            None,
            AuthKind::KeyKeychain,
            None,
            None,
            Some(kp.private_pem),
        )?;
        self.last_status = Some(format!(
            "Generated Ed25519 key '{}' ({})",
            ident.label, kp.fingerprint_sha256
        ));
        Ok((ident, kp.public_openssh, kp.fingerprint_sha256))
    }

    /// 1-click import of a discovered `~/.ssh/config` host into the local Vault (`DEC-12`).
    pub fn import_discovered_host(&mut self, idx: usize) -> Result<Host, String> {
        let d = self
            .discovered
            .get(idx)
            .cloned()
            .ok_or_else(|| "discovered host index out of bounds".to_string())?;
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let mut h = Host::new_ssh(vid, &d.alias, &d.hostname);
        h.username = (!d.user.is_empty()).then_some(d.user);
        h.port = d.port;
        h.tags.push("ssh-config".into());
        self.vault.upsert_host(&h).map_err(|e| e.to_string())?;
        self.refresh();
        self.last_status = Some(format!("Imported {} into Vault", h.label));
        Ok(h)
    }

    /// Export all active SSH Vault hosts to a clean `# Managed by Zenterm` OpenSSH config snippet.
    pub fn export_ssh_config_text(&self) -> String {
        let exported: Vec<ExportedSshHost> = self
            .snapshot
            .active_hosts()
            .filter(|h| h.protocol == HostProtocol::Ssh)
            .filter_map(|h| resolve_host(&self.snapshot, h.id).ok())
            .map(|eff| ExportedSshHost {
                alias: eff.host.label.replace(' ', "-"),
                hostname: eff.hostname,
                user: eff.username,
                port: eff.port,
                identity_file: eff.identity.as_ref().and_then(|i| i.key_path.clone()),
                proxy_jump: eff.jump_host_id.and_then(|jid| {
                    self.snapshot
                        .active_hosts()
                        .find(|h| h.id == jid)
                        .map(|h| h.label.replace(' ', "-"))
                }),
                forward_agent: eff.agent_forwarding,
                server_alive_interval: Some(eff.keepalive_secs),
            })
            .collect();
        export_hosts_to_ssh_config(&exported)
    }

    /// Remove a `known_hosts` entry line safely (preserving `0600` file permissions).
    pub fn remove_known_host_line(&mut self, line_index: usize) -> Result<(), String> {
        let raw = std::fs::read_to_string(&self.known_hosts_path).map_err(|e| e.to_string())?;
        let kept: Vec<&str> = raw
            .lines()
            .enumerate()
            .filter(|(i, _)| *i != line_index)
            .map(|(_, l)| l)
            .collect();
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        std::fs::write(&self.known_hosts_path, out).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.known_hosts_path, std::fs::Permissions::from_mode(0o600));
        }
        self.refresh();
        Ok(())
    }

    /// Export encrypted `.ztvault` bundle to `path` (owner-only `0600`).
    pub fn export_ztvault_file(
        &mut self,
        path: &std::path::Path,
        passphrase: &SecretString,
        include_secrets: bool,
        kdf: Option<KdfParams>,
    ) -> Result<usize, String> {
        let sec = include_secrets.then_some(self.secrets.as_ref());
        let bytes = match kdf {
            Some(k) => self.vault.export_ztvault_with_kdf(passphrase, sec, k),
            None => self.vault.export_ztvault(passphrase, sec),
        }
        .map_err(|e| e.to_string())?;
        std::fs::write(path, &bytes).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        self.last_status = Some(format!("Exported {} bytes to {}", bytes.len(), path.display()));
        Ok(bytes.len())
    }

    /// Import & CRDT-merge an encrypted `.ztvault` bundle from `path`.
    pub fn import_ztvault_file(
        &mut self,
        path: &std::path::Path,
        passphrase: &SecretString,
        include_secrets: bool,
    ) -> Result<MergeReport, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let sec = include_secrets.then_some(self.secrets.as_ref());
        let report = self
            .vault
            .import_and_merge_ztvault(&bytes, passphrase, sec)
            .map_err(|e| e.to_string())?;
        self.refresh();
        self.last_status = Some(format!(
            "Merged: +{} inserted, {} updated, {} skipped, {} secrets",
            report.inserted, report.updated, report.skipped_stale, report.secrets_imported
        ));
        Ok(report)
    }

    /// Save a Port Forwarding rule (`-L`, `-R`, `-D`).
    pub fn save_tunnel_rule(&mut self, rule: PortForwardRule) -> Result<(), String> {
        self.vault.upsert_port_forward(&rule).map_err(|e| e.to_string())?;
        self.refresh();
        Ok(())
    }

    /// Persist a [`TunnelDraft`] (`R3`).
    pub fn save_tunnel_draft(&mut self, draft: TunnelDraft) -> Result<PortForwardRule, String> {
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let host_id = draft
            .host_id
            .or_else(|| {
                self.snapshot
                    .active_hosts()
                    .find(|h| h.protocol == HostProtocol::Ssh)
                    .map(|h| h.id)
            })
            .ok_or_else(|| "create an SSH host first before adding a tunnel".to_string())?;
        let bind_port: u16 = draft
            .bind_port
            .trim()
            .parse()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| "Bind port must be 1..=65535".to_string())?;
        let bind_host = if draft.bind_host.trim().is_empty() {
            "127.0.0.1".to_owned()
        } else {
            draft.bind_host.trim().to_owned()
        };
        let label = if draft.label.trim().is_empty() {
            format!("{}:{bind_port}", draft.kind.as_str())
        } else {
            draft.label.trim().to_owned()
        };
        let mut rule = match draft.kind {
            PortForwardKind::Local => {
                let target_port: u16 = draft
                    .target_port
                    .trim()
                    .parse()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or_else(|| "Target port must be 1..=65535".to_string())?;
                let th = if draft.target_host.trim().is_empty() {
                    "127.0.0.1"
                } else {
                    draft.target_host.trim()
                };
                PortForwardRule::new_local(vid, host_id, label, bind_port, th, target_port)
            }
            PortForwardKind::Remote => {
                let target_port: u16 = draft
                    .target_port
                    .trim()
                    .parse()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or_else(|| "Target port must be 1..=65535".to_string())?;
                let th = if draft.target_host.trim().is_empty() {
                    "127.0.0.1"
                } else {
                    draft.target_host.trim()
                };
                let mut r = PortForwardRule::new_local(vid, host_id, label, bind_port, th, target_port);
                r.kind = PortForwardKind::Remote;
                r
            }
            PortForwardKind::Dynamic => {
                let mut r = PortForwardRule::new_local(vid, host_id, label, bind_port, "127.0.0.1", 0);
                r.kind = PortForwardKind::Dynamic;
                r.target_host = None;
                r.target_port = None;
                r
            }
        };
        rule.bind_host = bind_host;
        self.save_tunnel_rule(rule.clone())?;
        self.tunnel_draft = None;
        self.last_status = Some(format!("Saved tunnel {}", rule.label));
        Ok(rule)
    }

    /// Soft-delete a tunnel rule (`R3`).
    pub fn delete_tunnel(&mut self, rule_id: Uuid) -> Result<(), String> {
        let _ = self.tunnels.stop_rule(&rule_id.to_string());
        if let Some(mut r) = self
            .snapshot
            .port_forwards
            .iter()
            .find(|r| r.id == rule_id)
            .cloned()
        {
            r.meta.mark_deleted();
            self.vault.upsert_port_forward(&r).map_err(|e| e.to_string())?;
            self.refresh();
            self.last_status = Some(format!("Deleted tunnel {}", r.label));
        }
        Ok(())
    }

    /// Start or stop a Port Forwarding rule via [`TunnelBridge`].
    pub fn toggle_tunnel(&mut self, rule_id: Uuid) -> Result<(), String> {
        let id_str = rule_id.to_string();
        if self.active_tunnels.iter().any(|t| t.id == id_str) {
            self.tunnels.stop_rule(&id_str)?;
        } else if let Some(rule) = self
            .snapshot
            .active_port_forwards()
            .find(|r| r.id == rule_id)
            .cloned()
        {
            self.tunnels.start_rule(&rule)?;
        }
        self.active_tunnels = self.tunnels.list_active();
        Ok(())
    }

    /// Save a command snippet.
    pub fn save_snippet(&mut self, folder: &str, label: &str, body: &str) -> Result<Snippet, String> {
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let s = Snippet::new(vid, folder.trim(), label.trim(), body);
        self.vault.upsert_snippet(&s).map_err(|e| e.to_string())?;
        self.refresh();
        Ok(s)
    }

    /// Save or update a [`SnippetDraft`] (`R3`).
    pub fn save_snippet_draft(&mut self, draft: SnippetDraft) -> Result<Snippet, String> {
        let label = draft.label.trim();
        if label.is_empty() || draft.body.is_empty() {
            return Err("Snippet label and body cannot be empty".into());
        }
        let vid = self
            .default_vault_id()
            .ok_or_else(|| "no vault available".to_string())?;
        let folder = if draft.folder.trim().is_empty() {
            "general"
        } else {
            draft.folder.trim()
        };
        let mut s = draft
            .editing_id
            .and_then(|id| self.snapshot.snippets.iter().find(|x| x.id == id).cloned())
            .unwrap_or_else(|| Snippet::new(vid, folder, label, &draft.body));
        s.folder = folder.to_owned();
        s.label = label.to_owned();
        s.body = draft.body;
        s.variables = zenterm_vault::extract_snippet_variables(&s.body)
            .into_iter()
            .map(|name| zenterm_vault::SnippetVariable {
                name,
                default_value: None,
                secret: false,
            })
            .collect();
        s.meta.touch();
        self.vault.upsert_snippet(&s).map_err(|e| e.to_string())?;
        self.snippet_draft = None;
        self.refresh();
        self.last_status = Some(format!("Saved snippet {}", s.label));
        Ok(s)
    }

    /// Soft-delete a Snippet (`R3`).
    pub fn delete_snippet(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(mut s) = self.snapshot.snippets.iter().find(|s| s.id == id).cloned() {
            s.meta.mark_deleted();
            self.vault.upsert_snippet(&s).map_err(|e| e.to_string())?;
            self.refresh();
            self.last_status = Some(format!("Deleted snippet {}", s.label));
        }
        Ok(())
    }

    /// Toggle whether `host_id` is targeted by Multi-Host snippet execution (`R3`).
    pub fn toggle_batch_host(&mut self, host_id: Uuid) {
        if let Some(idx) = self.batch_selected_hosts.iter().position(|id| *id == host_id) {
            self.batch_selected_hosts.remove(idx);
        } else {
            self.batch_selected_hosts.push(host_id);
        }
    }

    /// Collect all unique `{{var}}` placeholder names across active snippets (`R3`).
    pub fn all_snippet_variables(&self) -> Vec<String> {
        let mut set = std::collections::BTreeSet::new();
        for s in self.snapshot.active_snippets() {
            for v in &s.variables {
                set.insert(v.name.clone());
            }
        }
        set.into_iter().collect()
    }

    /// Soft-delete a saved Workspace Template (`Y7`).
    pub fn delete_workspace_template(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(mut t) = self
            .snapshot
            .workspace_templates
            .iter()
            .find(|t| t.id == id)
            .cloned()
        {
            t.meta.mark_deleted();
            self.vault
                .upsert_workspace_template(&t)
                .map_err(|e| e.to_string())?;
            self.refresh();
            self.last_status = Some(format!("Deleted template {}", t.label));
        }
        Ok(())
    }

    /// Render the currently selected snippet with `snippet_var_values`.
    pub fn render_selected_snippet(&self) -> Option<String> {
        let id = self.selected_snippet?;
        let snip = self.snapshot.active_snippets().find(|s| s.id == id)?;
        Some(snip.render(&self.snippet_var_values))
    }

    /// Execute a rendered snippet across `batch_selected_hosts` via [`BatchRunnerBridge`] (`CHR-015`).
    pub fn run_snippet_on_selected_hosts(&mut self, snippet_id: Uuid) -> Vec<BatchHostResult> {
        let Some(snip) = self
            .snapshot
            .active_snippets()
            .find(|s| s.id == snippet_id)
            .cloned()
        else {
            return Vec::new();
        };
        let rendered = snip.render(&self.snippet_var_values);
        let results = self.batch.run_on_hosts(&self.batch_selected_hosts, &rendered);
        self.batch_report = results.clone();
        results
    }

    /// Clone the pluggable tunnel bridge for non-blocking background execution (`R2-1`).
    pub fn tunnels_bridge(&self) -> Arc<dyn TunnelBridge> {
        Arc::clone(&self.tunnels)
    }

    /// Clone the pluggable batch runner bridge for non-blocking background execution (`R2-1`).
    pub fn batch_bridge(&self) -> Arc<dyn BatchRunnerBridge> {
        Arc::clone(&self.batch)
    }

    /// Lookup an active `PortForwardRule` by ID.
    pub fn find_tunnel_rule(&self, id: Uuid) -> Option<PortForwardRule> {
        self.snapshot.active_port_forwards().find(|r| r.id == id).cloned()
    }

    /// Whether `rule_id` currently has an active forwarded listener.
    pub fn is_tunnel_active(&self, rule_id: Uuid) -> bool {
        let id_str = rule_id.to_string();
        self.active_tunnels.iter().any(|t| t.id == id_str)
    }

    /// Resolve a snippet's `(label, rendered_command)` using `snippet_var_values`.
    pub fn render_snippet(&self, snippet_id: Uuid) -> Option<(String, String)> {
        let snip = self.snapshot.active_snippets().find(|s| s.id == snippet_id)?;
        Some((snip.label.clone(), snip.render(&self.snippet_var_values)))
    }

    /// Record completed async Multi-Host snippet results (`R2-1`).
    pub fn apply_batch_results(&mut self, label: &str, results: Vec<BatchHostResult>) {
        self.batch_running = false;
        let ok_count = results.iter().filter(|r| r.exit_code == Some(0)).count();
        self.last_status = Some(format!(
            "Ran snippet \"{label}\" on {}/{} hosts (exit 0)",
            ok_count,
            results.len()
        ));
        self.batch_report = results;
    }

    /// Build an atomic `OpenGrid` payload (`(rows, cols, specs, tab_title)`) for
    /// **"Open Group in Bento Grid"** (`V15` §3.3, `DEC-15`, `CHR-015`).
    pub fn build_group_bento_grid(&self, group_id: Uuid) -> Option<(u8, u8, Vec<BlockSpec>, String)> {
        let group = self.snapshot.active_groups().find(|g| g.id == group_id)?;
        let hosts: Vec<EffectiveHost> = self
            .snapshot
            .active_hosts()
            .filter(|h| h.group_id == Some(group_id))
            .filter_map(|h| resolve_host(&self.snapshot, h.id).ok())
            .collect();
        if hosts.is_empty() {
            return None;
        }
        let n = hosts.len().min(16);
        let cols = (n as f32).sqrt().ceil() as u8;
        let rows = (n as u8).div_ceil(cols.max(1));
        let specs = hosts
            .into_iter()
            .take(n)
            .map(|eff| {
                let mut spec = BlockSpec::new(
                    BlockId::new(format!("blk-{}", Uuid::now_v7().simple())),
                    view_kind::TERM,
                )
                .with_connection(eff.connection_ref());
                spec.meta
                    .insert("vault:host_id".into(), serde_json::json!(eff.host.id.to_string()));
                spec.meta
                    .insert("vault:label".into(), serde_json::json!(eff.host.label));
                spec
            })
            .collect();
        Some((rows.max(1), cols.max(1), specs, group.name.clone()))
    }

    /// Build a `DualSftpTarget` pair (`Local <-> Remote host`) for a saved Host.
    pub fn build_dual_sftp_targets(&self, host_id: Uuid) -> Option<(DualSftpTarget, DualSftpTarget)> {
        let eff = resolve_host(&self.snapshot, host_id).ok()?;
        let local_home = dirs::home_dir().map(|p| p.to_string_lossy().into_owned());
        Some((
            DualSftpTarget::Local { path: local_home },
            DualSftpTarget::Remote {
                connection: eff.connection_ref(),
                host_id: Some(host_id.to_string()),
                path: Some("/".into()),
            },
        ))
    }

    pub fn active_templates(&self) -> Vec<WorkspaceTemplate> {
        self.snapshot.active_templates().cloned().collect()
    }

    pub fn format_tunnel_rule(rule: &PortForwardRule) -> String {
        match rule.kind {
            PortForwardKind::Local => format!(
                "-L {}:{} → {}:{}",
                rule.bind_host,
                rule.bind_port,
                rule.target_host.as_deref().unwrap_or("127.0.0.1"),
                rule.target_port.unwrap_or(0)
            ),
            PortForwardKind::Remote => format!(
                "-R {}:{} → {}:{}",
                rule.bind_host,
                rule.bind_port,
                rule.target_host.as_deref().unwrap_or("127.0.0.1"),
                rule.target_port.unwrap_or(0)
            ),
            PortForwardKind::Dynamic => {
                format!("-D {}:{} (SOCKS5)", rule.bind_host, rule.bind_port)
            }
        }
    }

    pub fn connection_for_host(&self, host_id: Uuid) -> Option<ConnectionRef> {
        resolve_host(&self.snapshot, host_id)
            .ok()
            .map(|e| e.connection_ref())
    }
}

fn load_known_host_rows(path: &std::path::Path) -> Vec<KnownHostRow> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        let (host_pat, key_type, key_b64) = if parts.first().is_some_and(|p| p.starts_with('@')) {
            if parts.len() < 4 {
                continue;
            }
            (format!("{} {}", parts[0], parts[1]), parts[2], parts[3])
        } else {
            if parts.len() < 3 {
                continue;
            }
            (parts[0].to_string(), parts[1], parts[2])
        };
        let fp = zenterm_conn::russh::keys::PublicKey::from_openssh(&format!("{key_type} {key_b64}"))
            .map(|pk| zenterm_conn::fingerprint_sha256(&pk))
            .unwrap_or_else(|_| "unparsed".into());
        rows.push(KnownHostRow {
            line_index: idx,
            host_pattern: host_pat,
            key_type: key_type.to_owned(),
            fingerprint: fp,
        });
    }
    rows
}
