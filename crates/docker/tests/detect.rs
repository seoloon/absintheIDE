use std::path::PathBuf;

use absinthe_docker::detect::{DetectEnv, Os, candidates, context_host, detect, install_command};
use absinthe_docker::DockerState;

fn env(os: Os, host: Option<&str>, cli: bool) -> DetectEnv {
    DetectEnv { docker_host: host.map(String::from), cli: cli.then(|| PathBuf::from("docker-not-run")), home: PathBuf::from("/home/me"), os }
}

#[test]
fn docker_host_wins() {
    let e = env(Os::Linux, Some("tcp://10.0.0.2:2375"), true);
    assert_eq!(candidates(&e, Some("unix:///ctx.sock")), ["tcp://10.0.0.2:2375"]);
    assert_eq!(candidates(&env(Os::Linux, None, true), Some("unix:///ctx.sock"))[0], "unix:///ctx.sock");
}

#[test]
fn default_endpoints_per_os() {
    assert_eq!(candidates(&env(Os::Windows, None, true), None), ["npipe:////./pipe/docker_engine"]);
    let mac = candidates(&env(Os::Mac, None, true), None);
    assert!(mac.contains(&"unix:///home/me/.orbstack/run/docker.sock".to_string()) && mac.contains(&"unix:///home/me/.colima/default/docker.sock".to_string()));
    assert_eq!(candidates(&env(Os::Linux, None, true), None)[0], "unix:///var/run/docker.sock");
    // The context's endpoint is not listed twice.
    assert_eq!(candidates(&env(Os::Windows, None, true), Some("npipe:////./pipe/docker_engine")).len(), 1);
}

#[test]
fn context_endpoint_is_read_from_the_json() {
    assert_eq!(context_host(r#"{"Host":"npipe:////./pipe/dockerDesktopLinuxEngine"}"#).as_deref(), Some("npipe:////./pipe/dockerDesktopLinuxEngine"));
    assert_eq!(context_host("nope"), None);
}

#[tokio::test]
async fn stopped_when_cli_present_and_engine_silent() {
    let state = detect(&env(Os::Linux, Some("tcp://127.0.0.1:1"), true)).await;
    assert_eq!(state, DockerState::Stopped { app: None });
}

#[tokio::test]
async fn not_installed_without_cli_or_app() {
    assert_eq!(detect(&env(Os::Linux, Some("tcp://127.0.0.1:1"), false)).await, DockerState::NotInstalled);
}

#[test]
fn install_commands_are_shown_not_run() {
    assert_eq!(install_command(Os::Windows).join(" "), "winget install -e --id Docker.DockerDesktop");
    assert_eq!(install_command(Os::Mac).join(" "), "brew install --cask docker");
}
