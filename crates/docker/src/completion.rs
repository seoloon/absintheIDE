//! Docker names for the terminal's completion (`docker exec <TAB>`): read from the snapshot the watcher keeps, never
//! from a command or the engine.
use std::sync::{Arc, RwLock};

use absinthe_project::complete::{CompletionSource, Kind, Need, Suggestion};

use crate::model::DockerSnapshot;

#[derive(Default)]
pub struct DockerCompletion {
    snapshot: RwLock<Option<Arc<DockerSnapshot>>>,
}

impl DockerCompletion {
    pub fn update(&self, snapshot: Option<DockerSnapshot>) {
        *self.snapshot.write().unwrap() = snapshot.map(Arc::new);
    }
}

/// The subcommands that act on a running container: those come first for them.
const RUNNING_FIRST: [&str; 8] = ["exec", "logs", "stop", "restart", "kill", "pause", "top", "stats"];

impl CompletionSource for DockerCompletion {
    fn suggest(&self, need: &Need, _prefix: &str) -> Vec<Suggestion> {
        let Some(snap) = self.snapshot.read().unwrap().clone() else { return Vec::new() };
        let suggestion = |label: &str, kind, detail: String| Suggestion { label: label.into(), insert: label.into(), kind, detail: Some(detail) };
        match need.known {
            "docker:containers" => {
                let running_first = need.words.iter().any(|w| RUNNING_FIRST.contains(&w.as_str()));
                let mut all: Vec<_> = snap.containers.iter().collect();
                if running_first {
                    all.sort_by_key(|c| c.state != "running");
                }
                all.into_iter().map(|c| suggestion(&c.name, Kind::Argument, format!("{} · {}", c.image, c.state))).collect()
            }
            "docker:images" => snap.images.iter().flat_map(|i| i.tags.iter()).map(|t| suggestion(t, Kind::Argument, "image".into())).collect(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Container;

    fn container(name: &str, state: &str) -> Container {
        Container { id: name.into(), name: name.into(), image: "img".into(), state: state.into(), status: String::new(), ports: vec![], labels: Default::default(), compose: None, created: 0 }
    }

    #[test]
    fn nothing_before_a_snapshot_and_running_first_after_exec() {
        let c = DockerCompletion::default();
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (w, rm) = (words(&["docker", "exec"]), words(&["docker", "rm"]));
        assert!(c.suggest(&Need { known: "docker:containers", words: &w }, "").is_empty());
        c.update(Some(DockerSnapshot { containers: vec![container("old", "exited"), container("web", "running")], ..Default::default() }));
        let names = |w: &[String]| c.suggest(&Need { known: "docker:containers", words: w }, "").into_iter().map(|s| s.label).collect::<Vec<_>>();
        assert_eq!(names(&w), ["web", "old"]);
        assert_eq!(names(&rm), ["old", "web"]);
    }
}
