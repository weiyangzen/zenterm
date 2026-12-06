use super::*;
use zenterm_core::{AccentToken, Block, ConnectionRef, Tab, TabKind, Workspace};
use zenterm_secrets::{ExposeSecret, MemoryStore};

struct Fixture {
    _dir: tempfile::TempDir,
    router: Router,
    store: Arc<Store>,
    mem: Arc<MemoryStore>,
    svc: Arc<EnvService>,
    registry: SecretRegistry,
    config_dir: PathBuf,
    data_dir: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let config_dir = dir.path().join("config");
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let store = Arc::new(Store::open_in_memory().unwrap());
    let mem = Arc::new(MemoryStore::new());
    let registry = SecretRegistry::new();
    let svc = EnvService::new(EnvDeps {
        store: Arc::clone(&store),
        config_dir: config_dir.clone(),
        data_dir: data_dir.clone(),
        home: "/home/u".into(),
        secrets: Arc::clone(&mem) as Arc<dyn SecretStore>,
        registry: Some(registry.clone()),
    });
    let router = Router::new();
    svc.register(&router);
    Fixture {
        _dir: dir,
        router,
        store,
        mem,
        svc,
        registry,
        config_dir,
        data_dir,
    }
}

impl Fixture {
    fn call(&self, m: &str, p: Value) -> Result<Value, RpcError> {
        let ctx = CallCtx {
            peer_uid: 0,
            peer_pid: None,
            conn_id: 1,
        };
        self.router.dispatch(m, p, &ctx)
    }

    fn seed(&self) -> (Workspace, Tab, Block) {
        let w = Workspace::new("/proj", ConnectionRef::Local, AccentToken::Sage);
        self.store.put_workspace(&w).unwrap();
        let t = Tab::new(w.id.clone(), TabKind::Main, "main", "/proj");
        self.store.put_tab(&t).unwrap();
        let b = Block::new(t.id.clone(), "term");
        self.store.put_block(&b).unwrap();
        (w, t, b)
    }

    fn secret(&self, account: &str) -> Option<String> {
        self.mem
            .get(SECRET_SERVICE, account)
            .unwrap()
            .map(|s| s.expose_secret().to_owned())
    }
}

#[test]
fn get_set_round_trip_every_scope_and_meta_shape() {
    let f = fixture();
    let (w, t, _) = f.seed();
    assert_eq!(
        f.call("env.get", json!({"scope": "global"})).unwrap(),
        json!({"entries": {}})
    );
    for scope in [
        "global".to_owned(),
        format!("ws:{}", w.id),
        format!("tab:{}", t.id),
    ] {
        let entries = json!({"A": "1", "P": {"prepend": ["~/bin"]}, "U": {"unset": true}});
        f.call("env.set", json!({"scope": scope, "entries": entries}))
            .unwrap();
        assert_eq!(
            f.call("env.get", json!({"scope": scope})).unwrap()["entries"],
            entries
        );
    }
    let stored = f.store.get_workspace(&w.id).unwrap().unwrap();
    assert_eq!(stored.meta["env"]["A"], json!("1"));
    // clearing removes the meta key and the [env] table
    f.call("env.set", json!({"scope": format!("ws:{}", w.id), "entries": {}}))
        .unwrap();
    assert!(
        !f.store
            .get_workspace(&w.id)
            .unwrap()
            .unwrap()
            .meta
            .contains_key("env")
    );
    f.call("env.set", json!({"scope": "global", "entries": {}}))
        .unwrap();
    let toml = std::fs::read_to_string(f.config_dir.join("settings.toml")).unwrap();
    assert!(!toml.contains("[env]"), "{toml}");
}

