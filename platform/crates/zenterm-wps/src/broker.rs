//! The [`Broker`] and its [`Subscription`] handles.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

use crate::topic::topic_matches;

/// One published event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Concrete topic the event was published on (never contains wildcards).
    pub topic: String,
    /// Arbitrary JSON payload.
    pub data: serde_json::Value,
    /// Broker-wide sequence number, monotonic from 1.
    pub seq: u64,
}

/// Per-subscriber bounded queue shared between the broker and the handle.
#[derive(Debug)]
struct Mailbox {
    queue: Mutex<VecDeque<Event>>,
    ready: Condvar,
    capacity: usize,
    dropped: AtomicU64,
    closed: AtomicBool,
}

impl Mailbox {
    fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            queue: Mutex::new(VecDeque::with_capacity(capacity.min(1024))),
            ready: Condvar::new(),
            capacity,
            dropped: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        }
    }

    /// Enqueue, discarding the oldest event when full.
    fn push(&self, ev: Event) {
        let mut q = self.queue.lock();
        while q.len() >= self.capacity {
            q.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        q.push_back(ev);
        drop(q);
        self.ready.notify_one();
    }
}

#[derive(Debug)]
struct SubEntry {
    pattern: String,
    mailbox: Arc<Mailbox>,
}

#[derive(Debug, Default)]
struct State {
    last_seq: u64,
    history: VecDeque<Event>,
    subs: HashMap<u64, SubEntry>,
    next_sub_id: u64,
}

/// Thread-safe pub/sub broker. Cheap to share via the returned `Arc`.
#[derive(Debug)]
pub struct Broker {
    state: Arc<Mutex<State>>,
    history_capacity: usize,
}

impl Broker {
    /// Creates a broker that remembers at most `history_capacity` recent events.
    pub fn new(history_capacity: usize) -> Arc<Broker> {
        Arc::new(Broker {
            state: Arc::new(Mutex::new(State::default())),
            history_capacity,
        })
    }

    /// Publishes `data` on `topic` and returns its sequence number (monotonic from 1).
    ///
    /// Never blocks on subscribers: full subscriber queues drop their oldest event.
    pub fn publish(&self, topic: &str, data: serde_json::Value) -> u64 {
        let mut st = self.state.lock();
        st.last_seq += 1;
        let ev = Event {
            topic: topic.to_owned(),
            data,
            seq: st.last_seq,
        };
        for sub in st.subs.values() {
            if topic_matches(&sub.pattern, topic) {
                sub.mailbox.push(ev.clone());
            }
        }
        if self.history_capacity > 0 {
            while st.history.len() >= self.history_capacity {
                st.history.pop_front();
            }
            st.history.push_back(ev);
        }
        st.last_seq
    }

    /// Subscribes to every future event whose topic matches `pattern`.
    ///
    /// The subscription buffers at most `capacity` events (minimum 1); when it
    /// overflows the oldest buffered event is discarded and counted.
    pub fn subscribe(&self, pattern: &str, capacity: usize) -> Subscription {
        let mailbox = Arc::new(Mailbox::new(capacity));
        let mut st = self.state.lock();
        st.next_sub_id += 1;
        let id = st.next_sub_id;
        st.subs.insert(
            id,
            SubEntry {
                pattern: pattern.to_owned(),
                mailbox: Arc::clone(&mailbox),
            },
        );
        Subscription {
            id,
            mailbox,
            state: Arc::downgrade(&self.state),
        }
    }

    /// Recent events (oldest first) whose topic matches `pattern`.
    pub fn history(&self, pattern: &str) -> Vec<Event> {
        let st = self.state.lock();
        st.history
            .iter()
            .filter(|e| topic_matches(pattern, &e.topic))
            .cloned()
            .collect()
    }

    /// Number of live subscriptions.
    pub fn subscriber_count(&self) -> usize {
        self.state.lock().subs.len()
    }

    /// Sequence number of the most recently published event (0 if none).
    pub fn last_seq(&self) -> u64 {
        self.state.lock().last_seq
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        // Wake any blocked receivers so they observe the closed broker.
        let st = self.state.lock();
        for sub in st.subs.values() {
            // Hold the queue lock so a receiver cannot miss the wake-up between
            // checking `closed` and starting to wait.
            let _q = sub.mailbox.queue.lock();
            sub.mailbox.closed.store(true, Ordering::Release);
            sub.mailbox.ready.notify_all();
        }
    }
}

