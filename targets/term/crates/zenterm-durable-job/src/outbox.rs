//! [`Outbox`]: the per-connection send queue drained by one writer thread.
//!
//! Pushing never blocks, so a job's output pump can never be stalled by a
//! slow client. Live output is subject to a byte budget: a client that falls
//! more than [`LAG_LIMIT_BYTES`] behind is disconnected (it can reattach and
//! will get the ring replay), instead of letting memory grow without bound.

use crate::wire::Frame;
use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::net::Shutdown;
use zenterm_rpc::IpcStream;

/// Queued-but-unsent bytes after which a lagging client is dropped.
pub(crate) const LAG_LIMIT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
struct Queue {
    frames: VecDeque<Frame>,
    bytes: usize,
    closed: bool,
}

/// Outbound frame queue of one connection.
pub(crate) struct Outbox {
    queue: Mutex<Queue>,
    ready: Condvar,
    /// Clone of the connection, used only to force it closed.
    stream: IpcStream,
}

impl Outbox {
    /// A queue for the connection `stream` (a clone; used for [`abort`](Self::abort)).
    pub fn new(stream: IpcStream) -> Self {
        Self {
            queue: Mutex::new(Queue::default()),
            ready: Condvar::new(),
            stream,
        }
    }

    /// Queues `f` unconditionally. Returns `false` if the outbox is closed.
    pub fn push(&self, f: Frame) -> bool {
        self.push_inner(f, usize::MAX)
    }

    /// Queues live output, or returns `false` if the outbox is closed or the
    /// client is more than [`LAG_LIMIT_BYTES`] behind.
    pub fn push_live(&self, f: Frame) -> bool {
        self.push_inner(f, LAG_LIMIT_BYTES)
    }

    fn push_inner(&self, f: Frame, limit: usize) -> bool {
        let mut q = self.queue.lock();
        if q.closed || q.bytes.saturating_add(f.payload.len()) > limit {
            return false;
        }
        q.bytes += f.payload.len();
        q.frames.push_back(f);
        drop(q);
        self.ready.notify_one();
        true
    }

    /// Blocks until a frame is available; `None` once closed and drained.
    pub fn pop(&self) -> Option<Frame> {
        let mut q = self.queue.lock();
        loop {
            if let Some(f) = q.frames.pop_front() {
                q.bytes -= f.payload.len();
                return Some(f);
            }
            if q.closed {
                return None;
            }
            self.ready.wait(&mut q);
        }
    }

    /// Stops accepting frames; already queued frames are still delivered.
    /// Like [`pop`](Self::pop), then also takes whatever else is queued, up to
    /// about `max_bytes` of payload, so the writer can send it in one write.
    pub fn pop_batch(&self, max_bytes: usize) -> Option<Vec<Frame>> {
        let first = self.pop()?;
        let mut bytes = first.payload.len();
        let mut batch = vec![first];
        let mut q = self.queue.lock();
        while bytes < max_bytes {
            let Some(f) = q.frames.pop_front() else { break };
            q.bytes -= f.payload.len();
            bytes += f.payload.len();
            batch.push(f);
        }
        Some(batch)
    }

    pub fn close(&self) {
        self.queue.lock().closed = true;
        self.ready.notify_all();
    }

    /// Closes the queue, discards pending frames and shuts the socket down,
    /// which also ends the connection's reader loop.
    pub fn abort(&self) {
        {
            let mut q = self.queue.lock();
            q.closed = true;
            q.frames.clear();
            q.bytes = 0;
        }
        self.ready.notify_all();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Kind;

    fn out(n: usize) -> Frame {
        Frame {
            kind: Kind::Output,
            payload: vec![b'x'; n],
        }
    }

    #[test]
    fn fifo_then_none_after_close() {
        let (a, _b) = zenterm_rpc::ipc_pair().unwrap();
        let o = Outbox::new(a);
        assert!(o.push(out(1)));
        assert!(o.push_live(out(2)));
        o.close();
        assert!(!o.push(out(3)), "closed outbox refuses frames");
        assert_eq!(o.pop().unwrap().payload.len(), 1);
        assert_eq!(o.pop().unwrap().payload.len(), 2);
        assert!(o.pop().is_none());
    }

    #[test]
    fn live_output_respects_lag_budget() {
        let (a, _b) = zenterm_rpc::ipc_pair().unwrap();
        let o = Outbox::new(a);
        assert!(o.push_live(out(LAG_LIMIT_BYTES)));
        assert!(!o.push_live(out(1)), "over budget");
        assert!(o.push(out(1)), "control frames bypass the budget");
        o.pop();
        assert!(o.push_live(out(1)));
    }

    #[test]
    fn pop_wakes_on_push_from_another_thread() {
        let (a, _b) = zenterm_rpc::ipc_pair().unwrap();
        let o = std::sync::Arc::new(Outbox::new(a));
        let o2 = std::sync::Arc::clone(&o);
        let t = std::thread::spawn(move || o2.pop().map(|f| f.payload));
        std::thread::sleep(std::time::Duration::from_millis(20));
        o.push(out(4));
        assert_eq!(t.join().unwrap(), Some(vec![b'x'; 4]));
    }

    #[test]
    fn abort_discards_and_shuts_down_socket() {
        let (a, mut b) = zenterm_rpc::ipc_pair().unwrap();
        let o = Outbox::new(a);
        o.push(out(8));
        o.abort();
        assert!(o.pop().is_none());
        let mut buf = [0u8; 1];
        assert_eq!(std::io::Read::read(&mut b, &mut buf).unwrap(), 0, "peer sees EOF");
    }
}