#[test]
fn secret_values_are_stored_masked_registered_and_indexed() {
    let f = fixture();
    let (w, t, b) = f.seed();
    let scope = format!("ws:{}", w.id);
    f.call(
        "env.set",
        json!({"scope": scope, "entries": {"K": {"secret": true, "value": "needle-42"}}}),
    )
    .unwrap();
    // A PAGE value derived from the TAB secret is masked too.
    f.call(
        "env.set",
        json!({"scope": format!("tab:{}", t.id), "entries": {"AUTH": "Bearer ${K}"}}),
    )
    .unwrap();
    assert_eq!(f.secret(&format!("{scope}/K")).as_deref(), Some("needle-42"));
    assert_eq!(f.registry.redact("x needle-42 y"), "x *** y");
    let got = f.call("env.get", json!({"scope": scope})).unwrap();
    assert_eq!(got["entries"]["K"], json!({"secret": true}));
    let ex = f.call("env.explain", json!({"block": b.id})).unwrap();
    assert!(!ex.to_string().contains("needle-42"));
    let auth = ex["vars"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "AUTH")
        .unwrap();
    assert_eq!(
        (auth["value"].clone(), auth["secret"].clone()),
        (json!(SECRET_MASK), json!(true))
    );
    let meta = serde_json::to_string(&f.store.get_workspace(&w.id).unwrap().unwrap().meta).unwrap();
    assert!(!meta.contains("needle-42"));
    let index = std::fs::read_to_string(f.data_dir.join(INDEX_FILE)).unwrap();
    assert!(index.contains(&format!("{scope}/K")) && !index.contains("needle-42"));

    // re-setting the marker without a value keeps the stored secret
    f.call(
        "env.set",
        json!({"scope": scope, "entries": {"K": {"secret": true}}}),
    )
    .unwrap();
    assert_eq!(f.secret(&format!("{scope}/K")).as_deref(), Some("needle-42"));
    // turning it into a plain value deletes the stored secret
    f.call("env.set", json!({"scope": scope, "entries": {"K": "plain"}}))
        .unwrap();
    assert_eq!(f.secret(&format!("{scope}/K")), None);
    assert!(f.svc.index.load().is_empty());
}

#[test]
fn missing_secret_is_a_warning_in_explain() {
    let f = fixture();
    let (_, _, b) = f.seed();
    f.call(
        "env.set",
        json!({"scope": "global", "entries": {"K": {"secret": true}}}),
    )
    .unwrap();
    let ex = f.call("env.explain", json!({"block": b.id})).unwrap();
    assert_eq!(ex["vars"], json!([]));
    assert_eq!(
        ex["warnings"][0],
        json!({"kind": "missing_secret", "layer": "global", "name": "K"})
    );
}

#[test]
fn malformed_requests_are_rejected_without_side_effects() {
    let f = fixture();
    let (w, ..) = f.seed();
    let ws = format!("ws:{}", w.id);
    for (scope, entries) in [
        (ws.clone(), json!({"A": {"value": "x", "unset": true}})),
        (ws.clone(), json!({"A": {"secret": true, "value": 5}})),
        (ws.clone(), json!({"A": {"secret": true, "value": ""}})),
        (ws.clone(), json!({"A": {"secret": true, "value": "a\u{0}b"}})),
        (ws.clone(), json!(["A"])),
        (ws.clone(), json!({"TERM": {"secret": true, "value": "v"}})),
        (
            "tab:nope".to_owned(),
            json!({"A": {"secret": true, "value": "v"}}),
        ),
    ] {
        let e = f
            .call("env.set", json!({"scope": scope, "entries": entries}))
            .unwrap_err();
        assert_eq!(e.code, RpcError::INVALID_PARAMS, "{entries}");
    }
    let e = f
        .call("env.set", json!({"scope": ws, "entries": {"ZENTERM_X": "1"}}))
        .unwrap_err();
    assert!(
        e.message.contains("ZENTERM_X"),
        "error names the entry: {}",
        e.message
    );
    assert!(f.mem.is_empty(), "no secret stored by rejected calls");
    assert!(f.call("env.get", json!({"scope": "tab:nope"})).is_err());
    assert!(f.call("env.get", json!({})).is_err());
    assert!(f.call("env.gc", json!({"x": 1})).is_err());
}

#[test]
fn gc_removes_only_orphans_and_runs_against_the_persisted_index() {
    let f = fixture();
    let (w, t, _) = f.seed();
    f.call(
        "env.set",
        json!({"scope": "global", "entries": {"G": {"secret": true, "value": "g"}}}),
    )
    .unwrap();
    f.call(
        "env.set",
        json!({"scope": format!("tab:{}", t.id), "entries": {"T": {"secret": true, "value": "t"}}}),
    )
    .unwrap();
    assert_eq!(f.call("env.gc", json!({})).unwrap(), json!({"deleted": 0}));
    f.store.delete_tab(&t.id).unwrap();
    // a fresh service over the same data dir (daemon restart) still knows the accounts
    let restarted = EnvService::new(EnvDeps {
        store: Arc::clone(&f.store),
        config_dir: f.config_dir.clone(),
        data_dir: f.data_dir.clone(),
        home: "/home/u".into(),
        secrets: Arc::clone(&f.mem) as Arc<dyn SecretStore>,
        registry: None,
    });
    assert_eq!(restarted.gc().unwrap(), 1);
    assert_eq!(f.secret(&format!("tab:{}/T", t.id)), None);
    assert_eq!(f.secret("global/G").as_deref(), Some("g"));
    assert_eq!(restarted.gc().unwrap(), 0);
    assert!(f.store.get_workspace(&w.id).unwrap().is_some());
}
