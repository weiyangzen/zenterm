//! End-to-end server/client tests over real Unix sockets.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::*;

fn router() -> Router {
    let r = Router::new();
    r.register("srv.ping", |_: &str, _, _: &CallCtx| Ok(json!({"pong": true})));
    r.register("term.", |m: &str, p, c: &CallCtx| {
        Ok(json!({"m": m, "p": p, "uid": c.peer_uid, "pid": c.peer_pid}))
    });
    r.register(
        "boom",
        |_: &str, _, _: &CallCtx| -> Result<serde_json::Value, RpcError> { panic!("handler bug") },
    );
    r.register("slow", |_: &str, _, _: &CallCtx| {
        std::thread::sleep(Duration::from_millis(300));
        Ok(json!("late"))
    });
    r
}

fn sock(d: &tempfile::TempDir) -> PathBuf {
    d.path().join("run/srv.sock")
}

fn wait_until(mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(3) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn permissions_dispatch_and_shutdown() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(srv.path()), 0o600);
        assert_eq!(mode(srv.path().parent().unwrap()), 0o700);
    }

    let mut c = RpcClient::connect(srv.path()).unwrap();
    assert_eq!(c.call("srv.ping", json!({})).unwrap(), json!({"pong": true}));
    let v = c.call("term.run", json!({"x": 1})).unwrap();
    assert_eq!(v["m"], "term.run");
    assert_eq!(v["uid"], json!(current_uid()));
    match c.call("nope.nothing", json!({})) {
        Err(ClientError::Rpc(e)) => assert_eq!(e.code, RpcError::METHOD_NOT_FOUND),
        other => panic!("unexpected {other:?}"),
    }
    srv.shutdown();
    assert!(!sock(&d).exists());
    assert!(
        c.call("srv.ping", json!({})).is_err(),
        "connections closed on shutdown"
    );
}

#[test]
fn drop_also_cleans_up() {
    let d = tempfile::tempdir().unwrap();
    {
        let _srv = RpcServer::bind(&sock(&d), router()).unwrap();
        #[cfg(unix)]
        assert!(sock(&d).exists());
    }
    assert!(!sock(&d).exists());
    assert!(RpcClient::connect(&sock(&d)).is_err());
}

#[test]
fn second_bind_on_live_socket_fails_and_stale_is_replaced() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let e = RpcServer::bind(&sock(&d), router()).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
    drop(srv);
    #[cfg(unix)]
    {
        // Leave a dead socket file behind, then rebind over it.
        let l = std::os::unix::net::UnixListener::bind(sock(&d)).unwrap();
        drop(l);
        assert!(sock(&d).exists());
    }
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let mut c = RpcClient::connect(srv.path()).unwrap();
    assert!(c.call("srv.ping", json!({})).is_ok());
}

#[test]
fn refuses_non_socket() {
    let d = tempfile::tempdir().unwrap();
    let p = sock(&d);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"important").unwrap();
    assert!(RpcServer::bind(&p, router()).is_err());
    assert_eq!(std::fs::read(&p).unwrap(), b"important");
}

#[test]
fn foreign_uid_rejected_and_counted() {
    let d = tempfile::tempdir().unwrap();
    let me = current_uid();
    let srv = RpcServer::bind_with_expected_uid(&sock(&d), router(), me.wrapping_add(4242)).unwrap();
    let mut c = RpcClient::connect(srv.path()).unwrap();
    assert!(
        c.call_timeout("srv.ping", json!({}), Duration::from_secs(2))
            .is_err()
    );
    assert!(wait_until(|| srv.rejected_connections() >= 1));
    assert_eq!(srv.connection_count(), 0);
}

#[test]
fn hostile_frames_close_connection_but_server_survives() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let mut buf = [0u8; 16];

    let mut raw = IpcStream::connect(srv.path()).unwrap();
    raw.write_all(&u32::MAX.to_be_bytes()).unwrap();
    raw.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    assert_eq!(raw.read(&mut buf).unwrap_or(0), 0);

    let mut raw = IpcStream::connect(srv.path()).unwrap();
    raw.write_all(&5u32.to_be_bytes()).unwrap();
    raw.write_all(b"{{{{{").unwrap();
    raw.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    assert_eq!(raw.read(&mut buf).unwrap_or(0), 0);

    // Valid JSON but not a Frame.
    let mut raw = IpcStream::connect(srv.path()).unwrap();
    raw.write_all(&2u32.to_be_bytes()).unwrap();
    raw.write_all(b"[]").unwrap();
    raw.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    assert_eq!(raw.read(&mut buf).unwrap_or(0), 0);

    let mut c = RpcClient::connect(srv.path()).unwrap();
    match c.call("boom", json!({})) {
        Err(ClientError::Rpc(e)) => assert_eq!(e.code, RpcError::INTERNAL),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(c.call("srv.ping", json!({})).unwrap()["pong"], true);
    assert!(wait_until(|| srv.connection_count() == 1));
}

#[test]
fn timeout_does_not_desync_client() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let mut c = RpcClient::connect(srv.path()).unwrap();
    assert!(matches!(
        c.call_timeout("slow", json!({}), Duration::from_millis(50)),
        Err(ClientError::Timeout)
    ));
    // The late "slow" response is skipped; the next call still gets its own answer.
    assert_eq!(c.call("srv.ping", json!({})).unwrap()["pong"], true);
}

#[test]
fn subscriptions_filter_and_unsubscribe() {
    let d = tempfile::tempdir().unwrap();
    let srv = RpcServer::bind(&sock(&d), router()).unwrap();
    let sink = srv.events();
    let mut c = RpcClient::connect(srv.path()).unwrap();
    let mut quiet = RpcClient::connect(srv.path()).unwrap();
    assert!(quiet.call("srv.ping", json!({})).is_ok());

    c.call("rpc.subscribe", json!({"pattern": "cwd:*"})).unwrap();
    sink.publish("tab:x", json!(0));
    sink.publish("cwd:hot", json!({"cwd": "/tmp"}));
    let (t, v) = c.next_event(Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!((t.as_str(), &v["cwd"]), ("cwd:hot", &json!("/tmp")));
    assert!(quiet.next_event(Duration::from_millis(100)).unwrap().is_none());

    // Events arriving during a call are buffered, not lost.
    sink.publish("cwd:a", json!(1));
    assert!(c.call("srv.ping", json!({})).is_ok());
    assert_eq!(c.next_event(Duration::from_secs(2)).unwrap().unwrap().0, "cwd:a");

    c.call("rpc.unsubscribe", json!({"pattern": "cwd:*"})).unwrap();
    sink.publish("cwd:b", json!(2));
    assert!(c.next_event(Duration::from_millis(100)).unwrap().is_none());

    match c.call("rpc.subscribe", json!({})) {
        Err(ClientError::Rpc(e)) => assert_eq!(e.code, RpcError::INVALID_PARAMS),
        other => panic!("unexpected {other:?}"),
    }
    drop(srv);
    sink.publish("cwd:c", json!(3)); // no-op after shutdown
}
