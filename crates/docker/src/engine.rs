//! The engine's HTTP API through `bollard`: state, actions, events, logs, statistics, `exec`, inspection.
use absinthe_i18n::tr;
use std::collections::BTreeMap;

use bollard::Docker;
use bollard::container::LogOutput;
use bollard::query_parameters::{
    EventsOptionsBuilder, ListContainersOptionsBuilder, ListImagesOptionsBuilder, LogsOptionsBuilder, RemoveContainerOptionsBuilder, StatsOptionsBuilder,
};
use futures_util::{Stream, StreamExt};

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

impl Engine {
    pub(crate) fn client(&self) -> &Docker {
        &self.docker
    }

    /// `npipe://`, `unix://` or `tcp://`; `ssh://` is the IDE's SSH connection's job.
    pub fn connect(endpoint: &str) -> Result<Engine, DockerError> {
        if let Some(name) = endpoint.strip_prefix("dial://") {
            let dial = crate::dial::find(name).ok_or_else(|| DockerError::Unreachable { message: tr!("rs.docker.engine.is_not_connected", name = name) })?;
            let mut builder = hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new());
            builder.pool_max_idle_per_host(0);
            let client = std::sync::Arc::new(builder.build(crate::dial::Connector(dial)));
            let version = bollard::ClientVersion { major_version: 1, minor_version: 44 };
            let transport = move |req: bollard::BollardRequest| {
                let client = client.clone();
                Box::pin(async move { client.request(req).await.map_err(bollard::errors::Error::from) }) as std::pin::Pin<Box<dyn std::future::Future<Output = Result<_, bollard::errors::Error>> + Send>>
            };
            return Ok(Engine { docker: Docker::connect_with_custom_transport(transport, Some("http://docker"), 120, &version)? });
        }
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

    /// Removes `id` even when it runs (killed, not stopped: a throwaway test database has nothing to flush).
    pub async fn remove_now(&self, id: &str, volumes: bool) -> Result<(), DockerError> {
        self.docker.remove_container(id, Some(RemoveContainerOptionsBuilder::default().v(volumes).force(true).build())).await?;
        Ok(())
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

    /// The full inspection of a container, as the engine returns it.
    pub async fn inspect(&self, id: &str) -> Result<serde_json::Value, DockerError> {
        Ok(serde_json::to_value(self.docker.inspect_container(id, None).await?).unwrap_or_default())
    }
}
