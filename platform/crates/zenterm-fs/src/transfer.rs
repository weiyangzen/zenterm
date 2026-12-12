//! Chunked streaming `TransferEngine` & `TransferQueue` (`V15` §2.2 & §2.5, `DEC-10`).
//!
//! Streams `64 KiB` chunks across ANY pair of [`Vfs`] endpoints (`Local -> Sftp`,
//! `Sftp -> Local`, `Sftp A -> Sftp B`, `Local -> Local`) without buffering entire files
//! in RAM, with recursive directory support (symlink-safe, depth-capped), conflict policies,
//! and live pause/resume/cancel/retry controls.
use crate::posix;
use crate::types::{FsError, Vfs};
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use uuid::Uuid;
use zenterm_view_api::ConnectionRef;

/// Streaming buffer chunk size (`64 KiB`).
pub const TRANSFER_CHUNK_SIZE: usize = 64 * 1024;
/// Maximum directory recursion depth (symlink-safe).
pub const MAX_TRANSFER_DEPTH: usize = 64;

/// How to handle an existing file at the destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    #[default]
    Overwrite,
    Skip,
    Rename,
}

/// Lifecycle state of a queued transfer item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Queued,
    Running,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

/// Live snapshot of one transfer item in [`TransferEngine`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferProgress {
    pub id: String,
    pub src_conn: ConnectionRef,
    pub src_path: String,
    pub dst_conn: ConnectionRef,
    pub dst_path: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub rate_bps: u64,
    pub state: TransferState,
    pub error: Option<String>,
}

struct TransferControl {
    paused: Mutex<bool>,
    unpause_cv: Condvar,
    cancelled: AtomicBool,
}

impl TransferControl {
    fn new() -> Self {
        Self {
            paused: Mutex::new(false),
            unpause_cv: Condvar::new(),
            cancelled: AtomicBool::new(false),
        }
    }

    fn set_paused(&self, p: bool) {
        let mut g = self.paused.lock();
        *g = p;
        if !p {
            self.unpause_cv.notify_all();
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.set_paused(false);
    }

    fn check_or_wait(&self) -> Result<(), FsError> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(FsError::Io("transfer cancelled".into()));
        }
        let mut g = self.paused.lock();
        while *g && !self.cancelled.load(Ordering::Acquire) {
            self.unpause_cv.wait(&mut g);
        }
        if self.cancelled.load(Ordering::Acquire) {
            return Err(FsError::Io("transfer cancelled".into()));
        }
        Ok(())
    }
}

struct TransferJob {
    src_vfs: Arc<dyn Vfs>,
    dst_vfs: Arc<dyn Vfs>,
    conflict: ConflictPolicy,
    progress: Mutex<TransferProgress>,
    control: Arc<TransferControl>,
}

/// Manages concurrent background streaming file/directory transfers.
#[derive(Clone, Default)]
pub struct TransferEngine {
    jobs: Arc<Mutex<HashMap<String, Arc<TransferJob>>>>,
    order: Arc<Mutex<Vec<String>>>,
}

impl std::fmt::Debug for TransferEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransferEngine")
            .field("jobs", &self.jobs.lock().len())
            .finish()
    }
}

impl TransferEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueue a file or recursive directory transfer and start streaming on a worker thread.
    pub fn enqueue(
        &self,
        src_vfs: Arc<dyn Vfs>,
        src_path: impl Into<String>,
        dst_vfs: Arc<dyn Vfs>,
        dst_path: impl Into<String>,
        conflict: ConflictPolicy,
    ) -> String {
        let id = format!("xfer-{}", Uuid::now_v7().simple());
        let src_path = src_path.into();
        let dst_path = dst_path.into();
        let progress = TransferProgress {
            id: id.clone(),
            src_conn: src_vfs.connection(),
            src_path,
            dst_conn: dst_vfs.connection(),
            dst_path,
            bytes_done: 0,
            bytes_total: 0,
            rate_bps: 0,
            state: TransferState::Queued,
            error: None,
        };
        let job = Arc::new(TransferJob {
            src_vfs,
            dst_vfs,
            conflict,
            progress: Mutex::new(progress),
            control: Arc::new(TransferControl::new()),
        });
        self.jobs.lock().insert(id.clone(), Arc::clone(&job));
        self.order.lock().push(id.clone());
        spawn_job(job);
        id
    }

    pub fn pause(&self, id: &str) {
        if let Some(job) = self.jobs.lock().get(id).cloned() {
            job.control.set_paused(true);
            let mut p = job.progress.lock();
            if matches!(p.state, TransferState::Running | TransferState::Queued) {
                p.state = TransferState::Paused;
            }
        }
    }

    pub fn resume(&self, id: &str) {
        if let Some(job) = self.jobs.lock().get(id).cloned() {
            {
                let mut p = job.progress.lock();
                if p.state == TransferState::Paused {
                    p.state = TransferState::Running;
                }
            }
            job.control.set_paused(false);
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Some(job) = self.jobs.lock().get(id).cloned() {
            job.control.cancel();
            let mut p = job.progress.lock();
            if !matches!(p.state, TransferState::Completed) {
                p.state = TransferState::Cancelled;
            }
        }
    }

    /// Re-run a failed or cancelled job from the beginning.
    pub fn retry(&self, id: &str) -> bool {
        let Some(job) = self.jobs.lock().get(id).cloned() else {
            return false;
        };
        {
            let mut p = job.progress.lock();
            if !matches!(p.state, TransferState::Failed | TransferState::Cancelled) {
                return false;
            }
            p.bytes_done = 0;
            p.bytes_total = 0;
            p.rate_bps = 0;
            p.error = None;
            p.state = TransferState::Queued;
        }
        job.control.cancelled.store(false, Ordering::Release);
        job.control.set_paused(false);
        spawn_job(job);
        true
    }

    pub fn progress(&self, id: &str) -> Option<TransferProgress> {
        self.jobs.lock().get(id).map(|j| j.progress.lock().clone())
    }

    pub fn snapshot(&self) -> Vec<TransferProgress> {
        let order = self.order.lock().clone();
        let jobs = self.jobs.lock();
        order
            .iter()
            .filter_map(|id| jobs.get(id).map(|j| j.progress.lock().clone()))
            .collect()
    }
}

