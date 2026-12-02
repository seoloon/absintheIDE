//! Typed identifiers, serialized as their inner value.
use serde::{Deserialize, Serialize};

macro_rules! id {
    ($name:ident, $inner:ty) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub $inner);
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id!(WindowId, String);
id!(PanelId, String);
id!(WorkspaceId, u64);
id!(DocId, u64);
id!(TermId, u32);

// Numeric ids are cheap to copy.
impl Copy for WorkspaceId {}
impl Copy for DocId {}
impl Copy for TermId {}

impl From<&str> for WindowId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}
impl From<&str> for PanelId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}
