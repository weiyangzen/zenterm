//! Background directory loading for remote connections.
//!
//! Listing an SFTP directory (and, the first time, opening the SFTP subsystem) blocks on the
//! network. The model must stay responsive on the UI thread, so remote loads are handed to
//! one lazily spawned worker thread per model. Every request carries a generation; the worker
//! skips requests that were superseded before it got to them, and the model discards results
//! whose generation is no longer the newest. Dropping the [`Loader`] stops the worker.
use crate::vfs::VfsFactory;
use crossbeam_channel::{Receiver, Sender};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use zenterm_fs::{DirEntry, FsError, Vfs};
use zenterm_view_api::ConnectionRef;

/// One directory read to perform off the caller's thread.
pub(crate) struct Job {
    pub generation: u64,
    pub conn: ConnectionRef,
    pub path: String,
    /// The model's cached filesystem for `conn`, if any (skips the factory).
    pub cached: Option<Arc<dyn Vfs>>,
}

/// Outcome of a [`Job`].
pub(crate) struct Done {
    pub generation: u64,
    pub conn: ConnectionRef,
    pub path: String,
    pub result: Result<(Arc<dyn Vfs>, Vec<DirEntry>), FsError>,
}

/// Handle to the loader worker.
pub(crate) struct Loader {
    factory: Arc<dyn VfsFactory>,
    latest: Arc<AtomicU64>,
    jobs: Option<Sender<Job>>,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
}

impl Loader {
    pub fn new(factory: Arc<dyn VfsFactory>) -> Self {
        let (done_tx, done_rx) = crossbeam_channel::unbounded();
        Self {
            factory,
            latest: Arc::new(AtomicU64::new(0)),
            jobs: None,
            done_tx,
            done_rx,
        }
    }

    /// Generation of the newest request (0 before the first).
    #[cfg(test)]
    pub fn latest(&self) -> u64 {
        self.latest.load(Ordering::SeqCst)
    }

    /// Supersede every pending request without starting a new one; returns the generation
    /// that pending results must now match (they never will).
    pub fn cancel(&self) -> u64 {
        self.latest.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Queue a read of `path` on `conn`; returns its generation. Never blocks.
    pub fn request(&mut self, conn: ConnectionRef, path: String, cached: Option<Arc<dyn Vfs>>) -> u64 {
        let generation = self.cancel();
        let job = Job {
            generation,
            conn,
            path,
            cached,
        };
        match self.sender() {
            Some(tx) => {
                if let Err(e) = tx.send(job) {
                    // The worker died; report the failure through the normal result path.
                    self.fail(e.into_inner(), "files loader stopped");
                }
            }
            None => self.fail(job, "files loader unavailable"),
        }
        generation
    }

    /// Results that arrived since the last call (stale ones included; callers filter).
    pub fn drain(&self) -> impl Iterator<Item = Done> + '_ {
        self.done_rx.try_iter()
    }

    fn fail(&self, job: Job, why: &str) {
        let _ = self.done_tx.send(Done {
            generation: job.generation,
            conn: job.conn,
            path: job.path,
            result: Err(FsError::Io(why.into())),
        });
    }

    /// The worker's queue, spawning it on first use.
    fn sender(&mut self) -> Option<&Sender<Job>> {
        if self.jobs.is_none() {
            let (tx, rx) = crossbeam_channel::unbounded::<Job>();
            let (factory, latest, done) = (
                Arc::clone(&self.factory),
                Arc::clone(&self.latest),
                self.done_tx.clone(),
            );
            match std::thread::Builder::new()
                .name("zt-files-load".into())
                .spawn(move || run_worker(factory.as_ref(), &latest, &rx, &done))
            {
                Ok(_) => self.jobs = Some(tx),
                Err(e) => tracing::warn!("files: background loader disabled: {e}"),
            }
        }
        self.jobs.as_ref()
    }
}

fn run_worker(factory: &dyn VfsFactory, latest: &AtomicU64, rx: &Receiver<Job>, done: &Sender<Done>) {
    while let Ok(mut job) = rx.recv() {
        // Coalesce a burst (fast `cd`s) to the newest request.
        while let Ok(newer) = rx.try_recv() {
            job = newer;
        }
        if job.generation != latest.load(Ordering::SeqCst) {
            continue;
        }
        let vfs = match job.cached.take() {
            Some(v) => Ok(v),
            None => factory.vfs_for(&job.conn),
        };
        let result = vfs.and_then(|v| v.read_dir(&job.path).map(|entries| (v, entries)));
        let out = Done {
            generation: job.generation,
            conn: job.conn,
            path: job.path,
            result,
        };
        if done.send(out).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use zenterm_fs::LocalVfs;

    struct Slow;
    impl VfsFactory for Slow {
        fn vfs_for(&self, _: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
            std::thread::sleep(Duration::from_millis(30));
            Ok(Arc::new(LocalVfs::new()))
        }
    }

    fn wait(l: &Loader) -> Vec<Done> {
        let t0 = Instant::now();
        loop {
            let got: Vec<Done> = l.drain().collect();
            if !got.is_empty() || t0.elapsed() > Duration::from_secs(5) {
                return got;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn requests_never_block_and_results_carry_generations() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("x"), "").unwrap();
        let mut l = Loader::new(Arc::new(Slow));
        let t0 = Instant::now();
        let g = l.request(ConnectionRef::Local, d.path().to_string_lossy().into(), None);
        assert!(t0.elapsed() < Duration::from_millis(20), "request must not block");
        let done = wait(&l);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].generation, g);
        let (_, entries) = done[0].result.as_ref().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(g, l.latest());
    }

    #[test]
    fn superseded_requests_are_skipped_or_stale() {
        let d = tempfile::tempdir().unwrap();
        let p: String = d.path().to_string_lossy().into();
        let mut l = Loader::new(Arc::new(Slow));
        let mut last = 0;
        for _ in 0..5 {
            last = l.request(ConnectionRef::Local, p.clone(), None);
        }
        let t0 = Instant::now();
        let mut fresh = 0;
        while t0.elapsed() < Duration::from_millis(400) {
            fresh += l.drain().filter(|d| d.generation == last).count();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(fresh, 1, "exactly one result for the newest request");
        let g = l.cancel();
        assert!(g > last);
    }
}
