//! Throwaway database servers in Docker, labelled `dev.absinthe.test=1` (the only containers the tests ever touch).
#![allow(dead_code)]
use std::process::Command;
use std::time::{Duration, Instant};

pub struct Server {
    pub name: String,
    pub port: u16,
}

fn docker(args: &[&str]) -> Option<String> {
    let out = Command::new("docker").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Starts `image` publishing `container_port` on a free port of 127.0.0.1.
pub fn start(image: &str, container_port: u16, env: &[&str], extra: &[&str]) -> Server {
    let name = format!("absinthe-test-{}-{}", std::process::id(), Instant::now().elapsed().subsec_nanos() ^ rand_suffix());
    let publish = format!("127.0.0.1::{container_port}");
    let mut args = vec!["run", "-d", "--rm", "--label", "dev.absinthe.test=1", "--name", &name, "-p", &publish];
    for e in env {
        args.extend(["-e", e]);
    }
    args.push(image);
    args.extend(extra);
    docker(&args).unwrap_or_else(|| panic!("docker run {image} failed (is the engine running?)"));
    let mapped = docker(&["port", &name, &format!("{container_port}/tcp")]).expect("port");
    let port = mapped.lines().next().unwrap().rsplit(':').next().unwrap().parse().unwrap();
    Server { name, port }
}

fn rand_suffix() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = docker(&["rm", "-f", &self.name]);
    }
}

/// Retries `f` until it succeeds or `secs` pass (a server takes a while to accept connections).
pub async fn wait<T, E: std::fmt::Display, F: std::future::Future<Output = Result<T, E>>>(secs: u64, mut f: impl FnMut() -> F) -> T {
    let t = Instant::now();
    loop {
        match f().await {
            Ok(v) => return v,
            Err(e) if t.elapsed() > Duration::from_secs(secs) => panic!("server not ready after {secs} s: {e}"),
            Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
        }
    }
}