/// A live subscription. Dropping it unsubscribes.
#[derive(Debug)]
pub struct Subscription {
    id: u64,
    mailbox: Arc<Mailbox>,
    state: Weak<Mutex<State>>,
}

impl Subscription {
    /// Waits up to `d` for the next event. Returns `None` on timeout, or
    /// immediately once the queue is empty and the broker has been dropped.
    pub fn recv_timeout(&self, d: Duration) -> Option<Event> {
        let deadline = Instant::now().checked_add(d);
        let mut q = self.mailbox.queue.lock();
        loop {
            if let Some(ev) = q.pop_front() {
                return Some(ev);
            }
            if self.mailbox.closed.load(Ordering::Acquire) {
                return None;
            }
            match deadline {
                Some(dl) => {
                    if self.mailbox.ready.wait_until(&mut q, dl).timed_out() {
                        return q.pop_front();
                    }
                }
                None => self.mailbox.ready.wait(&mut q),
            }
        }
    }

    /// Returns the next buffered event without blocking.
    pub fn try_recv(&self) -> Option<Event> {
        self.mailbox.queue.lock().pop_front()
    }

    /// Number of events discarded because this subscriber fell behind.
    pub fn dropped(&self) -> u64 {
        self.mailbox.dropped.load(Ordering::Relaxed)
    }

    /// Number of events currently buffered.
    pub fn pending(&self) -> usize {
        self.mailbox.queue.lock().len()
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state.lock().subs.remove(&self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seq_is_monotonic_from_one() {
        let b = Broker::new(8);
        assert_eq!(b.publish("a", json!(1)), 1);
        assert_eq!(b.publish("b", json!(2)), 2);
        assert_eq!(b.last_seq(), 2);
    }

    #[test]
    fn only_matching_events_are_delivered() {
        let b = Broker::new(8);
        let sub = b.subscribe("block:*:cwd", 8);
        b.publish("tab:x", json!(0));
        b.publish("block:a:cwd", json!(1));
        let e = sub.try_recv().unwrap();
        assert_eq!((e.topic.as_str(), e.seq), ("block:a:cwd", 2));
        assert!(sub.try_recv().is_none());
    }

    #[test]
    fn slow_subscriber_drops_oldest() {
        let b = Broker::new(0);
        let sub = b.subscribe("**", 3);
        for i in 0..10 {
            b.publish("t", json!(i));
        }
        assert_eq!(sub.dropped(), 7);
        let got: Vec<_> = std::iter::from_fn(|| sub.try_recv()).map(|e| e.data).collect();
        assert_eq!(got, vec![json!(7), json!(8), json!(9)]);
        assert!(b.history("**").is_empty(), "zero-capacity history keeps nothing");
    }

    #[test]
    fn history_is_bounded_and_filtered() {
        let b = Broker::new(4);
        for i in 0..10 {
            b.publish(if i % 2 == 0 { "even" } else { "odd" }, json!(i));
        }
        let all = b.history("**");
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].seq, 7);
        assert!(b.history("even").iter().all(|e| e.topic == "even"));
    }

    #[test]
    fn dropping_subscription_unsubscribes() {
        let b = Broker::new(1);
        let sub = b.subscribe("**", 1);
        assert_eq!(b.subscriber_count(), 1);
        drop(sub);
        assert_eq!(b.subscriber_count(), 0);
    }

    #[test]
    fn recv_timeout_wakes_on_publish_and_times_out() {
        let b = Broker::new(1);
        let sub = b.subscribe("x", 4);
        assert!(sub.recv_timeout(Duration::from_millis(20)).is_none());
        let b2 = Arc::clone(&b);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            b2.publish("x", json!("hi"));
        });
        let e = sub.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(e.data, json!("hi"));
        t.join().unwrap();
    }

    #[test]
    fn subscription_outlives_broker() {
        let b = Broker::new(1);
        let sub = b.subscribe("x", 4);
        b.publish("x", json!(1));
        drop(b);
        assert_eq!(sub.recv_timeout(Duration::from_secs(5)).unwrap().data, json!(1));
        assert!(sub.recv_timeout(Duration::from_secs(5)).is_none());
    }

    #[test]
    fn broker_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Broker>();
        assert_send_sync::<Subscription>();
    }
}
