//! Prepared-statement CRUD for the 7 additive Vault tables (`V15` §2.1).
//!
//! All SQL statements are static string literals with bound parameters (zero
//! `format!`-assembled SQL), preserving `gate_plt_store` and T-15 security invariants.
use crate::error::Result;
use crate::store::Store;
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// Raw row in `vaults`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub sync_path: Option<String>,
    pub updated_ms: i64,
    pub rev: i64,
    pub deleted_ms: Option<i64>,
}

/// Raw row in `host_groups`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostGroupRow {
    pub id: String,
    pub vault_id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub defaults_json: String,
    pub sort_order: i64,
    pub updated_ms: i64,
    pub rev: i64,
    pub deleted_ms: Option<i64>,
}

/// Raw row in `hosts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRow {
    pub id: String,
    pub vault_id: String,
    pub group_id: Option<String>,
    pub label: String,
    pub protocol: String,
    pub hostname: String,
    pub port: i64,
    pub username: Option<String>,
    pub identity_id: Option<String>,
    pub jump_host_id: Option<String>,
    pub proxy_json: Option<String>,
    pub options_json: String,
    pub tags_json: String,
    pub favorite: bool,
    pub last_connected_ms: Option<i64>,
    pub updated_ms: i64,
    pub rev: i64,
    pub deleted_ms: Option<i64>,
}

/// Raw row in `identities`. Never holds plaintext secrets (`secret_ref` is opaque).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityRow {
    pub id: String,
    pub vault_id: String,
    pub label: String,
    pub username: Option<String>,
    pub auth_kind: String,
    pub secret_ref: Option<String>,
    pub key_path: Option<String>,
    pub cert_path: Option<String>,
    pub updated_ms: i64,
    pub rev: i64,
    pub deleted_ms: Option<i64>,
}

/// Raw row in `port_forwards`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortForwardRow {
    pub id: String,
    pub vault_id: String,
    pub host_id: String,
    pub label: String,
    pub kind: String,
    pub bind_host: String,
    pub bind_port: i64,
    pub target_host: Option<String>,
    pub target_port: Option<i64>,
    pub auto_start: bool,
    pub updated_ms: i64,
    pub rev: i64,
    pub deleted_ms: Option<i64>,
}

/// Raw row in `snippets`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetRow {
    pub id: String,
    pub vault_id: String,
    pub folder: String,
    pub label: String,
    pub body: String,
    pub variables_json: String,
    pub updated_ms: i64,
    pub rev: i64,
    pub deleted_ms: Option<i64>,
}

/// Raw row in `workspace_templates`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceTemplateRow {
    pub id: String,
    pub vault_id: String,
    pub label: String,
    pub layout_json: String,
    pub panes_json: String,
    pub updated_ms: i64,
    pub rev: i64,
    pub deleted_ms: Option<i64>,
}

impl Store {
    /// Additive vault schema level (`2` when all 7 STRICT vault tables are present).
    pub fn vault_schema_version(&self) -> Result<u32> {
        let count = self.read(crate::schema::vault_table_count)?;
        Ok(if count == 7 {
            crate::schema::VAULT_SCHEMA_VERSION
        } else {
            0
        })
    }

