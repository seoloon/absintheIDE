//! Throwaway or persistent database containers for the IDE (conception phase 5 §3.8): what to run (`plan`, pure), the
//! running of it, and which containers a crash left behind. Everything it creates carries `dev.absinthe.managed=1`;
//! cleaning touches nothing else. Published on 127.0.0.1 only.
use absinthe_i18n::tr;
use std::collections::BTreeMap;

use bollard::models::{ContainerCreateBody, HostConfig, PortBinding};
use bollard::query_parameters::{CreateContainerOptionsBuilder, CreateImageOptionsBuilder};
use futures_util::StreamExt;

use crate::engine::Engine;
use crate::model::{Container, DockerError, DockerSnapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbEngine {
    Postgres,
    MySql,
    MariaDb,
    Redis,
}

pub const MANAGED: &str = "dev.absinthe.managed";
pub const TEMPORARY: &str = "dev.absinthe.temporary";
pub const PROJECT: &str = "dev.absinthe.project";

#[derive(Clone, Debug)]
pub struct ProvisionSpec {
    pub engine: DbEngine,
    pub version: String,
    pub name: String,
    pub persistent: bool,
    pub project_hash: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProvisionPlan {
    pub image: String,
    pub container_name: String,
    pub host_port: u16,
    pub container_port: u16,
    /// Always loopback: a test database is never reachable from the network.
    pub bind: &'static str,
    pub labels: BTreeMap<String, String>,
    /// `absinthe-<project>-<name>` for a persistent database; none for a temporary one (its anonymous volumes go with it).
    pub volume: Option<String>,
    pub volume_path: &'static str,
    pub env: Vec<String>,
    pub cmd: Vec<String>,
    pub user: Option<String>,
    pub database: Option<String>,
}

/// Names Docker accepts for a container or volume.
fn slug(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '.' { c } else { '-' }).collect();
    t.trim_matches('-').chars().take(40).collect()
}

fn usual(e: DbEngine) -> u16 {
    match e {
        DbEngine::Postgres => 5432,
        DbEngine::MySql | DbEngine::MariaDb => 3306,
        DbEngine::Redis => 6379,
    }
}

/// The usual port when it is free, else the first free one from 54320.
pub fn pick_port(usual: u16, in_use: &dyn Fn(u16) -> bool) -> Option<u16> {
    if !in_use(usual) {
        return Some(usual);
    }
    (54320..54420).find(|p| !in_use(*p))
}

pub fn plan(spec: &ProvisionSpec, port_in_use: &dyn Fn(u16) -> bool, password: &str) -> Result<ProvisionPlan, String> {
    let name = slug(&spec.name);
    if name.is_empty() {
        return Err(tr!("rs.docker.provision.empty_database_name").into());
    }
    let version = if spec.version.is_empty() { "latest".to_string() } else { spec.version.clone() };
    let cport = usual(spec.engine);
    let host_port = pick_port(cport, port_in_use).ok_or(tr!("rs.docker.provision.no_free_port_between_54320"))?;
    let (image, env, cmd, user, database, path) = match spec.engine {
        DbEngine::Postgres => {
            let major = version.split(['.', '-']).next().and_then(|m| m.parse::<u32>().ok());
            // PostgreSQL 18 moved its data directory up one level.
            (format!("postgres:{version}"), vec![format!("POSTGRES_PASSWORD={password}"), "POSTGRES_DB=app".into()], vec![], Some("postgres".to_string()), Some("app".to_string()), if major.is_some_and(|m| m >= 18) { "/var/lib/postgresql" } else { "/var/lib/postgresql/data" })
        }
        DbEngine::MySql => (format!("mysql:{version}"), vec![format!("MYSQL_ROOT_PASSWORD={password}"), "MYSQL_DATABASE=app".into()], vec![], Some("root".to_string()), Some("app".to_string()), "/var/lib/mysql"),
        DbEngine::MariaDb => (format!("mariadb:{version}"), vec![format!("MARIADB_ROOT_PASSWORD={password}"), "MARIADB_DATABASE=app".into()], vec![], Some("root".to_string()), Some("app".to_string()), "/var/lib/mysql"),
        DbEngine::Redis => (format!("redis:{version}"), vec![], vec!["redis-server".into(), "--requirepass".into(), password.to_string()], None, None, "/data"),
    };
    let project = slug(&spec.project_hash);
    let mut labels = BTreeMap::from([(MANAGED.to_string(), "1".to_string()), (PROJECT.to_string(), spec.project_hash.clone())]);
    if !spec.persistent {
        labels.insert(TEMPORARY.to_string(), "1".to_string());
    }
    Ok(ProvisionPlan {
        image,
        container_name: format!("absinthe-{project}-{name}"),
        host_port,
        container_port: cport,
        bind: "127.0.0.1",
        labels,
        volume: spec.persistent.then(|| format!("absinthe-{project}-{name}")),
        volume_path: path,
        env,
        cmd,
        user,
        database,
    })
}

/// Containers of this IDE left running as « temporary » (the IDE closed without removing them): nothing unlabelled is
/// ever a candidate.
pub fn cleanup_candidates(snapshot: &DockerSnapshot) -> Vec<&Container> {
    snapshot.containers.iter().filter(|c| c.labels.get(MANAGED).is_some_and(|v| v == "1") && c.labels.get(TEMPORARY).is_some_and(|v| v == "1")).collect()
}

impl Engine {
    /// Pulls the image when it is not here (`progress` gets the engine's status lines), creates and starts the
    /// container; its id.
    pub async fn provision(&self, plan: &ProvisionPlan, progress: &(dyn Fn(String) + Sync)) -> Result<String, DockerError> {
        let d = self.client();
        if d.inspect_image(&plan.image, None::<bollard::query_parameters::InspectImageOptions>).await.is_err() {
            let (from, tag) = plan.image.split_once(':').unwrap_or((&plan.image, "latest"));
            let mut pull = d.create_image(Some(CreateImageOptionsBuilder::default().from_image(from).tag(tag).build()), None, None);
            while let Some(step) = pull.next().await {
                let info = step?;
                if let Some(status) = info.status {
                    progress(format!("{status}{}", info.progress_detail.and_then(|p| Some(format!(" {}/{}", p.current?, p.total?))).unwrap_or_default()));
                }
            }
        }
        let key = format!("{}/tcp", plan.container_port);
        let host = HostConfig {
            port_bindings: Some([(key.clone(), Some(vec![PortBinding { host_ip: Some(plan.bind.into()), host_port: Some(plan.host_port.to_string()) }]))].into()),
            binds: plan.volume.as_ref().map(|v| vec![format!("{v}:{}", plan.volume_path)]),
            ..Default::default()
        };
        let body = ContainerCreateBody {
            image: Some(plan.image.clone()),
            env: (!plan.env.is_empty()).then(|| plan.env.clone()),
            cmd: (!plan.cmd.is_empty()).then(|| plan.cmd.clone()),
            labels: Some(plan.labels.clone().into_iter().collect()),
            exposed_ports: Some(vec![key]),
            host_config: Some(host),
            ..Default::default()
        };
        let created = d.create_container(Some(CreateContainerOptionsBuilder::default().name(&plan.container_name).build()), body).await?;
        d.start_container(&created.id, None).await?;
        Ok(created.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(engine: DbEngine, persistent: bool) -> ProvisionSpec {
        ProvisionSpec { engine, version: "17-alpine".into(), name: "Shop Test".into(), persistent, project_hash: "ab12cd".into() }
    }
    fn container(name: &str, labels: &[(&str, &str)]) -> Container {
        Container { id: name.into(), name: name.into(), image: "x".into(), state: "running".into(), status: String::new(), ports: vec![], labels: labels.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), compose: None, created: 0 }
    }

    #[test]
    fn picks_free_port_when_default_taken() {
        let p = plan(&spec(DbEngine::Postgres, false), &|port| port == 5432, "pw").unwrap();
        assert_eq!((p.host_port, p.container_port), (54320, 5432));
        assert_eq!(plan(&spec(DbEngine::Postgres, false), &|port| port == 5432 || port == 54320, "pw").unwrap().host_port, 54321);
        assert_eq!(plan(&spec(DbEngine::Redis, false), &|_| false, "pw").unwrap().host_port, 6379, "the usual one when free");
        assert!(plan(&spec(DbEngine::Redis, false), &|_| true, "pw").is_err());
    }

    #[test]
    fn binds_loopback_only() {
        for e in [DbEngine::Postgres, DbEngine::MySql, DbEngine::MariaDb, DbEngine::Redis] {
            assert_eq!(plan(&spec(e, true), &|_| false, "pw").unwrap().bind, "127.0.0.1");
        }
    }

    #[test]
    fn temporary_db_has_no_named_volume() {
        let t = plan(&spec(DbEngine::Postgres, false), &|_| false, "pw").unwrap();
        assert_eq!((t.volume.clone(), t.labels.get(TEMPORARY).cloned()), (None, Some("1".into())));
        let p = plan(&spec(DbEngine::Postgres, true), &|_| false, "pw").unwrap();
        assert_eq!(p.volume.as_deref(), Some("absinthe-ab12cd-shop-test"));
        assert!(!p.labels.contains_key(TEMPORARY) && p.labels.get(MANAGED).is_some_and(|v| v == "1"));
        assert_eq!(p.container_name, "absinthe-ab12cd-shop-test");
        assert_eq!(plan(&ProvisionSpec { version: "18".into(), ..spec(DbEngine::Postgres, true) }, &|_| false, "pw").unwrap().volume_path, "/var/lib/postgresql");
        // The password is in the environment (or the command), nowhere else.
        assert!(t.env.contains(&"POSTGRES_PASSWORD=pw".to_string()) && !t.labels.values().any(|v| v.contains("pw")));
    }

    #[test]
    fn cleanup_only_touches_managed_resources() {
        let snap = DockerSnapshot {
            containers: vec![
                container("mine-temp", &[(MANAGED, "1"), (TEMPORARY, "1")]),
                container("mine-kept", &[(MANAGED, "1")]),
                container("authors-db", &[]),
                container("lookalike", &[(TEMPORARY, "1")]),
                container("other-managed", &[(MANAGED, "0"), (TEMPORARY, "1")]),
            ],
            ..Default::default()
        };
        assert_eq!(cleanup_candidates(&snap).iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["mine-temp"]);
    }
}