fn spawn_job(job: Arc<TransferJob>) {
    std::thread::Builder::new()
        .name("zt-transfer".into())
        .spawn(move || run_job(&job))
        .expect("spawn transfer worker");
}

fn is_windows_backslash_path(base: &str) -> bool {
    let b = base.as_bytes();
    let has_drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    !base.starts_with('/') && base.contains('\\') && (has_drive || base.starts_with(r"\\"))
}

fn join_dst(base: &str, name: &str) -> String {
    let sep = if is_windows_backslash_path(base) {
        '\\'
    } else {
        '/'
    };
    if base.ends_with(sep) {
        format!("{base}{name}")
    } else {
        format!("{base}{sep}{name}")
    }
}

fn resolve_conflict_path(
    dst_vfs: &dyn Vfs,
    dst_path: &str,
    policy: ConflictPolicy,
) -> Result<Option<String>, FsError> {
    match dst_vfs.stat(dst_path) {
        Err(FsError::NotFound) => Ok(Some(dst_path.to_owned())),
        Err(e) => Err(e),
        Ok(_) => match policy {
            ConflictPolicy::Overwrite => Ok(Some(dst_path.to_owned())),
            ConflictPolicy::Skip => Ok(None),
            ConflictPolicy::Rename => {
                let (dir, name) = posix::split(dst_path).unwrap_or(("", dst_path));
                let (stem, ext) = match name.rsplit_once('.') {
                    Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
                    _ => (name, String::new()),
                };
                for idx in 1..=999u32 {
                    let candidate_name = format!("{stem} ({idx}){ext}");
                    let candidate = if dir.is_empty() {
                        candidate_name
                    } else {
                        join_dst(dir, &candidate_name)
                    };
                    if matches!(dst_vfs.stat(&candidate), Err(FsError::NotFound)) {
                        return Ok(Some(candidate));
                    }
                }
                Err(FsError::Io("could not find unique renamed destination".into()))
            }
        },
    }
}

/// Collect `(src_file, dst_file, size)` + directories to create without following symlinks.
fn plan_transfer(
    src_vfs: &dyn Vfs,
    src_path: &str,
    dst_path: &str,
    depth: usize,
    dirs: &mut Vec<String>,
    files: &mut Vec<(String, String, u64)>,
) -> Result<(), FsError> {
    if depth > MAX_TRANSFER_DEPTH {
        return Err(FsError::Io(
            "directory nesting exceeded transfer depth limit".into(),
        ));
    }
    let st = src_vfs.stat(src_path)?;
    if st.is_symlink {
        // Never follow symlinks blindly during recursive copies.
        return Ok(());
    }
    if st.is_dir {
        dirs.push(dst_path.to_owned());
        for entry in src_vfs.read_dir(src_path)? {
            if entry.is_symlink {
                continue;
            }
            let child_dst = join_dst(dst_path, &entry.name);
            plan_transfer(src_vfs, &entry.path, &child_dst, depth + 1, dirs, files)?;
        }
    } else {
        files.push((src_path.to_owned(), dst_path.to_owned(), st.size));
    }
    Ok(())
}

