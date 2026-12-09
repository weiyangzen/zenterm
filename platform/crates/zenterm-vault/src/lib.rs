//! `zenterm-vault` — UI-free, UniFFI-ready local-first Vault, group inheritance,
//! CRDT merge, and AEAD `.ztvault` envelope sync core (`V15` §2.1, `DEC-11`, `DEC-16`).
//!
//! Security guarantees:
//! * `#![forbid(unsafe_code)]` and zero GPUI dependency (desktop + mobile UniFFI shared core).
//! * Plaintext passwords, key passphrases, and private key blobs NEVER touch SQLite,
//!   `VaultSnapshot`, or logs — only opaque `secret_ref` keys stored in `zenterm-secrets`
//!   or inside the AEAD-encrypted payload of a `.ztvault` bundle.
//! * SSH agent forwarding defaults `false` even through multi-level group inheritance.
#![forbid(unsafe_code)]

pub mod crypto;
pub mod error;
pub mod merge;
pub mod models;
pub mod repo;
pub mod resolve;

pub use crypto::{
    DecryptedBundle, KdfParams, VAULT_SECRET_SERVICE, decrypt_vault, export_vault, export_vault_with_kdf,
};
pub use error::VaultError;
pub use merge::{MergeReport, merge_snapshots};
pub use models::{
    AuthKind, CrdtMeta, GroupDefaults, Host, HostGroup, HostOptions, HostProtocol, Identity, PortForwardKind,
    PortForwardRule, ProxySpec, Snippet, SnippetVariable, TemplatePaneSpec, Vault, VaultKind, VaultSnapshot,
    WorkspaceTemplate, extract_snippet_variables, new_uuid, now_ms,
};
pub use repo::VaultStore;
pub use resolve::{EffectiveHost, MAX_GROUP_DEPTH, MAX_JUMP_HOPS, resolve_host, resolve_jump_chain};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use zenterm_secrets::{ExposeSecret, MemoryStore, SecretStore, SecretString};

    #[test]
    fn group_inheritance_and_cycle_guard() {
        let mut snap = VaultSnapshot::default();
        let vault = Vault::new_personal("Personal");
        let vid = vault.id;
        snap.vaults.push(vault);

        let mut root = HostGroup::new(vid, "Prod");
        root.defaults.username = Some("ops".into());
        root.defaults.port = Some(2222);
        root.defaults.keepalive_secs = Some(45);
        root.defaults.theme = Some("Dark".into());

        let mut child = HostGroup::new(vid, "EU-West");
        child.parent_id = Some(root.id);
        child.defaults.username = Some("eu-ops".into());

        let mut host = Host::new_ssh(vid, "api-01", "10.0.1.10");
        host.group_id = Some(child.id);
        host.port = 0; // inherit from group

        let hid = host.id;
        snap.host_groups.push(root.clone());
        snap.host_groups.push(child.clone());
        snap.hosts.push(host);

        let eff = resolve_host(&snap, hid).unwrap();
        assert_eq!(eff.username.as_deref(), Some("eu-ops"));
        assert_eq!(eff.port, 2222);
        assert_eq!(eff.keepalive_secs, 45);
        assert_eq!(eff.theme.as_deref(), Some("Dark"));
        assert!(!eff.agent_forwarding, "agent forwarding defaults false");
        assert_eq!(eff.group_lineage.len(), 2);

        // Introduce a cycle: root -> child -> root
        snap.host_groups[0].parent_id = Some(child.id);
        assert!(matches!(
            resolve_host(&snap, hid),
            Err(VaultError::CycleDetected {
                kind: "host_group",
                ..
            })
        ));
    }

    #[test]
    fn ztvault_envelope_roundtrip_tamper_and_crdt_merge() {
        let store_a = VaultStore::open_in_memory().unwrap();
        let secrets_a = MemoryStore::new();
        let v = store_a.ensure_default_vault().unwrap();

        let mut ident = Identity::new(v.id, "Prod Key", AuthKind::Password);
        ident.username = Some("deploy".into());
        store_a
            .put_identity_secret(
                &mut ident,
                &SecretString::from("super-secret-pw".to_string()),
                &secrets_a,
            )
            .unwrap();

        let mut h1 = Host::new_ssh(v.id, "web-1", "10.0.0.1");
        h1.identity_id = Some(ident.id);
        store_a.upsert_host(&h1).unwrap();

        // Confirm zero plaintext in SQLite rows
        let rows = store_a.store().list_identity_rows().unwrap();
        assert!(!format!("{rows:?}").contains("super-secret-pw"));

        let pass = SecretString::from("correct horse battery staple".to_string());
        let bundle = store_a
            .export_ztvault_with_kdf(&pass, Some(&secrets_a), KdfParams::fast_for_tests())
            .unwrap();
        assert!(
            !bundle
                .windows("super-secret-pw".len())
                .any(|w| w == b"super-secret-pw"),
            "plaintext secret must never appear in .ztvault bytes"
        );

        // Wrong passphrase fails closed
        let wrong = SecretString::from("wrong-pass".to_string());
        assert!(matches!(
            decrypt_vault(&bundle, &wrong),
            Err(VaultError::AuthenticationFailed)
        ));

        // Tampered header AAD fails closed
        let mut tampered = bundle.clone();
        tampered[20] ^= 0x01;
        assert!(decrypt_vault(&tampered, &pass).is_err());

        // Import into B, edit locally newer on B, re-import stale A bundle -> B edit survives!
        let store_b = VaultStore::open_in_memory().unwrap();
        let secrets_b = MemoryStore::new();
        let rep = store_b
            .import_and_merge_ztvault(&bundle, &pass, Some(&secrets_b))
            .unwrap();
        assert!(rep.inserted >= 2);
        assert_eq!(rep.secrets_imported, 1);
        let recovered = secrets_b
            .get(VAULT_SECRET_SERVICE, ident.secret_ref.as_deref().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(recovered.expose_secret(), "super-secret-pw");

        let mut b_host = store_b
            .list_hosts()
            .unwrap()
            .into_iter()
            .find(|h| h.id == h1.id)
            .unwrap();
        b_host.label = "web-1-renamed-on-b".into();
        b_host.meta.touch();
        b_host.meta.touch();
        store_b.upsert_host(&b_host).unwrap();

        let rep2 = store_b
            .import_and_merge_ztvault(&bundle, &pass, Some(&secrets_b))
            .unwrap();
        assert!(rep2.skipped_stale >= 1);
        let after = store_b
            .list_hosts()
            .unwrap()
            .into_iter()
            .find(|h| h.id == h1.id)
            .unwrap();
        assert_eq!(after.label, "web-1-renamed-on-b");
    }

    #[test]
    fn snippet_variable_extraction_and_render() {
        let vid = new_uuid();
        let s = Snippet::new(
            vid,
            "deploy",
            "Restart",
            "systemctl restart {{service}} && tail -n {{lines}} /var/log/{{service}}.log",
        );
        assert_eq!(
            s.variables.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            vec!["service", "lines"]
        );
        let mut vals = BTreeMap::new();
        vals.insert("service".into(), "nginx".into());
        vals.insert("lines".into(), "50".into());
        assert_eq!(
            s.render(&vals),
            "systemctl restart nginx && tail -n 50 /var/log/nginx.log"
        );
    }
}