    pub fn upsert_vault_row(&self, r: &VaultRow) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO vaults (id, name, kind, sync_path, updated_ms, rev, deleted_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET
                   name = excluded.name,
                   kind = excluded.kind,
                   sync_path = excluded.sync_path,
                   updated_ms = excluded.updated_ms,
                   rev = excluded.rev,
                   deleted_ms = excluded.deleted_ms",
                params![
                    r.id,
                    r.name,
                    r.kind,
                    r.sync_path,
                    r.updated_ms,
                    r.rev,
                    r.deleted_ms
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_vault_rows(&self) -> Result<Vec<VaultRow>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT id, name, kind, sync_path, updated_ms, rev, deleted_ms
                 FROM vaults ORDER BY name, id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(VaultRow {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        sync_path: row.get(3)?,
                        updated_ms: row.get(4)?,
                        rev: row.get(5)?,
                        deleted_ms: row.get(6)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn upsert_host_group_row(&self, r: &HostGroupRow) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO host_groups
                   (id, vault_id, parent_id, name, defaults_json, sort_order, updated_ms, rev, deleted_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                   vault_id = excluded.vault_id,
                   parent_id = excluded.parent_id,
                   name = excluded.name,
                   defaults_json = excluded.defaults_json,
                   sort_order = excluded.sort_order,
                   updated_ms = excluded.updated_ms,
                   rev = excluded.rev,
                   deleted_ms = excluded.deleted_ms",
                params![
                    r.id,
                    r.vault_id,
                    r.parent_id,
                    r.name,
                    r.defaults_json,
                    r.sort_order,
                    r.updated_ms,
                    r.rev,
                    r.deleted_ms
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_host_group_rows(&self) -> Result<Vec<HostGroupRow>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT id, vault_id, parent_id, name, defaults_json, sort_order, updated_ms, rev, deleted_ms
                 FROM host_groups ORDER BY sort_order, name, id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(HostGroupRow {
                        id: row.get(0)?,
                        vault_id: row.get(1)?,
                        parent_id: row.get(2)?,
                        name: row.get(3)?,
                        defaults_json: row.get(4)?,
                        sort_order: row.get(5)?,
                        updated_ms: row.get(6)?,
                        rev: row.get(7)?,
                        deleted_ms: row.get(8)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn upsert_host_row(&self, r: &HostRow) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO hosts
                   (id, vault_id, group_id, label, protocol, hostname, port, username,
                    identity_id, jump_host_id, proxy_json, options_json, tags_json,
                    favorite, last_connected_ms, updated_ms, rev, deleted_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                 ON CONFLICT(id) DO UPDATE SET
                   vault_id = excluded.vault_id,
                   group_id = excluded.group_id,
                   label = excluded.label,
                   protocol = excluded.protocol,
                   hostname = excluded.hostname,
                   port = excluded.port,
                   username = excluded.username,
                   identity_id = excluded.identity_id,
                   jump_host_id = excluded.jump_host_id,
                   proxy_json = excluded.proxy_json,
                   options_json = excluded.options_json,
                   tags_json = excluded.tags_json,
                   favorite = excluded.favorite,
                   last_connected_ms = excluded.last_connected_ms,
                   updated_ms = excluded.updated_ms,
                   rev = excluded.rev,
                   deleted_ms = excluded.deleted_ms",
                params![
                    r.id,
                    r.vault_id,
                    r.group_id,
                    r.label,
                    r.protocol,
                    r.hostname,
                    r.port,
                    r.username,
                    r.identity_id,
                    r.jump_host_id,
                    r.proxy_json,
                    r.options_json,
                    r.tags_json,
                    i64::from(r.favorite),
                    r.last_connected_ms,
                    r.updated_ms,
                    r.rev,
                    r.deleted_ms
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_host_rows(&self) -> Result<Vec<HostRow>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT id, vault_id, group_id, label, protocol, hostname, port, username,
                        identity_id, jump_host_id, proxy_json, options_json, tags_json,
                        favorite, last_connected_ms, updated_ms, rev, deleted_ms
                 FROM hosts ORDER BY favorite DESC, label, id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    let fav: i64 = row.get(13)?;
                    Ok(HostRow {
                        id: row.get(0)?,
                        vault_id: row.get(1)?,
                        group_id: row.get(2)?,
                        label: row.get(3)?,
                        protocol: row.get(4)?,
                        hostname: row.get(5)?,
                        port: row.get(6)?,
                        username: row.get(7)?,
                        identity_id: row.get(8)?,
                        jump_host_id: row.get(9)?,
                        proxy_json: row.get(10)?,
                        options_json: row.get(11)?,
                        tags_json: row.get(12)?,
                        favorite: fav != 0,
                        last_connected_ms: row.get(14)?,
                        updated_ms: row.get(15)?,
                        rev: row.get(16)?,
                        deleted_ms: row.get(17)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn upsert_identity_row(&self, r: &IdentityRow) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO identities
                   (id, vault_id, label, username, auth_kind, secret_ref, key_path, cert_path, updated_ms, rev, deleted_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                   vault_id = excluded.vault_id,
                   label = excluded.label,
                   username = excluded.username,
                   auth_kind = excluded.auth_kind,
                   secret_ref = excluded.secret_ref,
                   key_path = excluded.key_path,
                   cert_path = excluded.cert_path,
                   updated_ms = excluded.updated_ms,
                   rev = excluded.rev,
                   deleted_ms = excluded.deleted_ms",
                params![
                    r.id,
                    r.vault_id,
                    r.label,
                    r.username,
                    r.auth_kind,
                    r.secret_ref,
                    r.key_path,
                    r.cert_path,
                    r.updated_ms,
                    r.rev,
                    r.deleted_ms
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_identity_rows(&self) -> Result<Vec<IdentityRow>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT id, vault_id, label, username, auth_kind, secret_ref, key_path, cert_path, updated_ms, rev, deleted_ms
                 FROM identities ORDER BY label, id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(IdentityRow {
                        id: row.get(0)?,
                        vault_id: row.get(1)?,
                        label: row.get(2)?,
                        username: row.get(3)?,
                        auth_kind: row.get(4)?,
                        secret_ref: row.get(5)?,
                        key_path: row.get(6)?,
                        cert_path: row.get(7)?,
                        updated_ms: row.get(8)?,
                        rev: row.get(9)?,
                        deleted_ms: row.get(10)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn upsert_port_forward_row(&self, r: &PortForwardRow) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO port_forwards
                   (id, vault_id, host_id, label, kind, bind_host, bind_port, target_host, target_port, auto_start, updated_ms, rev, deleted_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(id) DO UPDATE SET
                   vault_id = excluded.vault_id,
                   host_id = excluded.host_id,
                   label = excluded.label,
                   kind = excluded.kind,
                   bind_host = excluded.bind_host,
                   bind_port = excluded.bind_port,
                   target_host = excluded.target_host,
                   target_port = excluded.target_port,
                   auto_start = excluded.auto_start,
                   updated_ms = excluded.updated_ms,
                   rev = excluded.rev,
                   deleted_ms = excluded.deleted_ms",
                params![
                    r.id,
                    r.vault_id,
                    r.host_id,
                    r.label,
                    r.kind,
                    r.bind_host,
                    r.bind_port,
                    r.target_host,
                    r.target_port,
                    i64::from(r.auto_start),
                    r.updated_ms,
                    r.rev,
                    r.deleted_ms
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_port_forward_rows(&self) -> Result<Vec<PortForwardRow>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT id, vault_id, host_id, label, kind, bind_host, bind_port, target_host, target_port, auto_start, updated_ms, rev, deleted_ms
                 FROM port_forwards ORDER BY label, id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    let auto_start: i64 = row.get(9)?;
                    Ok(PortForwardRow {
                        id: row.get(0)?,
                        vault_id: row.get(1)?,
                        host_id: row.get(2)?,
                        label: row.get(3)?,
                        kind: row.get(4)?,
                        bind_host: row.get(5)?,
                        bind_port: row.get(6)?,
                        target_host: row.get(7)?,
                        target_port: row.get(8)?,
                        auto_start: auto_start != 0,
                        updated_ms: row.get(10)?,
                        rev: row.get(11)?,
                        deleted_ms: row.get(12)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn upsert_snippet_row(&self, r: &SnippetRow) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO snippets
                   (id, vault_id, folder, label, body, variables_json, updated_ms, rev, deleted_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                   vault_id = excluded.vault_id,
                   folder = excluded.folder,
                   label = excluded.label,
                   body = excluded.body,
                   variables_json = excluded.variables_json,
                   updated_ms = excluded.updated_ms,
                   rev = excluded.rev,
                   deleted_ms = excluded.deleted_ms",
                params![
                    r.id,
                    r.vault_id,
                    r.folder,
                    r.label,
                    r.body,
                    r.variables_json,
                    r.updated_ms,
                    r.rev,
                    r.deleted_ms
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_snippet_rows(&self) -> Result<Vec<SnippetRow>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT id, vault_id, folder, label, body, variables_json, updated_ms, rev, deleted_ms
                 FROM snippets ORDER BY folder, label, id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(SnippetRow {
                        id: row.get(0)?,
                        vault_id: row.get(1)?,
                        folder: row.get(2)?,
                        label: row.get(3)?,
                        body: row.get(4)?,
                        variables_json: row.get(5)?,
                        updated_ms: row.get(6)?,
                        rev: row.get(7)?,
                        deleted_ms: row.get(8)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn upsert_workspace_template_row(&self, r: &WorkspaceTemplateRow) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO workspace_templates
                   (id, vault_id, label, layout_json, panes_json, updated_ms, rev, deleted_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                   vault_id = excluded.vault_id,
                   label = excluded.label,
                   layout_json = excluded.layout_json,
                   panes_json = excluded.panes_json,
                   updated_ms = excluded.updated_ms,
                   rev = excluded.rev,
                   deleted_ms = excluded.deleted_ms",
                params![
                    r.id,
                    r.vault_id,
                    r.label,
                    r.layout_json,
                    r.panes_json,
                    r.updated_ms,
                    r.rev,
                    r.deleted_ms
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_workspace_template_rows(&self) -> Result<Vec<WorkspaceTemplateRow>> {
        self.read(|c| {
            let mut stmt = c.prepare(
                "SELECT id, vault_id, label, layout_json, panes_json, updated_ms, rev, deleted_ms
                 FROM workspace_templates ORDER BY label, id",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(WorkspaceTemplateRow {
                        id: row.get(0)?,
                        vault_id: row.get(1)?,
                        label: row.get(2)?,
                        layout_json: row.get(3)?,
                        panes_json: row.get(4)?,
                        updated_ms: row.get(5)?,
                        rev: row.get(6)?,
                        deleted_ms: row.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }
}
