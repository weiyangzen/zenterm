#!/usr/bin/env bash
# PLT-006 oracle: zenterm-conn (strict known_hosts, MITM fail-closed, agent fwd off) + zenterm-fs (safe VFS).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
for c in zenterm-conn zenterm-fs; do [ -f "platform/crates/$c/Cargo.toml" ] || zt_fail "missing crate $c"; done
zt_crate_checks zenterm-conn zenterm-fs
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-conn zenterm-fs
# worker-provided loopback MITM test must exist and pass (russh server presenting a key that mismatches known_hosts)
N=$(cargo test -p zenterm-conn mitm -- --list 2>/dev/null | grep -c ': test$' || true)
[ "$N" -ge 1 ] || zt_fail "zenterm-conn must ship a loopback 'mitm' test"
zt_step "loopback SSH MITM rejection test" cargo test -p zenterm-conn mitm
N=$(cargo test -p zenterm-conn tofu -- --list 2>/dev/null | grep -c ': test$' || true)
[ "$N" -ge 1 ] || zt_fail "zenterm-conn must ship a loopback 'tofu' test (unknown host -> prompt; reject -> no connect)"
zt_step "loopback TOFU test" cargo test -p zenterm-conn tofu
if grep -rnE 'request_agent_forward|agent_forward\(' platform/crates/zenterm-conn/src >/dev/null; then
  grep -rnE -B4 'request_agent_forward|agent_forward\(' platform/crates/zenterm-conn/src | grep -q 'agent_forwarding' || zt_fail "agent forwarding requested without an opts.agent_forwarding guard"
fi
if grep -rnE 'check_server_key[^}]*\{\s*Ok\(true\)' platform/crates/zenterm-conn/src; then zt_fail "blanket host-key accept"; fi
zt_ok "conn source policy"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-conn = { path = "@ROOT@/platform/crates/zenterm-conn" }
zenterm-fs = { path = "@ROOT@/platform/crates/zenterm-fs" }
russh = "*"
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::os::unix::fs::symlink;
use zenterm_conn::*;
use zenterm_fs::*;
const K1: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHREkbfA/C60gXoIfO/tGVc/ojdSNy/W0rPjo6L9wbeu";
const K2: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAICPZan0RVP2R94dE07qs47EBdmIX2bquTUfVJPOipjpn";
const K1_FP: &str = "SHA256:Hbn8e2vzVPDDHfSjmWQbLn4pYxNhdIx93LRtBH6Wq5o";
const HASHED_K1: &str = "|1|WvecT2ikqDIFFYZtMeb4PBRNdjo=|jnwcaepRTslbl2hGzjJJbHp1tOc= ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIHREkbfA/C60gXoIfO/tGVc/ojdSNy/W0rPjo6L9wbeu";
fn key(s: &str) -> russh::keys::PublicKey { russh::keys::PublicKey::from_openssh(s).unwrap() }

#[test]
fn fingerprint_format() { assert_eq!(fingerprint_sha256(&key(K1)), K1_FP); }

#[test]
fn known_hosts_verdicts() {
    let kh = KnownHosts::parse(&format!("# comment\nbox.lan {K1}\n[jump.lan]:2222 {K1}\n{HASHED_K1}\n@revoked bad.lan {K2}\n"));
    assert!(matches!(kh.verify("box.lan", 22, &key(K1)), HostKeyVerdict::Trusted));
    assert!(matches!(kh.verify("box.lan", 22, &key(K2)), HostKeyVerdict::Mismatch { .. }), "MITM must be Mismatch");
    assert!(matches!(kh.verify("jump.lan", 2222, &key(K1)), HostKeyVerdict::Trusted));
    assert!(!matches!(kh.verify("jump.lan", 22, &key(K1)), HostKeyVerdict::Trusted), "port-specific entry");
    assert!(matches!(kh.verify("prod.example.com", 22, &key(K1)), HostKeyVerdict::Trusted), "hashed |1| entries");
    assert!(matches!(kh.verify("prod.example.com", 22, &key(K2)), HostKeyVerdict::Mismatch { .. }));
    assert!(matches!(kh.verify("new.lan", 22, &key(K1)), HostKeyVerdict::Unknown));
    assert!(matches!(kh.verify("bad.lan", 22, &key(K2)), HostKeyVerdict::Revoked));
    if let HostKeyVerdict::Mismatch { presented_fingerprint, .. } = kh.verify("box.lan", 22, &key(K2)) {
        assert!(presented_fingerprint.starts_with("SHA256:"));
    }
}

