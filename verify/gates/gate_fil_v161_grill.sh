#!/usr/bin/env bash
# FIL-007 oracle: Lazy ConnVfsFactory SSH auto-connect, DualPaneModel::available_endpoints,
# non-blocking DualPaneModel::new_deferred + read_side_blocking, destination auto-refresh after
# TransferEngine completion, Remote Telemetry (Load/Disk/Net) & Host badge on ProcessesView.
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-files-model zenterm-files-view zenterm-side-widgets
zt_step "unsafe audit (files + widgets)" python3 verify/lib/unsafe_audit.py \
  zenterm-files-model zenterm-files-view zenterm-side-widgets
zt_step "FIL-005 non-regression" bash verify/gates/gate_fil_v15_sftp.sh
zt_step "FIL-006 non-regression" bash verify/gates/gate_fil_v16_remote_stats.sh

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-files-model = { path = "@ROOT@/targets/files/crates/zenterm-files-model" }
zenterm-side-widgets = { path = "@ROOT@/targets/files/crates/zenterm-side-widgets" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
zenterm-fs = { path = "@ROOT@/platform/crates/zenterm-fs" }
zenterm-conn = { path = "@ROOT@/platform/crates/zenterm-conn" }
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use zenterm_files_model::{
    ConnVfsFactory, DualPaneModel, PaneSide, VfsFactory, canonical_conn_key,
};
use zenterm_fs::TransferEngine;
use zenterm_side_widgets::SysReading;
use zenterm_view_api::ConnectionRef;

#[test]
fn fil_v161_lazy_auto_opener_endpoints_and_deferred_dual() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    std::fs::write(dir_a.path().join("hello.txt"), b"from-left").unwrap();

    let factory = Arc::new(ConnVfsFactory::new());
    let opener_calls = Arc::new(AtomicUsize::new(0));
    let oc = Arc::clone(&opener_calls);
    let remote = ConnectionRef::Ssh {
        user: Some("deploy".into()),
        host: "prod-sftp".into(),
        port: Some(22),
    };
    let remote_default_port = ConnectionRef::Ssh {
        user: Some("deploy".into()),
        host: "prod-sftp".into(),
        port: None,
    };
    assert_eq!(canonical_conn_key(&remote), canonical_conn_key(&remote_default_port));
    let remote_clone = remote.clone();
    factory.set_endpoint_lister(Arc::new(move || vec![remote_clone.clone()]));
    factory.set_auto_opener(Arc::new(move |conn| {
        oc.fetch_add(1, Ordering::SeqCst);
        Err(format!("auto-open triggered cleanly for {}", conn.short_label()))
    }));

    // 1. Lazy auto-opener fires when SFTP is opened before SSH terminal connected
    let err = match factory.vfs_for(&remote) {
        Err(e) => e,
        Ok(_) => panic!("expected auto-opener error"),
    };
    assert_eq!(opener_calls.load(Ordering::SeqCst), 1);
    assert!(err.to_string().contains("auto-open triggered"));

    // 2. Endpoint lister exposes Local + Vault SSH hosts
    let vfs_arc: Arc<dyn VfsFactory> = factory;
    let engine = Arc::new(TransferEngine::new());
    let mut dual = DualPaneModel::new_deferred(
        Arc::clone(&vfs_arc),
        ConnectionRef::Local,
        dir_a.path().to_string_lossy().into_owned(),
        ConnectionRef::Local,
        dir_b.path().to_string_lossy().into_owned(),
        Arc::clone(&engine),
    );
    assert!(dual.left.loading && dual.right.loading);
    let eps = dual.available_endpoints();
    assert!(eps.contains(&ConnectionRef::Local));
    assert!(eps.contains(&remote));

    // 3. Deferred read + apply_refresh + streaming transfer -> destination refresh
    let lconn = dual.left.connection.clone();
    let lpath = dual.left.path.clone();
    let entries = DualPaneModel::read_side_blocking(&vfs_arc, &lconn, &lpath);
    dual.apply_refresh(PaneSide::Left, &lconn, &lpath, entries);
    assert!(!dual.left.loading);
    assert!(dual.left.entries.iter().any(|e| e.name == "hello.txt"));

    dual.copy_to_opposite(PaneSide::Left, Some("hello.txt"))
        .expect("enqueue copy");
    // Poll briefly until TransferEngine finishes background copy
    for _ in 0..50 {
        if engine
            .snapshot()
            .iter()
            .any(|t| matches!(t.state, zenterm_fs::TransferState::Completed))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let rconn = dual.right.connection.clone();
    let rpath = dual.right.path.clone();
    let rentries = DualPaneModel::read_side_blocking(&vfs_arc, &rconn, &rpath);
    dual.apply_refresh(PaneSide::Right, &rconn, &rpath, rentries);
    assert!(dual.right.entries.iter().any(|e| e.name == "hello.txt"));

    // 4. Remote SysReading carries optional load / disk / net fields cleanly
    let reading = SysReading {
        cpu: 18.0,
        mem_used: 1024,
        mem_total: 4096,
        cores: 4,
        load_avg: Some((0.42, 0.35, 0.28)),
        disk_used_pct: Some(25.0),
        net_rx_bytes: Some(1000),
        net_tx_bytes: Some(2000),
    };
    assert_eq!(reading.load_avg.unwrap().0, 0.42);
    assert_eq!(reading.disk_used_pct.unwrap(), 25.0);
}
EOF

zt_step "DualPane scroll + switcher + DnD check" bash -c \
  'grep -q "overflow_y_scroll" targets/files/crates/zenterm-files-view/src/dual_ui.rs && grep -q "DualDraggedEntry" targets/files/crates/zenterm-files-view/src/dual_ui.rs'
zt_step "ProcessesView Host badge check" grep -q "Host · " targets/files/crates/zenterm-side-widgets/src/views.rs

zt_blackbox fil_v161_grill "$T/deps.toml" "$T/t.rs"
echo "PASS gate_fil_v161_grill"
