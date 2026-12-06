//! The engine's HTTP API through `bollard`: state, actions, events, logs, statistics, `exec`, inspection.
use std::collections::BTreeMap;

use bollard::Docker;
use bollard::container::LogOutput;
use bollard::exec::{CreateExecOptions, ResizeExecOptions, StartExecOptions, StartExecResults};
use bollard::query_parameters::{
    EventsOptionsBuilder, ListContainersOptionsBuilder, ListImagesOptionsBuilder, LogsOptionsBuilder, RemoveContainerOptionsBuilder, StatsOptionsBuilder,
};
use futures_util::{Stream, StreamExt};
use tokio::io::AsyncWrite;

use crate::model::*;

pub struct Engine {
    docker: Docker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
    /// With its anonymous volumes when `volumes`. The caller has the user's named confirmation (Task 2).
    Remove { volumes: bool },
}

/// A terminal inside a container: bytes out, bytes in, resize.
pub struct ExecTty {
    pub output: std::pin::Pin<Box<dyn Stream<Item = Result<Vec<u8>, DockerError>> + Send>>,
    pub input: std::pin::Pin<Box<dyn AsyncWrite + Send>>,
    exec_id: String,
    docker: Docker,
}

impl ExecTty {
    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), DockerError> {
        Ok(self.docker.resize_exec(&self.exec_id, ResizeExecOptions { width: cols, height: rows }).await?)
    }
}

impl Engine {
    /// `npipe://`, `unix://` or `tcp://`; `ssh://` is the IDE's SSH connection's job.
    pub fn connect(endpoint: &str) -> Result<Engine, DockerError> {
        if endpoint.starts_with("ssh://") {
            return Err(DockerError::NeedsSshConnection);
        }
        Ok(Engine { docker: Docker::connect_with_host(endpoint)? })
    }

    pub async fn version(&self) -> Result<String, DockerError> {
        Ok(self.docker.version().await?.version.unwrap_or_default())
    }

    pub async fn snapshot(&self) -> Result<DockerSnapshot, DockerError> {
        let d = &self.docker;
        let (containers, images, volumes, networks) = tokio::try_join!(
            d.list_containers(Some(ListContainersOptionsBuilder::default().all(true).build())),
            d.list_images(Some(ListImagesOptionsBuilder::default().build())),
            d.list_volumes(None::<bollard::query_parameters::ListVolumesOptions>),
            d.list_networks(None::<bollard::query_parameters::ListNetworksOptions>),
        )?;
        let containers = containers
            .into_iter()
            .map(|c| {
                let labels: BTreeMap<String, String> = c.labels.unwrap_or_default().into_iter().collect();
                let compose = labels.get("com.docker.compose.project").zip(labels.get("com.docker.compose.service")).map(|(p, s)| (p.clone(), s.clone()));
                Container {
                    id: c.id.unwrap_or_default(),
                    name: c.names.unwrap_or_default().first().map(|n| n.trim_start_matches('/').to_string()).unwrap_or_default(),
                    image: c.image.unwrap_or_default(),
                    state: c.state.map(|s| s.to_string()).unwrap_or_default(),
                    status: c.status.unwrap_or_default(),
                    ports: c.ports.unwrap_or_default().into_iter().map(|p| Port { private: p.private_port, public: p.public_port, ip: p.ip }).collect(),
                    labels,
                    compose,
                    created: c.created.unwrap_or_default(),
                }
            })
            .collect();
        Ok(DockerSnapshot {
            containers,
            images: images.into_iter().map(|i| Image { id: i.id, tags: i.repo_tags, size: i.size, created: i.created, containers: i.containers }).collect(),
            volumes: volumes
                .volumes
                .unwrap_or_default()
                .into_iter()
                .map(|v| Volume { name: v.name, driver: v.driver, mountpoint: v.mountpoint, labels: v.labels.into_iter().collect() })
                .collect(),
            networks: networks
                .into_iter()
                .map(|n| Network { id: n.id.unwrap_or_default(), name: n.name.unwrap_or_default(), driver: n.driver.unwrap_or_default(), scope: n.scope.unwrap_or_default() })
                .collect(),
        })
    }

    /// One item per change worth reloading for (containers, images, volumes, networks; not `exec` noise). Ends with the
    /// connection: the caller reconnects.
    pub fn events(&self) -> impl Stream<Item = Result<(), DockerError>> + use<> {
        self.docker.events(Some(EventsOptionsBuilder::default().build())).filter_map(|ev| async move {
            match ev {
                Ok(e) if e.action.as_deref().is_some_and(|a| a.starts_with("exec_")) => None,
                Ok(_) => Some(Ok(())),
                Err(e) => Some(Err(e.into())),
            }
        })
    }

