//! Loopback SSH + SFTP: an in-process `russh::server` on `127.0.0.1:0` whose `sftp`
//! subsystem is a `russh_sftp::server::Handler` over the real local filesystem (remote paths
//! are local absolute paths; the remote "home" is a chosen directory). The client side is the
//! production stack: `zenterm_conn::SshConnection` (strict `known_hosts`, password auth)
//! feeding `zenterm_fs::SftpVfs` through `zenterm_files_model::ConnVfsFactory`.
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use zenterm_conn::russh::keys::PrivateKey;
use zenterm_conn::russh::keys::ssh_key::private::Ed25519Keypair;
use zenterm_conn::russh::server::{self, Auth as SrvAuth, Msg, Session};
use zenterm_conn::russh::{self, Channel, ChannelId};
use zenterm_conn::russh_sftp;
use zenterm_conn::russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, Status, StatusCode, Version,
};
use zenterm_conn::{
    Auth, ConnOptions, KnownHosts, RejectUnknownHosts, SecretString, SshConnection, SshTarget,
};
use zenterm_view_api::ConnectionRef;

const USER: &str = "dev";
const PASSWORD: &str = "loopback-only";
/// Entries per `SSH_FXP_NAME` reply (OpenSSH uses about 100).
const READDIR_BATCH: usize = 128;

/// Directories whose path contains this marker answer `OPENDIR` only after
/// [`Loopback::set_slow_ms`] milliseconds (simulates a congested link).
pub const SLOW_MARKER: &str = "slow-link";

/// Counters and knobs shared with every SFTP session of the server.
#[derive(Default)]
pub struct ServerStats {
    /// `OPENDIR` requests served.
    pub opendirs: AtomicUsize,
    /// Artificial `OPENDIR` delay for [`SLOW_MARKER`] directories.
    pub slow_ms: AtomicU64,
}

/// A running loopback server plus an authenticated client connection.
pub struct Loopback {
    /// Runtime hosting the server and the SSH client session task (must outlive `conn`).
    rt: tokio::runtime::Runtime,
    /// The authenticated production connection.
    pub conn: Arc<SshConnection>,
    /// Identity of the connection as terminals publish it.
    pub conn_ref: ConnectionRef,
    /// Server counters.
    pub stats: Arc<ServerStats>,
    _known_hosts: tempfile::TempDir,
}

impl Loopback {
    /// Start a server whose remote home is `home` and connect to it. The server's host key
    /// is pre-registered in a private `known_hosts`; unknown keys would be rejected.
    pub fn start(home: &Path) -> Loopback {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("closure-ssh")
            .enable_all()
            .build()
            .expect("tokio runtime");
        let key = PrivateKey::from(Ed25519Keypair::from_seed(&[42; 32]));
        let stats = Arc::new(ServerStats::default());
        let home = home.canonicalize().expect("canonical home");
        let port = rt.block_on(spawn_server(key.clone(), home, Arc::clone(&stats)));
        let kh_dir = tempfile::tempdir().expect("tempdir");
        let kh = kh_dir.path().join("known_hosts");
        KnownHosts::append(&kh, "127.0.0.1", port, key.public_key()).expect("known_hosts");
        let target = SshTarget {
            host: "loop".into(),
            hostname: "127.0.0.1".into(),
            user: USER.into(),
            port,
            identity_files: vec![],
        };
        let opts = ConnOptions {
            known_hosts: kh,
            connect_timeout: Duration::from_secs(10),
            ..ConnOptions::default()
        };
        let auth = Auth::Password(SecretString::from(PASSWORD.to_owned()));
        let conn = rt
            .block_on(SshConnection::connect(
                &target,
                auth,
                &opts,
                Arc::new(RejectUnknownHosts),
            ))
            .expect("loopback ssh connect (strict known_hosts)");
        let conn_ref = conn.connection_ref();
        Loopback {
            rt,
            conn: Arc::new(conn),
            conn_ref,
            stats,
            _known_hosts: kh_dir,
        }
    }

    /// Delay `OPENDIR` of [`SLOW_MARKER`] directories by `ms`.
    pub fn set_slow_ms(&self, ms: u64) {
        self.stats.slow_ms.store(ms, Ordering::SeqCst);
    }

    /// Run a future on the server/client runtime.
    pub fn block_on<F: std::future::Future>(&self, f: F) -> F::Output {
        self.rt.block_on(f)
    }
}

async fn spawn_server(key: PrivateKey, home: PathBuf, stats: Arc<ServerStats>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let port = listener.local_addr().expect("addr").port();
    let config = Arc::new(server::Config {
        keys: vec![key],
        auth_rejection_time: Duration::from_millis(5),
        auth_rejection_time_initial: Some(Duration::ZERO),
        nodelay: true,
        ..Default::default()
    });
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let handler = SshSrv {
                channels: Arc::default(),
                home: home.clone(),
                stats: Arc::clone(&stats),
            };
            let cfg = Arc::clone(&config);
            tokio::spawn(async move {
                if let Ok(running) = server::run_stream(cfg, sock, handler).await {
                    let _ = running.await;
                }
            });
        }
    });
    port
}

