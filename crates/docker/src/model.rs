//! What the panels show: plain, serializable copies of the engine's answers.
use absinthe_i18n::tr;
use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DockerSnapshot {
    pub containers: Vec<Container>,
    pub images: Vec<Image>,
    pub volumes: Vec<Volume>,
    pub networks: Vec<Network>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: Vec<Port>,
    pub labels: std::collections::BTreeMap<String, String>,
    /// (project, service) from the Compose labels.
    pub compose: Option<(String, String)>,
    pub created: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Port {
    pub private: u16,
    pub public: Option<u16>,
    pub ip: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    pub id: String,
    pub tags: Vec<String>,
    pub size: i64,
    pub created: i64,
    pub containers: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub name: String,
    pub driver: String,
    pub mountpoint: String,
    pub labels: std::collections::BTreeMap<String, String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub id: String,
    pub cpu_percent: f64,
    pub mem_bytes: u64,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogStream {
    Out,
    Err,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// RFC 3339 with nanoseconds, as the engine writes it (fixed width, so strings compare in time order).
    pub ts: String,
    pub stream: LogStream,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DockerError {
    /// The `ssh://` context is served by the IDE's SSH connection (Task 12), not by this crate.
    NeedsSshConnection,
    /// The engine does not answer (stopped, restarting).
    Unreachable { message: String },
    Engine { message: String },
}

impl std::fmt::Display for DockerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsSshConnection => f.write_str("the context needs an SSH connection"),
            Self::Unreachable { message } | Self::Engine { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for DockerError {}

impl From<bollard::errors::Error> for DockerError {
    fn from(e: bollard::errors::Error) -> Self {
        use bollard::errors::Error::*;
        match e {
            DockerResponseServerError { .. } | DockerContainerWaitError { .. } => Self::Engine { message: e.to_string() },
            _ => Self::Unreachable { message: e.to_string() },
        }
    }
}

/// Removing is allowed only when the user typed the container's name (the box that names what goes away): `typed` is
/// compared to the name in the snapshot, not to anything the window says about it.
pub fn confirm_remove(snapshot: &DockerSnapshot, id: &str, typed: &str) -> Result<(), DockerError> {
    match snapshot.containers.iter().find(|c| c.id == id || c.name == id) {
        Some(c) if c.name == typed => Ok(()),
        Some(_) => Err(DockerError::Engine { message: tr!("rs.docker.model.missing_confirmation_the_container_name").into() }),
        None => Err(DockerError::Engine { message: tr!("rs.docker.model.unknown_container").into() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_requires_named_confirmation() {
        let c = Container { id: "a1".into(), name: "db".into(), image: String::new(), state: String::new(), status: String::new(), ports: vec![], labels: Default::default(), compose: None, created: 0 };
        let snap = DockerSnapshot { containers: vec![c], ..Default::default() };
        assert!(confirm_remove(&snap, "a1", "db").is_ok());
        assert!(confirm_remove(&snap, "a1", "").is_err());
        assert!(confirm_remove(&snap, "a1", "other").is_err());
        assert!(confirm_remove(&snap, "zz", "db").is_err());
    }
}
