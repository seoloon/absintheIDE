//! The one ACP client of the core (conception §2.2): JSON-RPC 2.0, one message per line, over the agent's stdio.

pub mod client;
pub mod framing;
pub mod types;

pub use client::{AcpClient, AgentCaps, LaunchSpec, NewSession};