    pub async fn act(&self, id: &str, action: Action) -> Result<(), DockerError> {
        let d = &self.docker;
        match action {
            Action::Start => d.start_container(id, None).await.map(drop),
            Action::Stop => d.stop_container(id, None).await.map(drop),
            Action::Restart => d.restart_container(id, None).await,
            Action::Remove { volumes } => d.remove_container(id, Some(RemoveContainerOptionsBuilder::default().v(volumes).build())).await,
        }?;
        Ok(())
    }

    /// Lines of `id`'s log from `since` (whole seconds, the engine's granularity), timestamped; `follow` keeps going.
    pub fn logs(&self, id: &str, since: i32, follow: bool) -> impl Stream<Item = Result<LogLine, DockerError>> + use<> {
        let opts = LogsOptionsBuilder::default().stdout(true).stderr(true).timestamps(true).follow(follow).since(since).build();
        self.docker.logs(id, Some(opts)).filter_map(|out| async move {
            let (stream, bytes) = match out {
                Ok(LogOutput::StdErr { message }) => (LogStream::Err, message),
                Ok(LogOutput::StdOut { message } | LogOutput::Console { message }) => (LogStream::Out, message),
                Ok(_) => return None,
                Err(e) => return Some(Err(e.into())),
            };
            let text = String::from_utf8_lossy(&bytes);
            let text = text.trim_end_matches(['\n', '\r']);
            let (ts, text) = text.split_once(' ').unwrap_or((text, ""));
            Some(Ok(LogLine { ts: ts.to_string(), stream, text: text.to_string() }))
        })
    }

    /// CPU % and memory of each running container in `ids` (one sample each).
    pub async fn stats_once(&self, ids: &[String]) -> Vec<Stats> {
        let one = |id: String| async move {
            let opts = StatsOptionsBuilder::default().stream(false).one_shot(false).build();
            let s = self.docker.stats(&id, Some(opts)).next().await?.ok()?;
            let cpu = s.cpu_stats.as_ref()?;
            let pre = s.precpu_stats.as_ref()?;
            let total = |c: &bollard::models::ContainerCpuStats| c.cpu_usage.as_ref().and_then(|u| u.total_usage).unwrap_or(0) as f64;
            let delta = total(cpu) - total(pre);
            let system = cpu.system_cpu_usage.unwrap_or(0) as f64 - pre.system_cpu_usage.unwrap_or(0) as f64;
            let cpus = cpu.online_cpus.unwrap_or(1).max(1) as f64;
            let cpu_percent = if system > 0.0 && delta > 0.0 { delta / system * cpus * 100.0 } else { 0.0 };
            Some(Stats { id, cpu_percent, mem_bytes: s.memory_stats.and_then(|m| m.usage).unwrap_or(0) })
        };
        futures_util::future::join_all(ids.iter().cloned().map(one)).await.into_iter().flatten().collect()
    }

    /// A terminal in `id`: `bash` when the image has it, else `sh`.
    pub async fn exec_tty(&self, id: &str, cols: u16, rows: u16) -> Result<ExecTty, DockerError> {
        let script = "command -v bash >/dev/null 2>&1 && exec bash || exec sh";
        let exec = self
            .docker
            .create_exec(
                id,
                CreateExecOptions {
                    cmd: Some(vec!["sh".to_string(), "-c".into(), script.into()]),
                    attach_stdin: Some(true),
                    attach_stdout: Some(true),
                    attach_stderr: Some(true),
                    tty: Some(true),
                    ..Default::default()
                },
            )
            .await?;
        match self.docker.start_exec(&exec.id, Some(StartExecOptions { tty: true, ..Default::default() })).await? {
            StartExecResults::Attached { output, input } => {
                let out = output.map(|r| r.map(|o| o.into_bytes().to_vec()).map_err(DockerError::from));
                let tty = ExecTty { output: Box::pin(out), input, exec_id: exec.id, docker: self.docker.clone() };
                tty.resize(cols, rows).await?;
                Ok(tty)
            }
            StartExecResults::Detached => Err(DockerError::Engine { message: "exec detached".into() }),
        }
    }

    /// The full inspection of a container, as the engine returns it.
    pub async fn inspect(&self, id: &str) -> Result<serde_json::Value, DockerError> {
        Ok(serde_json::to_value(self.docker.inspect_container(id, None).await?).unwrap_or_default())
    }
}
