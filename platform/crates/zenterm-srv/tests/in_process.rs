//! In-process embedding: start a server, talk to it over its socket, shut it down.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use serde_json::json;
use zenterm_cwd::{ConnectionRef, CwdSource, HotCwdSnapshot, ResolutionLevel, ShellState, TermStateUpdate};
use zenterm_rpc::{CallCtx, RpcClient, RpcError};
use zenterm_srv::{Server, ServerConfig, StartOptions, TOPIC_CWD_HOT};

fn config(dir: &std::path::Path) -> ServerConfig {
    ServerConfig {
        socket_path: dir.join("run/srv.sock"),
        db_path: dir.join("data/zenterm.db"),
        config_dir: dir.join("config"),
        home: "/home/tester".into(),
    }
}

#[cfg(unix)]
fn mode(p: &std::path::Path) -> u32 {
    std::fs::metadata(p).expect("metadata").permissions().mode() & 0o777
}

#[test]
fn serves_core_methods_and_events_then_shuts_down() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = config(dir.path());
    let server = Server::start(cfg.clone()).expect("start");
    assert_eq!(server.socket_path(), cfg.socket_path.as_path());
    #[cfg(unix)]
    {
        assert_eq!(mode(&cfg.socket_path), 0o600);
        assert_eq!(mode(&dir.path().join("run")), 0o700);
        assert_eq!(mode(&cfg.db_path), 0o600);
    }

    // Leaves can extend the router after start.
    server
        .router
        .register("term.", |m: &str, _: serde_json::Value, _: &CallCtx| {
            Ok::<_, RpcError>(json!({ "echo": m }))
        });

    let mut c = RpcClient::connect(&cfg.socket_path).expect("connect");
    assert_eq!(c.call("srv.ping", json!({})).expect("ping")["pong"], true);
    assert_eq!(
        c.call("term.spawn", json!({})).expect("leaf")["echo"],
        "term.spawn"
    );
    assert_eq!(c.call("workspace.list", json!({})).expect("list"), json!([]));
    let hot: HotCwdSnapshot = serde_json::from_value(c.call("cwd.hot", json!({})).expect("hot")).expect("de");
    assert_eq!(
        (hot.level, hot.cwd.as_str()),
        (ResolutionLevel::Home, "/home/tester")
    );

    let mut sub = RpcClient::connect(&cfg.socket_path).expect("connect sub");
    sub.call("rpc.subscribe", json!({ "pattern": "cwd:*" }))
        .expect("subscribe");
    let upd = TermStateUpdate {
        block_id: "blk-a".into(),
        connection: ConnectionRef::Local,
        cwd: Some("/srv/project".into()),
        source: CwdSource::Osc7,
        shell_state: Some(ShellState::Ready),
        has_cur_cwd: true,
        agent_badge: None,
    };
    c.call("cwd.publish", serde_json::to_value(&upd).expect("ser"))
        .expect("publish");
    c.call("cwd.focus", json!({ "block": "blk-a" })).expect("focus");
    let (topic, data) = loop {
        let ev = sub
            .next_event(Duration::from_secs(2))
            .expect("event io")
            .expect("cwd:hot event");
        let snap: HotCwdSnapshot = serde_json::from_value(ev.1.clone()).expect("snapshot");
        if snap.level == ResolutionLevel::FocusedTerm {
            break ev;
        }
    };
    assert_eq!(topic, TOPIC_CWD_HOT);
    assert_eq!(data["cwd"], "/srv/project");

    // Generic broker events reach RPC subscribers too.
    let mut user = RpcClient::connect(&cfg.socket_path).expect("connect user");
    user.call("rpc.subscribe", json!({ "pattern": "user:**" }))
        .expect("subscribe user");
    c.call("event.publish", json!({ "topic": "user:hello", "data": 7 }))
        .expect("event.publish");
    let ev = user
        .next_event(Duration::from_secs(2))
        .expect("io")
        .expect("user event");
    assert_eq!(ev, ("user:hello".to_owned(), json!(7)));

    server.shutdown();
    assert!(!cfg.socket_path.exists(), "socket removed on shutdown");
    assert!(
        c.call_timeout("srv.ping", json!({}), Duration::from_secs(1))
            .is_err()
    );
}

#[test]
fn foreign_expected_uid_rejects_connections() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = config(dir.path());
    let opts = StartOptions {
        expected_uid: Some(4_242_424),
        ..StartOptions::default()
    };
    let server = Server::start_with(cfg.clone(), opts).expect("start");
    let r = RpcClient::connect(&cfg.socket_path)
        .map_err(|e| e.to_string())
        .and_then(|mut c| {
            c.call_timeout("srv.ping", json!({}), Duration::from_secs(2))
                .map_err(|e| e.to_string())
        });
    assert!(r.is_err());
    for _ in 0..100 {
        if server.rejected_connections() > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(server.rejected_connections() >= 1);
}

#[test]
fn state_persists_across_restarts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = config(dir.path());
    let server = Server::start(cfg.clone()).expect("start");
    let ws = zenterm_core::Workspace::new("/p", ConnectionRef::Local, zenterm_core::AccentToken::nth(1));
    server.store.put_workspace(&ws).expect("put");
    drop(server);
    assert!(!cfg.socket_path.exists(), "drop also shuts down");

    let server = Server::start(cfg.clone()).expect("restart");
    let mut c = RpcClient::connect(&cfg.socket_path).expect("connect");
    let list = c.call("workspace.list", json!({})).expect("list");
    assert_eq!(list[0]["id"], ws.id.as_str());
    server.shutdown();
}
