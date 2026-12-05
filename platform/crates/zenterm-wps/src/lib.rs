//! `zenterm-wps` — the workspace pub/sub broker.
//!
//! Topics are `:`-separated segments such as `block:blk-1:cwd`. Subscription
//! patterns use the same segments plus two wildcards:
//!
//! * `*` matches exactly one segment;
//! * `**` matches zero or more segments.
//!
//! Every resource is bounded: the [`Broker`] keeps a fixed-size ring of recent
//! events for [`Broker::history`], and each [`Subscription`] owns a fixed-size
//! queue. A slow subscriber never blocks publishers — when its queue is full the
//! *oldest* queued event is discarded and [`Subscription::dropped`] is bumped.
#![forbid(unsafe_code)]

mod broker;
mod topic;

pub use broker::{Broker, Event, Subscription};
pub use topic::topic_matches;
