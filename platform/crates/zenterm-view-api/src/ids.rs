//! Stable string identifiers shared by store, layout, cwd bus and views.
use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident, $prefix:literal) => {
        $(#[$m])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// Wrap an existing id string.
            pub fn new(s: impl Into<String>) -> Self { Self(s.into()) }
            /// The id as `&str`.
            pub fn as_str(&self) -> &str { &self.0 }
            /// Human/debug prefix used when generating ids.
            pub const PREFIX: &'static str = $prefix;
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{}({})", stringify!($name), self.0) }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
        }
        impl From<&str> for $name { fn from(s: &str) -> Self { Self(s.to_owned()) } }
        impl From<String> for $name { fn from(s: String) -> Self { Self(s) } }
    };
}

id_type!(
    /// A pane/block (one terminal, one files explorer, …).
    BlockId, "blk"
);
id_type!(
    /// A Layer-2 tab (Main, TermTab or GitWorktree).
    TabId, "tab"
);
id_type!(
    /// A Layer-1 workspace (project folder or SSH root).
    WorkspaceId, "ws"
);
