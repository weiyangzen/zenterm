//! [`OutputRing`]: the bounded scrollback a job keeps for replay on attach.

use std::collections::VecDeque;

/// Default ring capacity: 512 KiB of the most recent output (`TRM-015`, reduced from 2 MiB
/// so hundreds of durable jobs stay compact in RSS; overridable via `--ring-bytes`).
pub const DEFAULT_RING_BYTES: usize = 512 * 1024;

/// A fixed-capacity byte ring holding the most recent output of a job.
///
/// Pushing past capacity discards the oldest bytes. The ring also counts every
/// byte ever pushed, so callers can tell how much history was dropped.
#[derive(Debug, Clone)]
pub struct OutputRing {
    buf: VecDeque<u8>,
    cap: usize,
    total: u64,
}

impl OutputRing {
    /// An empty ring keeping at most `cap` bytes (at least 1).
    pub fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            // Grow lazily: most jobs never fill a multi-MiB ring.
            buf: VecDeque::with_capacity(cap.min(64 * 1024)),
            cap,
            total: 0,
        }
    }

    /// Appends `data`, evicting the oldest bytes beyond capacity.
    pub fn push(&mut self, data: &[u8]) {
        self.total += data.len() as u64;
        let data = if data.len() > self.cap {
            &data[data.len() - self.cap..]
        } else {
            data
        };
        let overflow = (self.buf.len() + data.len()).saturating_sub(self.cap);
        self.buf.drain(..overflow);
        self.buf.extend(data);
    }

    /// The retained bytes, oldest first.
    pub fn contents(&self) -> Vec<u8> {
        let (a, b) = self.buf.as_slices();
        let mut v = Vec::with_capacity(a.len() + b.len());
        v.extend_from_slice(a);
        v.extend_from_slice(b);
        v
    }

    /// Number of retained bytes.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Whether nothing has been retained.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Capacity in bytes.
    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// Bytes ever pushed (retained + evicted).
    pub fn total_written(&self) -> u64 {
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_everything_below_capacity() {
        let mut r = OutputRing::new(16);
        assert!(r.is_empty());
        r.push(b"hello ");
        r.push(b"world");
        assert_eq!(r.contents(), b"hello world");
        assert_eq!(r.len(), 11);
        assert_eq!(r.total_written(), 11);
    }

    #[test]
    fn evicts_oldest_bytes() {
        let mut r = OutputRing::new(8);
        r.push(b"abcdef");
        r.push(b"ghij");
        assert_eq!(r.contents(), b"cdefghij");
        assert_eq!(r.total_written(), 10);
    }

    #[test]
    fn oversized_push_keeps_tail() {
        let mut r = OutputRing::new(4);
        r.push(b"xy");
        r.push(b"0123456789");
        assert_eq!(r.contents(), b"6789");
        assert_eq!(r.len(), r.capacity());
    }

    #[test]
    fn wraparound_contents_are_ordered() {
        let mut r = OutputRing::new(5);
        for chunk in [&b"ab"[..], b"cd", b"ef", b"g"] {
            r.push(chunk);
        }
        assert_eq!(r.contents(), b"cdefg");
    }

    #[test]
    fn zero_capacity_is_clamped() {
        let mut r = OutputRing::new(0);
        r.push(b"abc");
        assert_eq!(r.contents(), b"c");
    }

    #[test]
    fn default_is_five_twelve_kibibytes() {
        assert_eq!(DEFAULT_RING_BYTES, 512 * 1024);
    }
}
