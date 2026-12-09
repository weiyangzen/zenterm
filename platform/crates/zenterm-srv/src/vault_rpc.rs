//! UDS RPC methods for Vault CRUD, `~/.ssh/config` discovery/export, and BYO `.ztvault`
//! sync (`V15` §2.2, `DEC-11`, `DEC-12`).
//!
//! Security:
//! * `vault.*` responses NEVER contain plaintext secrets (opaque `secret_ref` only).
//! * `vault.sync.export` / `vault.sync.import` accept passphrases via RPC params only over
//!   the `0600` `PEERCRED`-authenticated UDS and wrap them immediately in `SecretString`.
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;
use zenterm_conn::{ExportedSshHost, discover_ssh_config_hosts, export_hosts_to_ssh_config};
use zenterm_rpc::{CallCtx, Router, RpcError};
use zenterm_secrets::{SecretStore, SecretString};
use zenterm_vault::{
    Host, HostGroup, HostProtocol, Identity, PortForwardRule, Snippet, VaultStore, WorkspaceTemplate,
};
use zenterm_wps::Broker;

/// Broker topic emitted whenever a Vault entity changes.
pub const TOPIC_VAULT_CHANGED: &str = "vault:changed";

fn parse<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    let params = if params.is_null() { json!({}) } else { params };
    serde_json::from_value(params).map_err(|e| RpcError::invalid_params(e.to_string()))
}

fn to_json<T: serde::Serialize>(v: &T) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(|e| RpcError::internal(e.to_string()))
}

