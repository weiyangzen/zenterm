//! `zenterm-hosts-view` — Termius-replacement Hosts, Groups, Identities, Known Hosts,
//! BYO Encrypted Sync, Port Forwarding Tunnels, Snippets + Multi-Host Runner,
//! Group → Bento Grid, and Workspace Templates (`V15` §2.4 & §3.3).
#![forbid(unsafe_code)]

pub mod model;
pub mod view;

pub use model::{
    BatchRunnerBridge, GroupDraft, HostDraft, HostsModel, HostsSection, IdentityDraft, KeygenDraft,
    KnownHostRow, NullBridges, SnippetDraft, SyncDraft, TunnelBridge, TunnelDraft,
};
pub use view::{HostsBlock, HostsView};

use gpui::{App, AppContext, Window};
use std::rc::Rc;
use std::sync::Arc;
use zenterm_secrets::SecretStore;
use zenterm_vault::VaultStore;
use zenterm_view_api::host::{BlockView, BlockViewFactory, ShellHostApi};
use zenterm_view_api::{BlockSpec, view_kind};

/// Factory producing `hosts`, `tunnels`, or `snippets` views backed by one shared [`VaultStore`].
#[derive(Clone)]
pub struct VaultViewFactory {
    kind: &'static str,
    title: &'static str,
    initial_section: HostsSection,
    vault: Arc<VaultStore>,
    secrets: Arc<dyn SecretStore>,
    tunnels: Arc<dyn TunnelBridge>,
    batch: Arc<dyn BatchRunnerBridge>,
}

impl VaultViewFactory {
    pub fn hosts(
        vault: Arc<VaultStore>,
        secrets: Arc<dyn SecretStore>,
        tunnels: Arc<dyn TunnelBridge>,
        batch: Arc<dyn BatchRunnerBridge>,
    ) -> Self {
        Self {
            kind: view_kind::HOSTS,
            title: "Hosts",
            initial_section: HostsSection::Hosts,
            vault,
            secrets,
            tunnels,
            batch,
        }
    }

    pub fn tunnels(
        vault: Arc<VaultStore>,
        secrets: Arc<dyn SecretStore>,
        tunnels: Arc<dyn TunnelBridge>,
        batch: Arc<dyn BatchRunnerBridge>,
    ) -> Self {
        Self {
            kind: view_kind::TUNNELS,
            title: "Tunnels",
            initial_section: HostsSection::Tunnels,
            vault,
            secrets,
            tunnels,
            batch,
        }
    }

    pub fn snippets(
        vault: Arc<VaultStore>,
        secrets: Arc<dyn SecretStore>,
        tunnels: Arc<dyn TunnelBridge>,
        batch: Arc<dyn BatchRunnerBridge>,
    ) -> Self {
        Self {
            kind: view_kind::SNIPPETS,
            title: "Snippets",
            initial_section: HostsSection::Snippets,
            vault,
            secrets,
            tunnels,
            batch,
        }
    }
}

impl BlockViewFactory for VaultViewFactory {
    fn kind(&self) -> &'static str {
        self.kind
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        _window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let model = HostsModel::new(
            Arc::clone(&self.vault),
            Arc::clone(&self.secrets),
            Arc::clone(&self.tunnels),
            Arc::clone(&self.batch),
            self.initial_section,
        );
        let spec_clone = spec.clone();
        let view = cx.new(|cx| HostsView::new(spec_clone, host, model, cx));
        Ok(Box::new(HostsBlock::new(spec, self.kind, self.title, view)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_secrets::{MemoryStore, SecretString};
    use zenterm_vault::{AuthKind, KdfParams, PortForwardRule};

    #[test]
    fn hosts_model_crud_import_export_grid_and_snippets() {
        let dir = tempfile::tempdir().unwrap();
        let ssh_cfg = dir.path().join("config");
        let kh = dir.path().join("known_hosts");
        std::fs::write(
            &ssh_cfg,
            "Host edge-eu\n  HostName 10.2.0.5\n  User deploy\n  Port 2222\n",
        )
        .unwrap();
        std::fs::write(
            &kh,
            "example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHREkbfA/C60gXoIfO/tGVc/ojdSNy/W0rPjo6L9wbeu\n",
        )
        .unwrap();

        let vault = Arc::new(VaultStore::open_in_memory().unwrap());
        let secrets = Arc::new(MemoryStore::new());
        let null = Arc::new(NullBridges);

        let mut model = HostsModel::with_paths(
            Arc::clone(&vault),
            secrets.clone(),
            null.clone(),
            null,
            HostsSection::Hosts,
            ssh_cfg,
            kh.clone(),
        );
        assert_eq!(model.discovered.len(), 1);
        assert_eq!(model.known_hosts.len(), 1);

        // Import from ~/.ssh/config + group + bento grid
        let grp = model.create_group("Production", None).unwrap();
        let mut h = model.import_discovered_host(0).unwrap();
        h.group_id = Some(grp.id);
        vault.upsert_host(&h).unwrap();
        model.refresh();
        assert_eq!(model.filtered_hosts().len(), 1);

        let (rows, cols, specs, title) = model.build_group_bento_grid(grp.id).unwrap();
        assert_eq!((rows, cols, specs.len(), title.as_str()), (1, 1, 1, "Production"));

        // Identity stores secret in MemoryStore, never plaintext
        let ident = model
            .create_identity(
                "Prod Pass",
                Some("ops".into()),
                AuthKind::Password,
                None,
                None,
                Some(SecretString::from("my-pw".to_string())),
            )
            .unwrap();
        assert!(ident.secret_ref.is_some());

        // Tunnel rule formatting
        let pf = PortForwardRule::new_local(h.vault_id, h.id, "DB", 5432, "127.0.0.1", 5432);
        model.save_tunnel_rule(pf.clone()).unwrap();
        assert!(HostsModel::format_tunnel_rule(&pf).contains("-L 127.0.0.1:5432"));

        // Snippet + variable render
        let snip = model
            .save_snippet("ops", "Logs", "tail -n {{n}} /var/log/syslog")
            .unwrap();
        model.selected_snippet = Some(snip.id);
        model.snippet_var_values.insert("n".into(), "40".into());
        assert_eq!(
            model.render_selected_snippet().as_deref(),
            Some("tail -n 40 /var/log/syslog")
        );

        // Export & re-import .ztvault
        let bundle_path = dir.path().join("sync.ztvault");
        let pass = SecretString::from("sync-secret".to_string());
        let nbytes = model
            .export_ztvault_file(&bundle_path, &pass, true, Some(KdfParams::fast_for_tests()))
            .unwrap();
        assert!(nbytes > 64);
        let rep = model.import_ztvault_file(&bundle_path, &pass, true).unwrap();
        assert_eq!(rep.secrets_imported, 1);

        // Remove known_hosts entry
        model.remove_known_host_line(0).unwrap();
        assert!(model.known_hosts.is_empty());
    }
}
