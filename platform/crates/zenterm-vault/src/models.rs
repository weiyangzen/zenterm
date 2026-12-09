//! Domain models for Zenterm Vault (`V15_TERMIUS_REPLACE_SPEC.md` §2.1, `DEC-11`, `DEC-16`).
//!
//! Every entity carries UUIDv7 `id`, `vault_id`, and CRDT `(updated_ms, rev, deleted_ms)`
//! metadata so Personal BYO sync today and Mobile / Team Vaults in `v3.0.0` share one
//! immutable schema.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;
use zenterm_view_api::ConnectionRef;

/// Current wall-clock timestamp in milliseconds since Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Generate a time-ordered UUIDv7 identifier.
pub fn new_uuid() -> Uuid {
    Uuid::now_v7()
}

/// Deterministic CRDT metadata carried by every Vault entity (`DEC-16`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrdtMeta {
    pub updated_ms: i64,
    pub rev: u64,
    pub deleted_ms: Option<i64>,
}

impl Default for CrdtMeta {
    fn default() -> Self {
        Self::new_now()
    }
}

impl CrdtMeta {
    pub fn new_now() -> Self {
        Self {
            updated_ms: now_ms(),
            rev: 1,
            deleted_ms: None,
        }
    }

    /// Advance timestamp and revision monotonically for a local mutation.
    pub fn touch(&mut self) {
        let now = now_ms();
        self.updated_ms = if now > self.updated_ms {
            now
        } else {
            self.updated_ms.saturating_add(1)
        };
        self.rev = self.rev.saturating_add(1);
    }

    /// Soft-delete with a CRDT tombstone so deletes propagate cleanly across devices.
    pub fn mark_deleted(&mut self) {
        self.touch();
        self.deleted_ms = Some(self.updated_ms);
    }

    pub fn is_deleted(&self) -> bool {
        self.deleted_ms.is_some()
    }

    /// LWW ordering: higher `(updated_ms, rev)` wins; if tied, tombstone wins to avoid resurrection.
    pub fn wins_over(&self, existing: &Self) -> bool {
        match (self.updated_ms, self.rev).cmp(&(existing.updated_ms, existing.rev)) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => self.deleted_ms.is_some() && existing.deleted_ms.is_none(),
        }
    }
}

/// Vault scope (`personal` today; `team` ready for `v3.0.0` RBAC).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VaultKind {
    #[default]
    Personal,
    Team,
}

impl VaultKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            VaultKind::Personal => "personal",
            VaultKind::Team => "team",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "personal" => Some(VaultKind::Personal),
            "team" => Some(VaultKind::Team),
            _ => None,
        }
    }
}

/// Logical vault container.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vault {
    pub id: Uuid,
    pub name: String,
    pub kind: VaultKind,
    pub sync_path: Option<String>,
    pub meta: CrdtMeta,
}

impl Vault {
    pub fn new_personal(name: impl Into<String>) -> Self {
        Self {
            id: new_uuid(),
            name: name.into(),
            kind: VaultKind::Personal,
            sync_path: None,
            meta: CrdtMeta::new_now(),
        }
    }
}

/// Proxy configuration attached to a host or inherited from a host group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProxySpec {
    Http {
        host: String,
        port: u16,
        username: Option<String>,
        secret_ref: Option<String>,
    },
    Socks5 {
        host: String,
        port: u16,
        username: Option<String>,
        secret_ref: Option<String>,
    },
    /// OpenSSH `ProxyCommand` string (requires explicit `use_system_ssh` opt-in).
    ProxyCommand { command: String },
}

/// Inheritable defaults stored on a [`HostGroup`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupDefaults {
    pub username: Option<String>,
    pub port: Option<u16>,
    pub identity_id: Option<Uuid>,
    pub jump_host_id: Option<Uuid>,
    pub proxy: Option<ProxySpec>,
    pub keepalive_secs: Option<u16>,
    pub auto_reconnect: Option<bool>,
    pub agent_forwarding: Option<bool>,
    pub theme: Option<String>,
    pub startup_snippet_id: Option<Uuid>,
}

/// Hierarchical group organizing hosts and providing inherited connection defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostGroup {
    pub id: Uuid,
    pub vault_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub defaults: GroupDefaults,
    pub sort_order: i64,
    pub meta: CrdtMeta,
}

impl HostGroup {
    pub fn new(vault_id: Uuid, name: impl Into<String>) -> Self {
        Self {
            id: new_uuid(),
            vault_id,
            parent_id: None,
            name: name.into(),
            defaults: GroupDefaults::default(),
            sort_order: 0,
            meta: CrdtMeta::new_now(),
        }
    }
}