#[test]
fn known_hosts_append_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("known_hosts");
    KnownHosts::append(&p, "fresh.lan", 2200, &key(K2)).unwrap();
    let kh = KnownHosts::load(&p).unwrap();
    assert!(matches!(kh.verify("fresh.lan", 2200, &key(K2)), HostKeyVerdict::Trusted));
}

#[test]
fn ssh_config_parse() {
    let cfg = "Host *\n  User def\nHost prod\n  HostName 10.0.0.5\n  User alice\n  Port 2222\n  IdentityFile ~/.ssh/id_prod\n";
    let t = parse_ssh_config(cfg, "prod");
    assert_eq!((t.hostname.as_str(), t.port), ("10.0.0.5", 2222));
    assert!(t.user == "alice" || t.user == "def", "first-match semantics per ssh_config");
    let t2 = parse_ssh_config(cfg, "other");
    assert_eq!(t2.hostname, "other"); assert_eq!(t2.port, 22);
}

#[test]
fn conn_defaults_fail_safe() {
    let o = ConnOptions::default();
    assert!(!o.agent_forwarding, "agent forwarding OFF by default");
}

// ---------- fs ----------
#[test]
fn safe_join_rejects_escapes() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    assert!(safe_join(&root, "sub/ok.txt").is_ok());
    for bad in ["../../etc/passwd", "/etc/passwd", "sub/../../x", "a\0b", "sub/../../../.."] {
        assert!(safe_join(&root, bad).is_err(), "{bad:?} must be rejected");
    }
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), root.join("link")).unwrap();
    assert!(matches!(safe_join(&root, "link/secret"), Err(FsError::SymlinkEscape) | Err(FsError::Escape)));
}

#[test]
fn contained_vfs_ops() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().canonicalize().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("victim"), b"keep").unwrap();
    symlink(outside.path().join("victim"), root.join("evil")).unwrap();
    let v = LocalVfs::contained(&root).unwrap();
    let p = |s: &str| root.join(s).to_string_lossy().into_owned();
    let st = v.write_file_atomic(&p("a.txt"), b"hello", None).unwrap();
    assert_eq!(v.read_file(&p("a.txt"), 1024).unwrap(), b"hello");
    assert!(matches!(v.read_file(&p("a.txt"), 2), Err(FsError::TooLarge)));
    // conflict: external modification since our read
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(root.join("a.txt"), b"external").unwrap();
    let r = v.write_file_atomic(&p("a.txt"), b"mine", st.modified_ms.map(|m| m - 5000));
    assert!(matches!(r, Err(FsError::Conflict)), "external modification must conflict, got {r:?}");
    // writes through a symlink that points outside are refused and the target is untouched
    assert!(v.write_file_atomic(&p("evil"), b"pwned", None).is_err());
    assert_eq!(std::fs::read(outside.path().join("victim")).unwrap(), b"keep");
    assert!(v.read_file(&outside.path().join("victim").to_string_lossy(), 100).is_err(), "absolute path outside root");
    assert!(v.read_file(&p("../outside"), 100).is_err());
    assert!(v.rename(&p("a.txt"), &outside.path().join("moved").to_string_lossy()).is_err());
    v.mkdir(&p("dir")).unwrap();
    std::fs::write(root.join(".hidden"), b"").unwrap();
    let ents = v.read_dir(&root.to_string_lossy()).unwrap();
    assert!(ents.iter().any(|e| e.name == "dir" && e.is_dir));
    assert!(ents.iter().any(|e| e.name == ".hidden" && e.hidden));
    assert!(ents.iter().any(|e| e.name == "evil" && e.is_symlink));
    v.remove(&p("dir"), false).unwrap();
    assert!(!root.join("dir").exists());
    assert_eq!(v.realpath(&p("sub/../a.txt")).unwrap(), v.realpath(&p("a.txt")).unwrap());
    // atomic write leaves no temp files behind
    let leftovers: Vec<_> = std::fs::read_dir(&root).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".tmp") || n.starts_with(".zt-")).collect();
    assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
}

#[test]
fn unrestricted_vfs_still_refuses_symlink_writes() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("real"), b"x").unwrap();
    symlink(d.path().join("real"), d.path().join("ln")).unwrap();
    let v = LocalVfs::new();
    assert!(v.write_file_atomic(&d.path().join("ln").to_string_lossy(), b"y", None).is_err(), "O_NOFOLLOW on final component");
    assert_eq!(std::fs::read(d.path().join("real")).unwrap(), b"x");
}
EOF
zt_blackbox plt_conn_fs "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_plt_conn_fs"