struct SshSrv {
    channels: Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>,
    home: PathBuf,
    stats: Arc<ServerStats>,
}

impl server::Handler for SshSrv {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<SrvAuth, Self::Error> {
        Ok(if user == USER && password == PASSWORD {
            SrvAuth::Accept
        } else {
            SrvAuth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().await.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        session.close(channel)?;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel_id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let channel = self.channels.lock().await.remove(&channel_id);
        match (name, channel) {
            ("sftp", Some(channel)) => {
                session.channel_success(channel_id)?;
                let fs = FsSftp {
                    home: self.home.clone(),
                    stats: Arc::clone(&self.stats),
                    dirs: HashMap::new(),
                    files: HashMap::new(),
                    next: 0,
                };
                russh_sftp::server::run(channel.into_stream(), fs).await;
            }
            _ => session.channel_failure(channel_id)?,
        }
        Ok(())
    }
}

/// SFTP v3 over the local filesystem (read-only subset used by browsing and previews).
struct FsSftp {
    home: PathBuf,
    stats: Arc<ServerStats>,
    dirs: HashMap<String, Vec<File>>,
    files: HashMap<String, std::fs::File>,
    next: u64,
}

fn io_status(e: &std::io::Error) -> StatusCode {
    match e.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        std::io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".into(),
        language_tag: "en-US".into(),
    }
}

impl FsSftp {
    fn path(&self, p: &str) -> PathBuf {
        if p.is_empty() || p == "." {
            self.home.clone()
        } else if p.starts_with('/') {
            PathBuf::from(p)
        } else {
            self.home.join(p)
        }
    }

    fn handle(&mut self, kind: char) -> String {
        self.next += 1;
        format!("{kind}{}", self.next)
    }
}

impl russh_sftp::server::Handler for FsSftp {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _version: u32, _ext: HashMap<String, String>) -> Result<Version, Self::Error> {
        Ok(Version::new())
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        let p = self.path(&path);
        let canon = p.canonicalize().map_err(|e| io_status(&e))?;
        Ok(Name {
            id,
            files: vec![File::dummy(canon.to_string_lossy().into_owned())],
        })
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
        self.stats.opendirs.fetch_add(1, Ordering::SeqCst);
        if path.contains(SLOW_MARKER) {
            let ms = self.stats.slow_ms.load(Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        let dir = self.path(&path);
        let rd = std::fs::read_dir(&dir).map_err(|e| io_status(&e))?;
        let mut files = Vec::new();
        for e in rd.flatten() {
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            files.push(File::new(
                e.file_name().to_string_lossy().into_owned(),
                (&meta).into(),
            ));
        }
        files.reverse(); // served by popping from the end
        let h = self.handle('d');
        self.dirs.insert(h.clone(), files);
        Ok(Handle { id, handle: h.into() })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        let key = String::from_utf8_lossy(handle.as_bytes()).into_owned();
        let files = self.dirs.get_mut(&key).ok_or(StatusCode::Failure)?;
        if files.is_empty() {
            return Err(StatusCode::Eof);
        }
        let take = files.len().min(READDIR_BATCH);
        let batch = files.split_off(files.len() - take);
        Ok(Name { id, files: batch })
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
        let key = String::from_utf8_lossy(handle.as_bytes()).into_owned();
        self.dirs.remove(&key);
        self.files.remove(&key);
        Ok(ok(id))
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        let meta = std::fs::symlink_metadata(self.path(&path)).map_err(|e| io_status(&e))?;
        Ok(Attrs {
            id,
            attrs: FileAttributes::from(&meta),
        })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        let meta = std::fs::metadata(self.path(&path)).map_err(|e| io_status(&e))?;
        Ok(Attrs {
            id,
            attrs: FileAttributes::from(&meta),
        })
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        pflags: OpenFlags,
        _attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        if pflags.intersects(OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::APPEND) {
            return Err(StatusCode::PermissionDenied);
        }
        let f = std::fs::File::open(self.path(&filename)).map_err(|e| io_status(&e))?;
        let h = self.handle('f');
        self.files.insert(h.clone(), f);
        Ok(Handle { id, handle: h.into() })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let key = String::from_utf8_lossy(handle.as_bytes()).into_owned();
        let f = self.files.get_mut(&key).ok_or(StatusCode::Failure)?;
        f.seek(SeekFrom::Start(offset)).map_err(|e| io_status(&e))?;
        let mut buf = vec![0; len.min(256 * 1024) as usize];
        let n = f.read(&mut buf).map_err(|e| io_status(&e))?;
        if n == 0 {
            return Err(StatusCode::Eof);
        }
        buf.truncate(n);
        Ok(Data { id, data: buf })
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, Self::Error> {
        let key = String::from_utf8_lossy(handle.as_bytes()).into_owned();
        let f = self.files.get(&key).ok_or(StatusCode::Failure)?;
        let meta = f.metadata().map_err(|e| io_status(&e))?;
        Ok(Attrs {
            id,
            attrs: FileAttributes::from(&meta),
        })
    }
}