/// Transport protocol for a saved Host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HostProtocol {
    #[default]
    Ssh,
    Serial,
    Telnet,
    Mosh,
}

impl HostProtocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            HostProtocol::Ssh => "ssh",
            HostProtocol::Serial => "serial",
            HostProtocol::Telnet => "telnet",
            HostProtocol::Mosh => "mosh",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "ssh" => Some(HostProtocol::Ssh),
            "serial" => Some(HostProtocol::Serial),
            "telnet" => Some(HostProtocol::Telnet),
            "mosh" => Some(HostProtocol::Mosh),
            _ => None,
        }
    }

    pub fn default_port(&self) -> u16 {
        match self {
            HostProtocol::Ssh | HostProtocol::Mosh => 22,
            HostProtocol::Telnet => 23,
            HostProtocol::Serial => 0,
        }
    }
}

/// Per-host behavioral & protocol options (`options_json` column).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostOptions {
    pub keepalive_secs: Option<u16>,
    pub timeout_secs: Option<u16>,
    pub auto_reconnect: Option<bool>,
    /// SSH agent forwarding; MUST default to `false` (resolved `false` unless explicitly enabled).
    pub agent_forwarding: Option<bool>,
    pub theme: Option<String>,
    pub startup_snippet_id: Option<Uuid>,
    /// Explicit fallback to system `ssh(1)` for exotic `ProxyCommand` / GSSAPI hosts (`DEC-12`).
    #[serde(default)]
    pub use_system_ssh: bool,
    pub proxy_command: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Opt-in `0600` session output logging (`V15` §2.3).
    #[serde(default)]
    pub session_logging: bool,
    /// Serial parameters (`V15` §3.1).
    pub serial_baud: Option<u32>,
    pub serial_data_bits: Option<u8>,
    pub serial_parity: Option<String>,
    pub serial_stop_bits: Option<u8>,
    pub serial_flow_control: Option<String>,
    #[serde(default)]
    pub serial_local_echo: bool,
    /// Mosh UDP port override.
    pub mosh_udp_port: Option<u16>,
}

impl Default for HostOptions {
    fn default() -> Self {
        Self {
            keepalive_secs: None,
            timeout_secs: Some(15),
            auto_reconnect: None,
            agent_forwarding: None,
            theme: None,
            startup_snippet_id: None,
            use_system_ssh: false,
            proxy_command: None,
            env: BTreeMap::new(),
            session_logging: false,
            serial_baud: None,
            serial_data_bits: None,
            serial_parity: None,
            serial_stop_bits: None,
            serial_flow_control: None,
            serial_local_echo: false,
            mosh_udp_port: None,
        }
    }
}

/// Saved Host / endpoint record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    pub id: Uuid,
    pub vault_id: Uuid,
    pub group_id: Option<Uuid>,
    pub label: String,
    pub protocol: HostProtocol,
    pub hostname: String,
    pub port: u16,
    pub username: Option<String>,
    pub identity_id: Option<Uuid>,
    pub jump_host_id: Option<Uuid>,
    pub proxy: Option<ProxySpec>,
    pub options: HostOptions,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub last_connected_ms: Option<i64>,
    pub meta: CrdtMeta,
}

impl Host {
    pub fn new_ssh(vault_id: Uuid, label: impl Into<String>, hostname: impl Into<String>) -> Self {
        Self {
            id: new_uuid(),
            vault_id,
            group_id: None,
            label: label.into(),
            protocol: HostProtocol::Ssh,
            hostname: hostname.into(),
            port: 22,
            username: None,
            identity_id: None,
            jump_host_id: None,
            proxy: None,
            options: HostOptions::default(),
            tags: Vec::new(),
            favorite: false,
            last_connected_ms: None,
            meta: CrdtMeta::new_now(),
        }
    }

    pub fn to_connection_ref(&self, effective_user: Option<&str>, effective_port: u16) -> ConnectionRef {
        match self.protocol {
            HostProtocol::Ssh => ConnectionRef::Ssh {
                user: effective_user.map(str::to_owned),
                host: self.hostname.clone(),
                port: Some(effective_port),
            },
            HostProtocol::Serial => ConnectionRef::Serial {
                port: self.hostname.clone(),
                baud: self.options.serial_baud.unwrap_or(115_200),
            },
            HostProtocol::Telnet => ConnectionRef::Telnet {
                host: self.hostname.clone(),
                port: if effective_port == 0 { 23 } else { effective_port },
            },
            HostProtocol::Mosh => ConnectionRef::Mosh {
                user: effective_user.map(str::to_owned),
                host: self.hostname.clone(),
                port: self.options.mosh_udp_port,
            },
        }
    }
}

