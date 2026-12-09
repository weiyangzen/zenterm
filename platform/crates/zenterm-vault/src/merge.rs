//! Conflict-free LWW + tombstone CRDT merger for [`VaultSnapshot`] (`V15` §2.1, `DEC-11`, `DEC-16`).
use crate::models::{CrdtMeta, VaultSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Summary of what changed during an import/merge operation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeReport {
    pub inserted: usize,
    pub updated: usize,
    pub tombstoned: usize,
    pub skipped_stale: usize,
    pub secrets_imported: usize,
}

fn merge_vec<T: Clone>(
    local: &[T],
    remote: &[T],
    id_of: fn(&T) -> Uuid,
    meta_of: fn(&T) -> &CrdtMeta,
    report: &mut MergeReport,
) -> Vec<T> {
    let mut map: BTreeMap<Uuid, T> = BTreeMap::new();
    for item in local {
        map.insert(id_of(item), item.clone());
    }
    for inc in remote {
        let id = id_of(inc);
        match map.get(&id) {
            None => {
                if meta_of(inc).is_deleted() {
                    report.tombstoned += 1;
                } else {
                    report.inserted += 1;
                }
                map.insert(id, inc.clone());
            }
            Some(cur) => {
                if meta_of(inc).wins_over(meta_of(cur)) {
                    if meta_of(inc).is_deleted() && !meta_of(cur).is_deleted() {
                        report.tombstoned += 1;
                    } else {
                        report.updated += 1;
                    }
                    map.insert(id, inc.clone());
                } else {
                    report.skipped_stale += 1;
                }
            }
        }
    }
    map.into_values().collect()
}

/// Deterministically merge `remote` into `local` using LWW `(updated_ms, rev)` and
/// tombstone preservation so newer local edits are never clobbered.
pub fn merge_snapshots(local: &VaultSnapshot, remote: &VaultSnapshot) -> (VaultSnapshot, MergeReport) {
    let mut report = MergeReport::default();
    let merged = VaultSnapshot {
        vaults: merge_vec(&local.vaults, &remote.vaults, |v| v.id, |v| &v.meta, &mut report),
        host_groups: merge_vec(
            &local.host_groups,
            &remote.host_groups,
            |g| g.id,
            |g| &g.meta,
            &mut report,
        ),
        hosts: merge_vec(&local.hosts, &remote.hosts, |h| h.id, |h| &h.meta, &mut report),
        identities: merge_vec(
            &local.identities,
            &remote.identities,
            |i| i.id,
            |i| &i.meta,
            &mut report,
        ),
        port_forwards: merge_vec(
            &local.port_forwards,
            &remote.port_forwards,
            |p| p.id,
            |p| &p.meta,
            &mut report,
        ),
        snippets: merge_vec(
            &local.snippets,
            &remote.snippets,
            |s| s.id,
            |s| &s.meta,
            &mut report,
        ),
        workspace_templates: merge_vec(
            &local.workspace_templates,
            &remote.workspace_templates,
            |t| t.id,
            |t| &t.meta,
            &mut report,
        ),
    };
    (merged, report)
}
