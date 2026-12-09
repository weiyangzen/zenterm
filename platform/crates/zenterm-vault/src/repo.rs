//! Persistent [`VaultStore`] backed by `zenterm-store` + `zenterm-secrets`.
use crate::crypto::{KdfParams, VAULT_SECRET_SERVICE, decrypt_vault, export_vault, export_vault_with_kdf};
use crate::error::VaultError;
use crate::merge::{MergeReport, merge_snapshots};
use crate::models::{
    AuthKind, CrdtMeta, GroupDefaults, Host, HostGroup, HostOptions, HostProtocol, Identity, PortForwardKind,
    PortForwardRule, ProxySpec, Snippet, SnippetVariable, TemplatePaneSpec, Vault, VaultKind, VaultSnapshot,
    WorkspaceTemplate,
};
use crate::resolve::{EffectiveHost, resolve_host, resolve_jump_chain};
use std::path::Path;
use std::sync::Arc;
use uuid::Uuid;
use zenterm_secrets::{SecretStore, SecretString};
use zenterm_store::{
    HostGroupRow, HostRow, IdentityRow, PortForwardRow, SnippetRow, Store, VaultRow, WorkspaceTemplateRow,
};

/// High-level, UI-free repository for Vault CRUD, resolution, and BYO `.ztvault` sync.
#[derive(Clone, Debug)]
pub struct VaultStore {
    store: Arc<Store>,
}

fn parse_uuid(s: &str, field: &str) -> Result<Uuid, VaultError> {
    Uuid::parse_str(s).map_err(|e| VaultError::InvalidBundle(format!("bad uuid in {field}: {e}")))
}

fn parse_opt_uuid(s: Option<String>, field: &str) -> Result<Option<Uuid>, VaultError> {
    s.map(|v| parse_uuid(&v, field)).transpose()
}