/// Authentication mechanism for a reusable [`Identity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthKind {
    Password,
    KeyFile,
    KeyKeychain,
    #[default]
    Agent,
    Cert,
}

impl AuthKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AuthKind::Password => "password",
            AuthKind::KeyFile => "key_file",
            AuthKind::KeyKeychain => "key_keychain",
            AuthKind::Agent => "agent",
            AuthKind::Cert => "cert",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "password" => Some(AuthKind::Password),
            "key_file" => Some(AuthKind::KeyFile),
            "key_keychain" => Some(AuthKind::KeyKeychain),
            "agent" => Some(AuthKind::Agent),
            "cert" => Some(AuthKind::Cert),
            _ => None,
        }
    }
}

/// Reusable SSH/auth identity. Secret material NEVER lives in this struct; `secret_ref`
/// is an opaque key resolved against `zenterm-secrets`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub id: Uuid,
    pub vault_id: Uuid,
    pub label: String,
    pub username: Option<String>,
    pub auth_kind: AuthKind,
    /// Opaque account key inside `zenterm-secrets` (service = `zenterm.vault`).
    pub secret_ref: Option<String>,
    pub key_path: Option<String>,
    pub cert_path: Option<String>,
    pub meta: CrdtMeta,
}

impl Identity {
    pub fn new(vault_id: Uuid, label: impl Into<String>, auth_kind: AuthKind) -> Self {
        Self {
            id: new_uuid(),
            vault_id,
            label: label.into(),
            username: None,
            auth_kind,
            secret_ref: None,
            key_path: None,
            cert_path: None,
            meta: CrdtMeta::new_now(),
        }
    }
}

/// SSH Port Forwarding direction (`-L`, `-R`, `-D`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PortForwardKind {
    #[default]
    Local,
    Remote,
    Dynamic,
}

impl PortForwardKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            PortForwardKind::Local => "local",
            PortForwardKind::Remote => "remote",
            PortForwardKind::Dynamic => "dynamic",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "local" => Some(PortForwardKind::Local),
            "remote" => Some(PortForwardKind::Remote),
            "dynamic" => Some(PortForwardKind::Dynamic),
            _ => None,
        }
    }
}

/// Persistent SSH port-forwarding rule (`V15` §2.1 & §2.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortForwardRule {
    pub id: Uuid,
    pub vault_id: Uuid,
    pub host_id: Uuid,
    pub label: String,
    pub kind: PortForwardKind,
    pub bind_host: String,
    pub bind_port: u16,
    pub target_host: Option<String>,
    pub target_port: Option<u16>,
    pub auto_start: bool,
    pub meta: CrdtMeta,
}

impl PortForwardRule {
    pub fn new_local(
        vault_id: Uuid,
        host_id: Uuid,
        label: impl Into<String>,
        bind_port: u16,
        target_host: impl Into<String>,
        target_port: u16,
    ) -> Self {
        Self {
            id: new_uuid(),
            vault_id,
            host_id,
            label: label.into(),
            kind: PortForwardKind::Local,
            bind_host: "127.0.0.1".into(),
            bind_port,
            target_host: Some(target_host.into()),
            target_port: Some(target_port),
            auto_start: false,
            meta: CrdtMeta::new_now(),
        }
    }
}

/// Variable placeholder metadata for a [`Snippet`] (`{{name}}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetVariable {
    pub name: String,
    pub default_value: Option<String>,
    #[serde(default)]
    pub secret: bool,
}

/// Reusable command snippet (`V15` §3.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: Uuid,
    pub vault_id: Uuid,
    pub folder: String,
    pub label: String,
    pub body: String,
    pub variables: Vec<SnippetVariable>,
    pub meta: CrdtMeta,
}

impl Snippet {
    pub fn new(
        vault_id: Uuid,
        folder: impl Into<String>,
        label: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        let body = body.into();
        let variables = extract_snippet_variables(&body)
            .into_iter()
            .map(|name| SnippetVariable {
                name,
                default_value: None,
                secret: false,
            })
            .collect();
        Self {
            id: new_uuid(),
            vault_id,
            folder: folder.into(),
            label: label.into(),
            body,
            variables,
            meta: CrdtMeta::new_now(),
        }
    }

