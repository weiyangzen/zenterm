//! Background forwarding threads wiring the daemon's buses together:
//!
//! * Hot-CWD bus → broker topic `cwd:hot`;
//! * config watcher → shared [`Config`] + broker topic `config:changed`;
//! * broker (`**`) → RPC [`EventSink`], so RPC subscribers see every broker event.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, select};
use parking_lot::RwLock;
use zenterm_config::Config;
use zenterm_cwd::HotCwdSnapshot;
use zenterm_rpc::EventSink;
use zenterm_wps::{Broker, Subscription};

/// How often the broker→RPC pump re-checks the stop flag while idle.
const POLL: Duration = Duration::from_millis(50);

/// Owns the forwarding threads; [`Bridges::stop`] joins them.
pub(crate) struct Bridges {
    stop_flag: Arc<AtomicBool>,
    /// Dropping the sender disconnects `stop_rx`, waking `select!` loops at once.
    stop_tx: Option<Sender<()>>,
    stop_rx: Option<Receiver<()>>,
    threads: Vec<JoinHandle<()>>,
}

impl Bridges {
    pub(crate) fn new() -> Self {
        let (tx, rx) = crossbeam_channel::bounded(0);
        Self {
            stop_flag: Arc::new(AtomicBool::new(false)),
            stop_tx: Some(tx),
            stop_rx: Some(rx),
            threads: Vec::new(),
        }
    }

    fn stop_rx(&self) -> Receiver<()> {
        self.stop_rx.clone().unwrap_or_else(crossbeam_channel::never)
    }

    fn spawn(&mut self, name: &str, f: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
        let handle = std::thread::Builder::new().name(name.into()).spawn(f)?;
        self.threads.push(handle);
        Ok(())
    }

    /// Publishes every debounced hot-CWD snapshot on `topic`.
    pub(crate) fn cwd_to_broker(
        &mut self,
        snapshots: Receiver<HotCwdSnapshot>,
        broker: Arc<Broker>,
        topic: &'static str,
    ) -> std::io::Result<()> {
        let stop = self.stop_rx();
        self.spawn("zt-srv-cwd", move || {
            loop {
                select! {
                    recv(snapshots) -> msg => match msg {
                        Ok(snap) => match serde_json::to_value(&snap) {
                            Ok(v) => { broker.publish(topic, v); }
                            Err(e) => tracing::error!(error = %e, "serialize hot-cwd snapshot"),
                        },
                        Err(_) => return,
                    },
                    recv(stop) -> _ => return,
                }
            }
        })
    }

    /// Stores each reloaded config and announces it on `topic`.
    pub(crate) fn config_reloads(
        &mut self,
        reloads: Receiver<Config>,
        current: Arc<RwLock<Config>>,
        broker: Arc<Broker>,
        topic: &'static str,
    ) -> std::io::Result<()> {
        let stop = self.stop_rx();
        self.spawn("zt-srv-config", move || {
            loop {
                select! {
                    recv(reloads) -> msg => match msg {
                        Ok(cfg) => {
                            *current.write() = cfg;
                            tracing::info!("configuration reloaded");
                            broker.publish(topic, serde_json::json!({}));
                        }
                        Err(_) => return,
                    },
                    recv(stop) -> _ => return,
                }
            }
        })
    }

    /// Forwards every broker event to RPC subscribers.
    pub(crate) fn broker_to_rpc(&mut self, sub: Subscription, sink: EventSink) -> std::io::Result<()> {
        let stop = Arc::clone(&self.stop_flag);
        self.spawn("zt-srv-events", move || {
            while !stop.load(Ordering::SeqCst) {
                if let Some(ev) = sub.recv_timeout(POLL) {
                    sink.publish(&ev.topic, ev.data);
                }
            }
            if sub.dropped() > 0 {
                tracing::warn!(dropped = sub.dropped(), "rpc event bridge dropped events");
            }
        })
    }

    /// Signals every thread to exit and joins them.
    pub(crate) fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        self.stop_tx.take();
        self.stop_rx.take();
        for t in self.threads.drain(..) {
            if t.join().is_err() {
                tracing::error!("srv bridge thread panicked");
            }
        }
    }
}

impl Drop for Bridges {
    fn drop(&mut self) {
        self.stop();
    }
}
