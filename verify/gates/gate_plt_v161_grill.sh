#!/usr/bin/env bash
# PLT-017 oracle: Pure-Rust Ed25519 SSH Keygen (plain & passphrase-encrypted),
# Auth::PasswordPrompt, Auth::KeyPemWithPrompt, and Broadcast Control HostRequests.
. "$(dirname "$0")/../lib/env.sh"
. verify/lib/blackbox.sh

zt_crate_checks zenterm-conn zenterm-view-api
zt_step "unsafe audit (conn + view-api)" python3 verify/lib/unsafe_audit.py zenterm-conn zenterm-view-api

T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-conn = { path = "@ROOT@/platform/crates/zenterm-conn" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api", features = ["gpui"] }
zenterm-secrets = { path = "@ROOT@/platform/crates/zenterm-secrets" }
gpui = { version = "0.2.2", default-features = false, features = ["font-kit", "runtime_shaders", "test-support"] }
tokio = { version = "1.54.1", features = ["rt-multi-thread", "net", "time"] }
tempfile = "3"
EOF

cat > "$T/t.rs" <<'EOF'
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;
use tokio::net::TcpListener;
use zenterm_conn::russh::keys::ssh_key::private::Ed25519Keypair;
use zenterm_conn::russh::keys::{PrivateKey, PublicKey};
use zenterm_conn::russh::server::{self, Auth as SrvAuth, Msg, Session};
use zenterm_conn::russh::{Channel, ChannelId};
use zenterm_conn::{
    Auth, ConnOptions, HostKeyPrompt, PassphraseAuthPrompt, PasswordAuthPrompt, SshConnection,
    SshTarget, fingerprint_sha256, generate_ed25519_keypair,
};
use zenterm_secrets::{ExposeSecret, SecretString};
use zenterm_view_api::BlockId;
use zenterm_view_api::host::HostRequest;

#[derive(Clone)]
struct AcceptAllTofu;
impl HostKeyPrompt for AcceptAllTofu {
    fn confirm_unknown(&self, _: &str, _: u16, _: &str) -> bool {
        true
    }
}

struct PwPrompt(Arc<AtomicUsize>, &'static str);
impl PasswordAuthPrompt for PwPrompt {
    fn prompt_password(&self, _: &str, _: &str) -> Option<SecretString> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Some(SecretString::from(self.1.to_string()))
    }
}

struct PassPrompt(Arc<AtomicUsize>, &'static str);
impl PassphraseAuthPrompt for PassPrompt {
    fn prompt_passphrase(&self, _: &str) -> Option<SecretString> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Some(SecretString::from(self.1.to_string()))
    }
}

#[derive(Clone)]
struct AuthSrv {
    allowed_pub: PublicKey,
}

impl server::Handler for AuthSrv {
    type Error = zenterm_conn::russh::Error;

    async fn auth_publickey(
        &mut self,
        _: &str,
        pk: server::VerifiedPublicKey<'_>,
    ) -> Result<SrvAuth, Self::Error> {
        Ok(
            if fingerprint_sha256(pk.public_key) == fingerprint_sha256(&self.allowed_pub) {
                SrvAuth::Accept
            } else {
                SrvAuth::reject()
            },
        )
    }

    async fn auth_password(&mut self, _: &str, pw: &str) -> Result<SrvAuth, Self::Error> {
        Ok(if pw == "plt-pw-ok" {
            SrvAuth::Accept
        } else {
            SrvAuth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        ch: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(ch)?;
        session.data(ch, data.to_vec())?;
        session.exit_status_request(ch, 0)?;
        session.eof(ch)?;
        session.close(ch)?;
        Ok(())
    }
}

#[test]
fn plt_v161_keygen_prompt_auth_and_broadcast_api() {
    let dir = tempfile::tempdir().unwrap();
    let opts = ConnOptions {
        known_hosts: dir.path().join("known_hosts"),
        ..ConnOptions::default()
    };

    // 1. Plain & encrypted Ed25519 keygen
    let plain = generate_ed25519_keypair("plain-ops", None).expect("plain keygen");
    assert!(plain.public_openssh.starts_with("ssh-ed25519 "));
    assert!(plain.fingerprint_sha256.starts_with("SHA256:"));
    assert!(
        zenterm_conn::russh::keys::decode_secret_key(plain.private_pem.expose_secret(), None).is_ok()
    );

    let kp = generate_ed25519_keypair("enc-ops", Some("key-secret-42"))
        .expect("encrypted keygen");
    assert!(
        zenterm_conn::russh::keys::decode_secret_key(kp.private_pem.expose_secret(), None).is_err(),
        "encrypted PEM must require passphrase"
    );
    let parsed_pub = PublicKey::from_openssh(&kp.public_openssh).expect("valid OpenSSH pubkey");
    assert_eq!(fingerprint_sha256(&parsed_pub), kp.fingerprint_sha256);

    // 2. Live loopback SSH proving KeyPemWithPrompt & PasswordPrompt
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let mut cfg = server::Config {
            auth_rejection_time_initial: Some(Duration::ZERO),
            ..Default::default()
        };
        cfg.keys
            .push(PrivateKey::from(Ed25519Keypair::from_seed(&[91; 32])));
        let cfg = Arc::new(cfg);
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = AuthSrv {
            allowed_pub: parsed_pub.clone(),
        };
        tokio::spawn(async move {
            while let Ok((stream, _)) = l.accept().await {
                let c = Arc::clone(&cfg);
                let h = srv.clone();
                tokio::spawn(async move {
                    if let Ok(r) = server::run_stream(c, stream, h).await {
                        let _ = r.await;
                    }
                });
            }
        });

        let target = SshTarget {
            host: "127.0.0.1".into(),
            hostname: "127.0.0.1".into(),
            user: "ops".into(),
            port,
            identity_files: vec![],
        };

        let pass_calls = Arc::new(AtomicUsize::new(0));
        let auth1 = Auth::KeyPemWithPrompt {
            pem: SecretString::from(kp.private_pem.expose_secret().to_string()),
            passphrase: None,
            label: "enc-ops".into(),
            prompt: Arc::new(PassPrompt(Arc::clone(&pass_calls), "key-secret-42")),
        };
        let conn1 = SshConnection::connect(&target, auth1, &opts, Arc::new(AcceptAllTofu))
            .await
            .expect("KeyPemWithPrompt connect");
        assert_eq!(pass_calls.load(Ordering::SeqCst), 1);
        let out1 = conn1.exec("key-ok").await.expect("exec 1");
        assert_eq!(String::from_utf8_lossy(&out1.stdout), "key-ok");

        let pw_calls = Arc::new(AtomicUsize::new(0));
        let auth2 = Auth::PasswordPrompt {
            host: "127.0.0.1".into(),
            prompt: Arc::new(PwPrompt(Arc::clone(&pw_calls), "plt-pw-ok")),
        };
        let conn2 = SshConnection::connect(&target, auth2, &opts, Arc::new(AcceptAllTofu))
            .await
            .expect("PasswordPrompt connect");
        assert_eq!(pw_calls.load(Ordering::SeqCst), 1);
        let out2 = conn2.exec("pw-ok").await.expect("exec 2");
        assert_eq!(String::from_utf8_lossy(&out2.stdout), "pw-ok");
    });

    // 3. Broadcast Control HostRequest variants compile & preserve IDs cleanly
    let r1 = HostRequest::SetBroadcastActiveTab { enabled: true };
    let r2 = HostRequest::ToggleBroadcastPane {
        block_id: BlockId::new("blk-bcast"),
    };
    assert!(matches!(r1, HostRequest::SetBroadcastActiveTab { enabled: true }));
    assert!(matches!(r2, HostRequest::ToggleBroadcastPane { .. }));
}
EOF

zt_blackbox plt_v161_grill "$T/deps.toml" "$T/t.rs"
echo "PASS gate_plt_v161_grill"