fn vault_err(e: zenterm_vault::VaultError) -> RpcError {
    tracing::warn!(error = %e, "vault rpc failed");
    RpcError::internal(e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdParam {
    id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SshConfigPathParam {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncBundleParam {
    path: String,
    passphrase: String,
    #[serde(default = "default_true")]
    include_secrets: bool,
}

fn default_true() -> bool {
    true
}

/// Register all `vault.*` RPC endpoints on `router`.
pub fn register_vault_methods(
    router: &Router,
    vault: Arc<VaultStore>,
    secrets: Arc<dyn SecretStore>,
    broker: Arc<Broker>,
) {
    let v = Arc::clone(&vault);
    router.register("vault.snapshot", move |_: &str, _: Value, _: &CallCtx| {
        to_json(&v.snapshot().map_err(vault_err)?)
    });

    let v = Arc::clone(&vault);
    router.register("vault.hosts.list", move |_: &str, _: Value, _: &CallCtx| {
        let hosts: Vec<Host> = v
            .list_hosts()
            .map_err(vault_err)?
            .into_iter()
            .filter(|h| !h.meta.is_deleted())
            .collect();
        to_json(&hosts)
    });

    let (v, b) = (Arc::clone(&vault), Arc::clone(&broker));
    router.register("vault.hosts.upsert", move |_: &str, p: Value, _: &CallCtx| {
        let mut h: Host = parse(p)?;
        h.meta.touch();
        v.upsert_host(&h).map_err(vault_err)?;
        b.publish(TOPIC_VAULT_CHANGED, json!({ "kind": "host", "id": h.id }));
        to_json(&h)
    });

    let (v, b) = (Arc::clone(&vault), Arc::clone(&broker));
    router.register("vault.hosts.delete", move |_: &str, p: Value, _: &CallCtx| {
        let p: IdParam = parse(p)?;
        if let Some(mut h) = v
            .list_hosts()
            .map_err(vault_err)?
            .into_iter()
            .find(|h| h.id == p.id)
        {
            h.meta.mark_deleted();
            v.upsert_host(&h).map_err(vault_err)?;
            b.publish(
                TOPIC_VAULT_CHANGED,
                json!({ "kind": "host", "id": p.id, "deleted": true }),
            );
        }
        Ok(json!({ "ok": true }))
    });

    let v = Arc::clone(&vault);
    router.register("vault.groups.list", move |_: &str, _: Value, _: &CallCtx| {
        let groups: Vec<HostGroup> = v
            .list_groups()
            .map_err(vault_err)?
            .into_iter()
            .filter(|g| !g.meta.is_deleted())
            .collect();
        to_json(&groups)
    });

    let (v, b) = (Arc::clone(&vault), Arc::clone(&broker));
    router.register("vault.groups.upsert", move |_: &str, p: Value, _: &CallCtx| {
        let mut g: HostGroup = parse(p)?;
        g.meta.touch();
        v.upsert_group(&g).map_err(vault_err)?;
        b.publish(TOPIC_VAULT_CHANGED, json!({ "kind": "group", "id": g.id }));
        to_json(&g)
    });

    let v = Arc::clone(&vault);
    router.register("vault.identities.list", move |_: &str, _: Value, _: &CallCtx| {
        let ids: Vec<Identity> = v
            .list_identities()
            .map_err(vault_err)?
            .into_iter()
            .filter(|i| !i.meta.is_deleted())
            .collect();
        to_json(&ids)
    });

    let (v, b) = (Arc::clone(&vault), Arc::clone(&broker));
    router.register(
        "vault.identities.upsert",
        move |_: &str, p: Value, _: &CallCtx| {
            let mut id: Identity = parse(p)?;
            id.meta.touch();
            v.upsert_identity(&id).map_err(vault_err)?;
            b.publish(TOPIC_VAULT_CHANGED, json!({ "kind": "identity", "id": id.id }));
            to_json(&id)
        },
    );

    let v = Arc::clone(&vault);
    router.register("vault.tunnels.list", move |_: &str, _: Value, _: &CallCtx| {
        let rules: Vec<PortForwardRule> = v
            .list_port_forwards()
            .map_err(vault_err)?
            .into_iter()
            .filter(|r| !r.meta.is_deleted())
            .collect();
        to_json(&rules)
    });

    let (v, b) = (Arc::clone(&vault), Arc::clone(&broker));
    router.register("vault.tunnels.upsert", move |_: &str, p: Value, _: &CallCtx| {
        let mut pf: PortForwardRule = parse(p)?;
        pf.meta.touch();
        v.upsert_port_forward(&pf).map_err(vault_err)?;
        b.publish(TOPIC_VAULT_CHANGED, json!({ "kind": "tunnel", "id": pf.id }));
        to_json(&pf)
    });

    let v = Arc::clone(&vault);
    router.register("vault.snippets.list", move |_: &str, _: Value, _: &CallCtx| {
        let snips: Vec<Snippet> = v
            .list_snippets()
            .map_err(vault_err)?
            .into_iter()
            .filter(|s| !s.meta.is_deleted())
            .collect();
        to_json(&snips)
    });

    let (v, b) = (Arc::clone(&vault), Arc::clone(&broker));
    router.register("vault.snippets.upsert", move |_: &str, p: Value, _: &CallCtx| {
        let mut s: Snippet = parse(p)?;
        s.meta.touch();
        v.upsert_snippet(&s).map_err(vault_err)?;
        b.publish(TOPIC_VAULT_CHANGED, json!({ "kind": "snippet", "id": s.id }));
        to_json(&s)
    });

    let v = Arc::clone(&vault);
    router.register("vault.templates.list", move |_: &str, _: Value, _: &CallCtx| {
        let tmpls: Vec<WorkspaceTemplate> = v
            .list_workspace_templates()
            .map_err(vault_err)?
            .into_iter()
            .filter(|t| !t.meta.is_deleted())
            .collect();
        to_json(&tmpls)
    });

    let (v, b) = (Arc::clone(&vault), Arc::clone(&broker));
    router.register("vault.templates.upsert", move |_: &str, p: Value, _: &CallCtx| {
        let mut t: WorkspaceTemplate = parse(p)?;
        t.meta.touch();
        v.upsert_workspace_template(&t).map_err(vault_err)?;
        b.publish(TOPIC_VAULT_CHANGED, json!({ "kind": "template", "id": t.id }));
        to_json(&t)
    });

    router.register(
        "vault.ssh_config.discover",
        move |_: &str, p: Value, _: &CallCtx| {
            let p: SshConfigPathParam = parse(p)?;
            let path = p
                .path
                .map(PathBuf::from)
                .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".ssh/config"));
            let hosts = discover_ssh_config_hosts(&path)
                .map_err(|e| RpcError::internal(format!("ssh_config discover: {e}")))?;
            to_json(&hosts)
        },
    );

    let v = Arc::clone(&vault);
    router.register(
        "vault.ssh_config.export",
        move |_: &str, _: Value, _: &CallCtx| {
            let snap = v.snapshot().map_err(vault_err)?;
            let exported: Vec<ExportedSshHost> = snap
                .active_hosts()
                .filter(|h| h.protocol == HostProtocol::Ssh)
                .filter_map(|h| zenterm_vault::resolve_host(&snap, h.id).ok())
                .map(|eff| ExportedSshHost {
                    alias: eff.host.label.replace(' ', "-"),
                    hostname: eff.hostname,
                    user: eff.username,
                    port: eff.port,
                    identity_file: eff.identity.as_ref().and_then(|i| i.key_path.clone()),
                    proxy_jump: eff.jump_host_id.and_then(|jid| {
                        snap.active_hosts()
                            .find(|h| h.id == jid)
                            .map(|h| h.label.replace(' ', "-"))
                    }),
                    forward_agent: eff.agent_forwarding,
                    server_alive_interval: Some(eff.keepalive_secs),
                })
                .collect();
            Ok(json!({ "config": export_hosts_to_ssh_config(&exported) }))
        },
    );

    let (v, s) = (Arc::clone(&vault), Arc::clone(&secrets));
    router.register("vault.sync.export", move |_: &str, p: Value, _: &CallCtx| {
        let p: SyncBundleParam = parse(p)?;
        let pass = SecretString::from(p.passphrase);
        let bytes = v
            .export_ztvault(&pass, p.include_secrets.then_some(s.as_ref()))
            .map_err(vault_err)?;
        std::fs::write(&p.path, &bytes)
            .map_err(|e| RpcError::internal(format!("write .ztvault failed: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p.path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(json!({ "ok": true, "bytes": bytes.len() }))
    });

    let (v, s, b) = (vault, secrets, broker);
    router.register("vault.sync.import", move |_: &str, p: Value, _: &CallCtx| {
        let p: SyncBundleParam = parse(p)?;
        let pass = SecretString::from(p.passphrase);
        let bytes =
            std::fs::read(&p.path).map_err(|e| RpcError::internal(format!("read .ztvault failed: {e}")))?;
        let report = v
            .import_and_merge_ztvault(&bytes, &pass, p.include_secrets.then_some(s.as_ref()))
            .map_err(vault_err)?;
        b.publish(TOPIC_VAULT_CHANGED, json!({ "kind": "sync_import" }));
        to_json(&report)
    });
}