    /// Render `{{var}}` placeholders using `values` (falling back to variable defaults).
    pub fn render(&self, values: &BTreeMap<String, String>) -> String {
        let mut out = self.body.clone();
        for var in &self.variables {
            let needle = format!("{{{{{}}}}}", var.name);
            if let Some(val) = values.get(&var.name).or(var.default_value.as_ref()) {
                out = out.replace(&needle, val);
            }
        }
        for (k, v) in values {
            let needle = format!("{{{{{k}}}}}");
            out = out.replace(&needle, v);
        }
        out
    }
}

/// Extract unique `{{var_name}}` placeholder names in declaration order.
pub fn extract_snippet_variables(body: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let bytes = body.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'{'
            && bytes[i + 1] == b'{'
            && let Some(end_rel) = body[i + 2..].find("}}")
        {
            let raw = body[i + 2..i + 2 + end_rel].trim();
            if !raw.is_empty()
                && raw
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
                && seen.insert(raw.to_string())
            {
                out.push(raw.to_string());
            }
            i = i + 2 + end_rel + 2;
            continue;
        }
        i += 1;
    }
    out
}

/// One pane inside a saved [`WorkspaceTemplate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplatePaneSpec {
    pub view: String,
    pub host_id: Option<Uuid>,
    pub connection: ConnectionRef,
    pub cwd: Option<String>,
    pub startup_snippet_id: Option<Uuid>,
}

/// Reusable multi-pane layout template (`V15` §3.3, `DEC-15`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceTemplate {
    pub id: Uuid,
    pub vault_id: Uuid,
    pub label: String,
    pub layout_json: serde_json::Value,
    pub panes: Vec<TemplatePaneSpec>,
    pub meta: CrdtMeta,
}

impl WorkspaceTemplate {
    pub fn new(
        vault_id: Uuid,
        label: impl Into<String>,
        layout_json: serde_json::Value,
        panes: Vec<TemplatePaneSpec>,
    ) -> Self {
        Self {
            id: new_uuid(),
            vault_id,
            label: label.into(),
            layout_json,
            panes,
            meta: CrdtMeta::new_now(),
        }
    }
}

/// Complete, secret-free point-in-time snapshot of all Vault entities (including tombstones).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultSnapshot {
    pub vaults: Vec<Vault>,
    pub host_groups: Vec<HostGroup>,
    pub hosts: Vec<Host>,
    pub identities: Vec<Identity>,
    pub port_forwards: Vec<PortForwardRule>,
    pub snippets: Vec<Snippet>,
    pub workspace_templates: Vec<WorkspaceTemplate>,
}

impl VaultSnapshot {
    /// Active (non-deleted) hosts.
    pub fn active_hosts(&self) -> impl Iterator<Item = &Host> {
        self.hosts.iter().filter(|h| !h.meta.is_deleted())
    }

    /// Active (non-deleted) groups.
    pub fn active_groups(&self) -> impl Iterator<Item = &HostGroup> {
        self.host_groups.iter().filter(|g| !g.meta.is_deleted())
    }

    /// Active (non-deleted) identities.
    pub fn active_identities(&self) -> impl Iterator<Item = &Identity> {
        self.identities.iter().filter(|i| !i.meta.is_deleted())
    }

    /// Active (non-deleted) port-forward rules.
    pub fn active_port_forwards(&self) -> impl Iterator<Item = &PortForwardRule> {
        self.port_forwards.iter().filter(|p| !p.meta.is_deleted())
    }

    /// Active (non-deleted) snippets.
    pub fn active_snippets(&self) -> impl Iterator<Item = &Snippet> {
        self.snippets.iter().filter(|s| !s.meta.is_deleted())
    }

    /// Active (non-deleted) workspace templates.
    pub fn active_templates(&self) -> impl Iterator<Item = &WorkspaceTemplate> {
        self.workspace_templates.iter().filter(|t| !t.meta.is_deleted())
    }

    /// Collect all opaque `secret_ref` keys referenced by active identities and proxies.
    pub fn referenced_secret_refs(&self) -> BTreeSet<String> {
        let mut refs = BTreeSet::new();
        for id in self.active_identities() {
            if let Some(r) = &id.secret_ref {
                refs.insert(r.clone());
            }
        }
        for h in self.active_hosts() {
            if let Some(
                ProxySpec::Http {
                    secret_ref: Some(r), ..
                }
                | ProxySpec::Socks5 {
                    secret_ref: Some(r), ..
                },
            ) = &h.proxy
            {
                refs.insert(r.clone());
            }
        }
        for g in self.active_groups() {
            if let Some(
                ProxySpec::Http {
                    secret_ref: Some(r), ..
                }
                | ProxySpec::Socks5 {
                    secret_ref: Some(r), ..
                },
            ) = &g.defaults.proxy
            {
                refs.insert(r.clone());
            }
        }
        refs
    }
}
