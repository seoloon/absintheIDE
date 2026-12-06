//! Compose goes through the user's `docker compose` (their configuration, credentials, plugins): the exact command
//! line is built here, shown, then run.
use std::path::Path;

pub use absinthe_project::detect::compose::{FILES, services};

pub enum ComposeAction {
    Up { services: Vec<String> },
    Stop,
    Restart,
    /// `volumes`: also delete the named volumes (`-v`); only by an explicit option naming them.
    Down { volumes: bool },
    Logs,
}

pub fn command(file: &Path, project: &str, action: ComposeAction) -> Vec<String> {
    let mut v: Vec<String> = ["docker", "compose", "-f"].map(String::from).to_vec();
    v.push(file.to_string_lossy().into_owned());
    v.extend(["-p".into(), project.to_string()]);
    match action {
        ComposeAction::Up { services } => {
            v.extend(["up".into(), "-d".into()]);
            v.extend(services);
        }
        ComposeAction::Stop => v.push("stop".into()),
        ComposeAction::Restart => v.push("restart".into()),
        ComposeAction::Down { volumes } => {
            v.push("down".into());
            if volumes {
                v.push("-v".into());
            }
        }
        ComposeAction::Logs => v.extend(["logs".into(), "-f".into(), "--no-color".into()]),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines() {
        let f = Path::new("compose.yaml");
        assert_eq!(command(f, "dev", ComposeAction::Up { services: vec!["db".into()] }).join(" "), "docker compose -f compose.yaml -p dev up -d db");
        assert_eq!(command(f, "dev", ComposeAction::Down { volumes: true }).join(" "), "docker compose -f compose.yaml -p dev down -v");
        assert_eq!(command(f, "dev", ComposeAction::Down { volumes: false }).last().unwrap(), "down");
    }

    #[test]
    fn services_from_yaml() {
        let s = services("services:\n  db:\n    image: postgres:17\n  web:\n    build: .\n");
        assert_eq!(s.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["db", "web"]);
    }
}