fn to_rev_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn to_rev_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl VaultStore {
    /// Wrap an existing [`Store`] and ensure at least one Personal vault exists.
    pub fn new(store: Arc<Store>) -> Result<Self, VaultError> {
        let this = Self { store };
        this.ensure_default_vault()?;
        Ok(this)
    }

    /// Open a dedicated `0600` WAL database directly (useful for CLI & mobile UniFFI).
    pub fn open(path: &Path) -> Result<Self, VaultError> {
        Self::new(Arc::new(Store::open(path)?))
    }

    /// Open an in-memory vault store for tests.
    pub fn open_in_memory() -> Result<Self, VaultError> {
        Self::new(Arc::new(Store::open_in_memory()?))
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    /// Ensure the default `"Personal"` vault exists and return it.
    pub fn ensure_default_vault(&self) -> Result<Vault, VaultError> {
        let existing = self.list_vaults()?;
        if let Some(v) = existing.into_iter().find(|v| !v.meta.is_deleted()) {
            return Ok(v);
        }
        let v = Vault::new_personal("Personal");
        self.upsert_vault(&v)?;
        Ok(v)
    }

    pub fn upsert_vault(&self, v: &Vault) -> Result<(), VaultError> {
        self.store.upsert_vault_row(&VaultRow {
            id: v.id.to_string(),
            name: v.name.clone(),
            kind: v.kind.as_str().into(),
            sync_path: v.sync_path.clone(),
            updated_ms: v.meta.updated_ms,
            rev: to_rev_i64(v.meta.rev),
            deleted_ms: v.meta.deleted_ms,
        })?;
        Ok(())
    }

    pub fn list_vaults(&self) -> Result<Vec<Vault>, VaultError> {
        self.store
            .list_vault_rows()?
            .into_iter()
            .map(|r| {
                Ok(Vault {
                    id: parse_uuid(&r.id, "vaults.id")?,
                    name: r.name,
                    kind: VaultKind::parse_str(&r.kind).unwrap_or(VaultKind::Personal),
                    sync_path: r.sync_path,
                    meta: CrdtMeta {
                        updated_ms: r.updated_ms,
                        rev: to_rev_u64(r.rev),
                        deleted_ms: r.deleted_ms,
                    },
                })
            })
            .collect()
    }

    pub fn upsert_group(&self, g: &HostGroup) -> Result<(), VaultError> {
        self.store.upsert_host_group_row(&HostGroupRow {
            id: g.id.to_string(),
            vault_id: g.vault_id.to_string(),
            parent_id: g.parent_id.map(|u| u.to_string()),
            name: g.name.clone(),
            defaults_json: serde_json::to_string(&g.defaults)?,
            sort_order: g.sort_order,
            updated_ms: g.meta.updated_ms,
            rev: to_rev_i64(g.meta.rev),
            deleted_ms: g.meta.deleted_ms,
        })?;
        Ok(())
    }

    pub fn list_groups(&self) -> Result<Vec<HostGroup>, VaultError> {
        self.store
            .list_host_group_rows()?
            .into_iter()
            .map(|r| {
                Ok(HostGroup {
                    id: parse_uuid(&r.id, "host_groups.id")?,
                    vault_id: parse_uuid(&r.vault_id, "host_groups.vault_id")?,
                    parent_id: parse_opt_uuid(r.parent_id, "host_groups.parent_id")?,
                    name: r.name,
                    defaults: serde_json::from_str::<GroupDefaults>(&r.defaults_json)?,
                    sort_order: r.sort_order,
                    meta: CrdtMeta {
                        updated_ms: r.updated_ms,
                        rev: to_rev_u64(r.rev),
                        deleted_ms: r.deleted_ms,
                    },
                })
            })
            .collect()
    }

    pub fn upsert_host(&self, h: &Host) -> Result<(), VaultError> {
        self.store.upsert_host_row(&HostRow {
            id: h.id.to_string(),
            vault_id: h.vault_id.to_string(),
            group_id: h.group_id.map(|u| u.to_string()),
            label: h.label.clone(),
            protocol: h.protocol.as_str().into(),
            hostname: h.hostname.clone(),
            port: i64::from(h.port),
            username: h.username.clone(),
            identity_id: h.identity_id.map(|u| u.to_string()),
            jump_host_id: h.jump_host_id.map(|u| u.to_string()),
            proxy_json: h.proxy.as_ref().map(serde_json::to_string).transpose()?,
            options_json: serde_json::to_string(&h.options)?,
            tags_json: serde_json::to_string(&h.tags)?,
            favorite: h.favorite,
            last_connected_ms: h.last_connected_ms,
            updated_ms: h.meta.updated_ms,
            rev: to_rev_i64(h.meta.rev),
            deleted_ms: h.meta.deleted_ms,
        })?;
        Ok(())
    }

    pub fn list_hosts(&self) -> Result<Vec<Host>, VaultError> {
        self.store
            .list_host_rows()?
            .into_iter()
            .map(|r| {
                Ok(Host {
                    id: parse_uuid(&r.id, "hosts.id")?,
                    vault_id: parse_uuid(&r.vault_id, "hosts.vault_id")?,
                    group_id: parse_opt_uuid(r.group_id, "hosts.group_id")?,
                    label: r.label,
                    protocol: HostProtocol::parse_str(&r.protocol).unwrap_or(HostProtocol::Ssh),
                    hostname: r.hostname,
                    port: u16::try_from(r.port).unwrap_or(22),
                    username: r.username,
                    identity_id: parse_opt_uuid(r.identity_id, "hosts.identity_id")?,
                    jump_host_id: parse_opt_uuid(r.jump_host_id, "hosts.jump_host_id")?,
                    proxy: r
                        .proxy_json
                        .as_deref()
                        .map(serde_json::from_str::<ProxySpec>)
                        .transpose()?,
                    options: serde_json::from_str::<HostOptions>(&r.options_json)?,
                    tags: serde_json::from_str::<Vec<String>>(&r.tags_json)?,
                    favorite: r.favorite,
                    last_connected_ms: r.last_connected_ms,
                    meta: CrdtMeta {
                        updated_ms: r.updated_ms,
                        rev: to_rev_u64(r.rev),
                        deleted_ms: r.deleted_ms,
                    },
                })
            })
            .collect()
    }

    pub fn upsert_identity(&self, id: &Identity) -> Result<(), VaultError> {
        self.store.upsert_identity_row(&IdentityRow {
            id: id.id.to_string(),
            vault_id: id.vault_id.to_string(),
            label: id.label.clone(),
            username: id.username.clone(),
            auth_kind: id.auth_kind.as_str().into(),
            secret_ref: id.secret_ref.clone(),
            key_path: id.key_path.clone(),
            cert_path: id.cert_path.clone(),
            updated_ms: id.meta.updated_ms,
            rev: to_rev_i64(id.meta.rev),
            deleted_ms: id.meta.deleted_ms,
        })?;
        Ok(())
    }

    /// Store an identity's secret in `secrets` and update its opaque `secret_ref`.
    pub fn put_identity_secret(
        &self,
        identity: &mut Identity,
        secret: &SecretString,
        secrets: &dyn SecretStore,
    ) -> Result<(), VaultError> {
        let key = identity
            .secret_ref
            .clone()
            .unwrap_or_else(|| format!("identity:{}", identity.id));
        secrets.set(VAULT_SECRET_SERVICE, &key, secret)?;
        identity.secret_ref = Some(key);
        identity.meta.touch();
        self.upsert_identity(identity)?;
        Ok(())
    }

    /// Retrieve an identity's secret from `secrets` via its opaque `secret_ref`.
    pub fn get_identity_secret(
        &self,
        identity: &Identity,
        secrets: &dyn SecretStore,
    ) -> Result<Option<SecretString>, VaultError> {
        match &identity.secret_ref {
            Some(key) => Ok(secrets.get(VAULT_SECRET_SERVICE, key)?),
            None => Ok(None),
        }
    }

    pub fn list_identities(&self) -> Result<Vec<Identity>, VaultError> {
        self.store
            .list_identity_rows()?
            .into_iter()
            .map(|r| {
                Ok(Identity {
                    id: parse_uuid(&r.id, "identities.id")?,
                    vault_id: parse_uuid(&r.vault_id, "identities.vault_id")?,
                    label: r.label,
                    username: r.username,
                    auth_kind: AuthKind::parse_str(&r.auth_kind).unwrap_or(AuthKind::Agent),
                    secret_ref: r.secret_ref,
                    key_path: r.key_path,
                    cert_path: r.cert_path,
                    meta: CrdtMeta {
                        updated_ms: r.updated_ms,
                        rev: to_rev_u64(r.rev),
                        deleted_ms: r.deleted_ms,
                    },
                })
            })
            .collect()
    }

    pub fn upsert_port_forward(&self, pf: &PortForwardRule) -> Result<(), VaultError> {
        self.store.upsert_port_forward_row(&PortForwardRow {
            id: pf.id.to_string(),
            vault_id: pf.vault_id.to_string(),
            host_id: pf.host_id.to_string(),
            label: pf.label.clone(),
            kind: pf.kind.as_str().into(),
            bind_host: pf.bind_host.clone(),
            bind_port: i64::from(pf.bind_port),
            target_host: pf.target_host.clone(),
            target_port: pf.target_port.map(i64::from),
            auto_start: pf.auto_start,
            updated_ms: pf.meta.updated_ms,
            rev: to_rev_i64(pf.meta.rev),
            deleted_ms: pf.meta.deleted_ms,
        })?;
        Ok(())
    }

    pub fn list_port_forwards(&self) -> Result<Vec<PortForwardRule>, VaultError> {
        self.store
            .list_port_forward_rows()?
            .into_iter()
            .map(|r| {
                Ok(PortForwardRule {
                    id: parse_uuid(&r.id, "port_forwards.id")?,
                    vault_id: parse_uuid(&r.vault_id, "port_forwards.vault_id")?,
                    host_id: parse_uuid(&r.host_id, "port_forwards.host_id")?,
                    label: r.label,
                    kind: PortForwardKind::parse_str(&r.kind).unwrap_or(PortForwardKind::Local),
                    bind_host: r.bind_host,
                    bind_port: u16::try_from(r.bind_port).unwrap_or(0),
                    target_host: r.target_host,
                    target_port: r.target_port.and_then(|p| u16::try_from(p).ok()),
                    auto_start: r.auto_start,
                    meta: CrdtMeta {
                        updated_ms: r.updated_ms,
                        rev: to_rev_u64(r.rev),
                        deleted_ms: r.deleted_ms,
                    },
                })
            })
            .collect()
    }

    pub fn upsert_snippet(&self, s: &Snippet) -> Result<(), VaultError> {
        self.store.upsert_snippet_row(&SnippetRow {
            id: s.id.to_string(),
            vault_id: s.vault_id.to_string(),
            folder: s.folder.clone(),
            label: s.label.clone(),
            body: s.body.clone(),
            variables_json: serde_json::to_string(&s.variables)?,
            updated_ms: s.meta.updated_ms,
            rev: to_rev_i64(s.meta.rev),
            deleted_ms: s.meta.deleted_ms,
        })?;
        Ok(())
    }

    pub fn list_snippets(&self) -> Result<Vec<Snippet>, VaultError> {
        self.store
            .list_snippet_rows()?
            .into_iter()
            .map(|r| {
                Ok(Snippet {
                    id: parse_uuid(&r.id, "snippets.id")?,
                    vault_id: parse_uuid(&r.vault_id, "snippets.vault_id")?,
                    folder: r.folder,
                    label: r.label,
                    body: r.body,
                    variables: serde_json::from_str::<Vec<SnippetVariable>>(&r.variables_json)?,
                    meta: CrdtMeta {
                        updated_ms: r.updated_ms,
                        rev: to_rev_u64(r.rev),
                        deleted_ms: r.deleted_ms,
                    },
                })
            })
            .collect()
    }

    pub fn upsert_workspace_template(&self, t: &WorkspaceTemplate) -> Result<(), VaultError> {
        self.store.upsert_workspace_template_row(&WorkspaceTemplateRow {
            id: t.id.to_string(),
            vault_id: t.vault_id.to_string(),
            label: t.label.clone(),
            layout_json: serde_json::to_string(&t.layout_json)?,
            panes_json: serde_json::to_string(&t.panes)?,
            updated_ms: t.meta.updated_ms,
            rev: to_rev_i64(t.meta.rev),
            deleted_ms: t.meta.deleted_ms,
        })?;
        Ok(())
    }

    pub fn list_workspace_templates(&self) -> Result<Vec<WorkspaceTemplate>, VaultError> {
        self.store
            .list_workspace_template_rows()?
            .into_iter()
            .map(|r| {
                Ok(WorkspaceTemplate {
                    id: parse_uuid(&r.id, "workspace_templates.id")?,
                    vault_id: parse_uuid(&r.vault_id, "workspace_templates.vault_id")?,
                    label: r.label,
                    layout_json: serde_json::from_str(&r.layout_json)?,
                    panes: serde_json::from_str::<Vec<TemplatePaneSpec>>(&r.panes_json)?,
                    meta: CrdtMeta {
                        updated_ms: r.updated_ms,
                        rev: to_rev_u64(r.rev),
                        deleted_ms: r.deleted_ms,
                    },
                })
            })
            .collect()
    }

    /// Load a complete snapshot (including CRDT tombstones) from SQLite.
    pub fn snapshot(&self) -> Result<VaultSnapshot, VaultError> {
        Ok(VaultSnapshot {
            vaults: self.list_vaults()?,
            host_groups: self.list_groups()?,
            hosts: self.list_hosts()?,
            identities: self.list_identities()?,
            port_forwards: self.list_port_forwards()?,
            snippets: self.list_snippets()?,
            workspace_templates: self.list_workspace_templates()?,
        })
    }

    /// Persist a full snapshot (used after CRDT merge).
    pub fn save_snapshot(&self, snap: &VaultSnapshot) -> Result<(), VaultError> {
        for v in &snap.vaults {
            self.upsert_vault(v)?;
        }
        for g in &snap.host_groups {
            self.upsert_group(g)?;
        }
        for h in &snap.hosts {
            self.upsert_host(h)?;
        }
        for i in &snap.identities {
            self.upsert_identity(i)?;
        }
        for p in &snap.port_forwards {
            self.upsert_port_forward(p)?;
        }
        for s in &snap.snippets {
            self.upsert_snippet(s)?;
        }
        for t in &snap.workspace_templates {
            self.upsert_workspace_template(t)?;
        }
        Ok(())
    }

    /// Resolve a host including inherited group defaults.
    pub fn resolve_host(&self, host_id: Uuid) -> Result<EffectiveHost, VaultError> {
        let snap = self.snapshot()?;
        resolve_host(&snap, host_id)
    }

    /// Resolve a host's full ordered SSH jump-host chain.
    pub fn resolve_jump_chain(&self, host_id: Uuid) -> Result<Vec<EffectiveHost>, VaultError> {
        let snap = self.snapshot()?;
        resolve_jump_chain(&snap, host_id)
    }

    /// Export this store into an encrypted `.ztvault` bundle (production Argon2id defaults).
    pub fn export_ztvault(
        &self,
        passphrase: &SecretString,
        secrets: Option<&dyn SecretStore>,
    ) -> Result<Vec<u8>, VaultError> {
        let snap = self.snapshot()?;
        export_vault(&snap, passphrase, secrets)
    }

    /// Export with explicit Argon2id KDF parameters (for tests or low-RAM devices).
    pub fn export_ztvault_with_kdf(
        &self,
        passphrase: &SecretString,
        secrets: Option<&dyn SecretStore>,
        kdf: KdfParams,
    ) -> Result<Vec<u8>, VaultError> {
        let snap = self.snapshot()?;
        export_vault_with_kdf(&snap, passphrase, secrets, kdf)
    }

    /// Authenticate, decrypt, and CRDT-merge a `.ztvault` bundle into this store + secret store.
    pub fn import_and_merge_ztvault(
        &self,
        bundle: &[u8],
        passphrase: &SecretString,
        target_secrets: Option<&dyn SecretStore>,
    ) -> Result<MergeReport, VaultError> {
        let decrypted = decrypt_vault(bundle, passphrase)?;
        let local = self.snapshot()?;
        let (merged, mut report) = merge_snapshots(&local, &decrypted.snapshot);
        self.save_snapshot(&merged)?;
        if let Some(store) = target_secrets {
            let active_refs = merged.referenced_secret_refs();
            for (k, v) in &decrypted.secrets {
                if active_refs.contains(k) {
                    store.set(VAULT_SECRET_SERVICE, k, v)?;
                    report.secrets_imported += 1;
                }
            }
        }
        Ok(report)
    }
}