fn stream_one_file(
    src_vfs: Arc<dyn Vfs>,
    src_path: String,
    dst_vfs: Arc<dyn Vfs>,
    dst_path: String,
    job: &Arc<TransferJob>,
    started: Instant,
) -> Result<(), FsError> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Vec<u8>, FsError>>(4);
    let src_job = Arc::clone(job);
    let reader = std::thread::spawn(move || {
        let res = src_vfs.read_stream(&src_path, TRANSFER_CHUNK_SIZE, &mut |chunk| {
            src_job.control.check_or_wait()?;
            tx.send(Ok(chunk.to_vec()))
                .map_err(|_| FsError::Io("transfer receiver dropped".into()))
        });
        if let Err(e) = res {
            let _ = tx.send(Err(e));
        }
    });

    let write_res = dst_vfs.write_stream(&dst_path, &mut || {
        job.control.check_or_wait()?;
        match rx.recv() {
            Ok(Ok(chunk)) => {
                let n = chunk.len() as u64;
                let mut p = job.progress.lock();
                p.bytes_done = p.bytes_done.saturating_add(n);
                let elapsed = started.elapsed().as_secs_f64().max(0.001);
                p.rate_bps = (p.bytes_done as f64 / elapsed) as u64;
                Ok(Some(chunk))
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Ok(None),
        }
    });

    let _ = reader.join();
    write_res.map(|_| ())
}

fn run_job(job: &Arc<TransferJob>) {
    let started = Instant::now();
    let (src_path, dst_path) = {
        let mut p = job.progress.lock();
        if p.state == TransferState::Cancelled {
            return;
        }
        p.state = TransferState::Running;
        (p.src_path.clone(), p.dst_path.clone())
    };

    let outcome: Result<(), FsError> = (|| {
        job.control.check_or_wait()?;
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        plan_transfer(
            job.src_vfs.as_ref(),
            &src_path,
            &dst_path,
            0,
            &mut dirs,
            &mut files,
        )?;
        let total: u64 = files.iter().map(|(_, _, sz)| *sz).sum();
        job.progress.lock().bytes_total = total;

        for d in dirs {
            job.control.check_or_wait()?;
            match job.dst_vfs.mkdir(&d) {
                Ok(()) => {}
                Err(FsError::Io(msg)) if msg.contains("already exists") => {}
                Err(e) => return Err(e),
            }
        }
        for (sf, df, _) in files {
            job.control.check_or_wait()?;
            let Some(final_dst) = resolve_conflict_path(job.dst_vfs.as_ref(), &df, job.conflict)? else {
                continue;
            };
            stream_one_file(
                Arc::clone(&job.src_vfs),
                sf,
                Arc::clone(&job.dst_vfs),
                final_dst,
                job,
                started,
            )?;
        }
        Ok(())
    })();

    let mut p = job.progress.lock();
    if job.control.cancelled.load(Ordering::Acquire) {
        p.state = TransferState::Cancelled;
    } else {
        match outcome {
            Ok(()) => p.state = TransferState::Completed,
            Err(e) => {
                p.state = TransferState::Failed;
                p.error = Some(e.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LocalVfs;
    use std::time::Duration;

    fn wait_done(engine: &TransferEngine, id: &str) -> TransferProgress {
        for _ in 0..200 {
            let p = engine.progress(id).unwrap();
            if matches!(
                p.state,
                TransferState::Completed | TransferState::Failed | TransferState::Cancelled
            ) {
                return p;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        engine.progress(id).unwrap()
    }

    #[test]
    fn streams_recursive_dir_and_handles_conflicts() {
        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(src_dir.path().join("tree/sub")).unwrap();
        let big = vec![b'A'; TRANSFER_CHUNK_SIZE * 3 + 17];
        std::fs::write(src_dir.path().join("tree/big.bin"), &big).unwrap();
        std::fs::write(src_dir.path().join("tree/sub/note.txt"), b"hello").unwrap();

        let src_vfs: Arc<dyn Vfs> = Arc::new(LocalVfs::contained(src_dir.path()).unwrap());
        let dst_vfs: Arc<dyn Vfs> = Arc::new(LocalVfs::contained(dst_dir.path()).unwrap());
        let engine = TransferEngine::new();

        let id = engine.enqueue(
            Arc::clone(&src_vfs),
            "tree",
            Arc::clone(&dst_vfs),
            "tree",
            ConflictPolicy::Overwrite,
        );
        let done = wait_done(&engine, &id);
        assert_eq!(done.state, TransferState::Completed, "{done:?}");
        assert_eq!(done.bytes_done, big.len() as u64 + 5);
        assert_eq!(std::fs::read(dst_dir.path().join("tree/big.bin")).unwrap(), big);
        assert_eq!(
            std::fs::read(dst_dir.path().join("tree/sub/note.txt")).unwrap(),
            b"hello"
        );

        // ConflictPolicy::Rename creates "note (1).txt" without clobbering original
        let id2 = engine.enqueue(
            Arc::clone(&src_vfs),
            "tree/sub/note.txt",
            Arc::clone(&dst_vfs),
            "tree/sub/note.txt",
            ConflictPolicy::Rename,
        );
        let done2 = wait_done(&engine, &id2);
        assert_eq!(done2.state, TransferState::Completed);
        assert!(dst_dir.path().join("tree/sub/note (1).txt").exists());
    }
}
