mod support;
use absinthe_docker::Engine;
use support::Fake;

#[tokio::test]
async fn snapshot_groups_compose_by_label() {
    let fake = Fake::start().await;
    *fake.containers.lock().unwrap() = r#"[
      {"Id":"a1","Names":["/dev-db-1"],"Image":"postgres:17","State":"running","Status":"Up 2 minutes",
       "Ports":[{"IP":"127.0.0.1","PrivatePort":5432,"PublicPort":5433,"Type":"tcp"}],
       "Labels":{"com.docker.compose.project":"dev","com.docker.compose.service":"db"},"Created":1},
      {"Id":"b2","Names":["/lonely"],"Image":"alpine","State":"exited","Status":"Exited (0)","Labels":{},"Created":2}]"#
        .into();
    let snap = Engine::connect(&fake.endpoint()).unwrap().snapshot().await.unwrap();
    assert_eq!(snap.containers.len(), 2);
    let db = &snap.containers[0];
    assert_eq!((db.name.as_str(), db.state.as_str()), ("dev-db-1", "running"));
    assert_eq!(db.compose, Some(("dev".into(), "db".into())));
    assert_eq!((db.ports[0].private, db.ports[0].public), (5432, Some(5433)));
    assert_eq!(snap.containers[1].compose, None);
}

#[test]
fn ssh_endpoint_is_for_the_ide_connection() {
    assert!(matches!(Engine::connect("ssh://me@host"), Err(absinthe_docker::DockerError::NeedsSshConnection)));
}

/// The engine reached through connections the application dials itself (what an SSH channel is): snapshots and
/// streaming reads work, and no listener is needed on this machine.
#[tokio::test]
async fn dialed_engine_answers_without_a_listener() {
    let fake = Fake::start().await;
    *fake.containers.lock().unwrap() = r#"[{"Id":"a1","Names":["/x"],"Image":"alpine","State":"running","Status":"Up","Labels":{},"Created":1}]"#.into();
    let addr = fake.endpoint().trim_start_matches("tcp://").to_string();
    absinthe_docker::dial::register("fake", std::sync::Arc::new(move || {
        let addr = addr.clone();
        Box::pin(async move { Ok(Box::new(tokio::net::TcpStream::connect(addr).await?) as Box<dyn absinthe_docker::dial::Stream>) })
    }));
    let engine = Engine::connect("dial://fake").unwrap();
    assert_eq!(engine.snapshot().await.unwrap().containers[0].name, "x");
    assert!(matches!(Engine::connect("dial://nobody"), Err(absinthe_docker::DockerError::Unreachable { .. })));
}
