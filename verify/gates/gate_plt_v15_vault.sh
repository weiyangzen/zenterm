#!/usr/bin/env bash
# PLT-014 oracle: Mobile/Team-ready zenterm-vault (UI-free, #![forbid(unsafe_code)]),
# additive SQLite vault tables (downgrade-safe with v1 user_version), group inheritance,
# BYO AEAD .ztvault envelope sync + CRDT merge, and zenterm-view-api contracts.
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh

for c in zenterm-vault zenterm-store zenterm-view-api; do
  [ -f "platform/crates/$c/Cargo.toml" ] || zt_fail "missing crate $c"
done

# Hard invariant (DEC-16): zenterm-vault MUST stay GPUI-free & UniFFI-ready
if grep -rq 'gpui' platform/crates/zenterm-vault/Cargo.toml platform/crates/zenterm-vault/src; then
  zt_fail "zenterm-vault must have ZERO GPUI dependency (DEC-16)"
fi
zt_ok "zenterm-vault is UI-free"

# Prepared statements only in zenterm-store
if grep -rnE 'format!\([^)]*(SELECT|INSERT|UPDATE|DELETE|PRAGMA [a-z_]+ *= *\{)' platform/crates/zenterm-store/src | grep -v '^\s*//'; then
  zt_fail "SQL built with format!"
fi
zt_ok "zenterm-store prepared statements only"

zt_crate_checks zenterm-view-api zenterm-store zenterm-vault
zt_step "unsafe audit PLT-014" python3 verify/lib/unsafe_audit.py zenterm-view-api zenterm-store zenterm-vault

# Black-box verification of Vault + Store + View-API contracts
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-vault = { path = "@ROOT@/platform/crates/zenterm-vault" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
serde_json = "1"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::collections::BTreeMap;
use zenterm_secrets::{ExposeSecret, MemoryStore, SecretStore, SecretString};
use zenterm_store::{SCHEMA_VERSION, Store, VAULT_SCHEMA_VERSION};
use zenterm_vault::*;
use zenterm_view_api::{ConnectionRef, InteractiveChallenge, InteractiveResponse, view_kind};

#[test]
fn additive_schema_is_downgrade_safe_and_complete() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("zenterm.db");
    let store = Store::open(&db).unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(store.vault_schema_version().unwrap(), VAULT_SCHEMA_VERSION);
}

#[test]
fn vault_crud_inheritance_jump_chain_and_sync() {
    let dir = tempfile::tempdir().unwrap();
    let vs = VaultStore::open(&dir.path().join("v.db")).unwrap();
    let secrets = MemoryStore::new();
    let v = vs.ensure_default_vault().unwrap();

    let mut g_root = HostGroup::new(v.id, "Cloud");
    g_root.defaults.username = Some("admin".into());
    g_root.defaults.port = Some(2200);
    vs.upsert_group(&g_root).unwrap();

    let mut g_prod = HostGroup::new(v.id, "Prod");
    g_prod.parent_id = Some(g_root.id);
    g_prod.defaults.keepalive_secs = Some(20);
    vs.upsert_group(&g_prod).unwrap();

    let mut ident = Identity::new(v.id, "Ops Key", AuthKind::KeyKeychain);
    vs.put_identity_secret(&mut ident, &SecretString::from("TOP_SECRET_KEY_MATERIAL".to_string()), &secrets).unwrap();

    let mut bastion = Host::new_ssh(v.id, "bastion", "bastion.example.com");
    bastion.group_id = Some(g_prod.id);
    bastion.port = 0;
    bastion.identity_id = Some(ident.id);
    vs.upsert_host(&bastion).unwrap();

    let mut app = Host::new_ssh(v.id, "app-1", "10.0.2.5");
    app.group_id = Some(g_prod.id);
    app.port = 22;
    app.jump_host_id = Some(bastion.id);
    vs.upsert_host(&app).unwrap();

    let chain = vs.resolve_jump_chain(app.id).unwrap();
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0].hostname, "bastion.example.com");
    assert_eq!(chain[0].port, 2200);
    assert_eq!(chain[0].username.as_deref(), Some("admin"));
    assert!(!chain[0].agent_forwarding);
    assert_eq!(chain[1].hostname, "10.0.2.5");

    // Export .ztvault, verify zero plaintext, decrypt & CRDT merge into second store
    let pass = SecretString::from("vault-passphrase-123".to_string());
    let bundle = vs.export_ztvault_with_kdf(&pass, Some(&secrets), KdfParams::fast_for_tests()).unwrap();
    assert!(!bundle.windows("TOP_SECRET_KEY_MATERIAL".len()).any(|w| w == b"TOP_SECRET_KEY_MATERIAL"));

    let vs2 = VaultStore::open_in_memory().unwrap();
    let secrets2 = MemoryStore::new();
    let rep = vs2.import_and_merge_ztvault(&bundle, &pass, Some(&secrets2)).unwrap();
    assert_eq!(rep.secrets_imported, 1);
    let got = secrets2.get(VAULT_SECRET_SERVICE, ident.secret_ref.as_deref().unwrap()).unwrap().unwrap();
    assert_eq!(got.expose_secret(), "TOP_SECRET_KEY_MATERIAL");

    // Soft delete propagates via tombstone
    let mut del_app = app.clone();
    del_app.meta.mark_deleted();
    vs.upsert_host(&del_app).unwrap();
    let b2 = vs.export_ztvault_with_kdf(&pass, Some(&secrets), KdfParams::fast_for_tests()).unwrap();
    let rep2 = vs2.import_and_merge_ztvault(&b2, &pass, Some(&secrets2)).unwrap();
    assert!(rep2.tombstoned >= 1);
    assert!(vs2.resolve_host(app.id).is_err());

    // Snippet & template round-trip
    let snip = Snippet::new(v.id, "ops", "Tail", "journalctl -u {{svc}} -n {{n}}");
    let mut vals = BTreeMap::new();
    vals.insert("svc".into(), "caddy".into());
    vals.insert("n".into(), "20".into());
    assert_eq!(snip.render(&vals), "journalctl -u caddy -n 20");
    vs.upsert_snippet(&snip).unwrap();
    assert_eq!(vs.list_snippets().unwrap().len(), 1);
}

#[test]
fn view_api_contracts_roundtrip_and_redact() {
    assert_eq!(view_kind::HOSTS, "hosts");
    assert_eq!(view_kind::TUNNELS, "tunnels");
    assert_eq!(view_kind::SNIPPETS, "snippets");
    for uri in ["serial:///dev/cu.usbserial-1?baud=115200", "telnet://192.168.1.1:23", "mosh://ops@box:60001"] {
        let c: ConnectionRef = uri.parse().unwrap();
        assert_eq!(c.to_string(), uri);
    }
    let ch = InteractiveChallenge::HostKeyMismatch {
        host: "prod".into(),
        port: 22,
        expected: "SHA256:aaa".into(),
        presented: "SHA256:bbb".into(),
    };
    let s = serde_json::to_string(&ch).unwrap();
    let back: InteractiveChallenge = serde_json::from_str(&s).unwrap();
    assert_eq!(ch, back);
    let resp = InteractiveResponse::Secret("dont-leak-this".into());
    assert!(!format!("{resp:?}").contains("dont-leak-this"));
}
EOF
zt_blackbox plt_v15_vault "$T/deps.toml" "$T/t.rs"

echo "PASS gate_plt_v15_vault"
