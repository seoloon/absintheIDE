//! The completion specifications: `@withfig/autocomplete`'s, converted to plain JSON by `scripts/fig-specs.mjs`
//! (`crates/project/fig/`, MIT), embedded, each parsed the first time its command is completed.
//!
//! Only data is read here. A generator is `{ template }` or `{ known }`; any other field (a `script` of an unconverted
//! specification) is not even read: serde skips it.

use std::sync::OnceLock;

use serde::Deserialize;

/// One or several (`"name": "-p"` or `["-p", "--package"]`).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(from = "OneOrManyRaw<T>")]
pub struct Many<T>(pub Vec<T>);

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrManyRaw<T> {
    One(T),
    Many(Vec<T>),
}

impl<T> From<OneOrManyRaw<T>> for Many<T> {
    fn from(r: OneOrManyRaw<T>) -> Self {
        match r {
            OneOrManyRaw::One(t) => Many(vec![t]),
            OneOrManyRaw::Many(v) => Many(v),
        }
    }
}

/// A command or a subcommand.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Spec {
    pub name: Many<String>,
    pub description: Option<String>,
    pub subcommands: Vec<Spec>,
    pub options: Vec<Opt>,
    pub args: Many<Arg>,
    /// Another specification of the set takes over (`docker compose` → `docker-compose`).
    pub load_spec: Option<String>,
    pub hidden: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Opt {
    pub name: Many<String>,
    pub description: Option<String>,
    pub args: Many<Arg>,
    /// Also valid in the subcommands.
    pub is_persistent: bool,
    pub is_repeatable: bool,
    pub hidden: bool,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Arg {
    pub name: Option<String>,
    pub description: Option<String>,
    pub suggestions: Vec<Choice>,
    pub template: Many<String>,
    pub generators: Many<Generator>,
    pub is_optional: bool,
    pub is_variadic: bool,
    /// The words that follow are a command line of their own (`npx`, `sudo`).
    pub is_command: bool,
}

/// A fixed value of an argument.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Choice {
    Name(String),
    Full {
        name: Many<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        hidden: bool,
    },
}

/// What the converted generator lists: paths (`template`), or what the core knows (`known`). Nothing is ever run.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Generator {
    pub template: Many<String>,
    pub known: Option<String>,
}

impl Spec {
    pub fn from_json(json: &str) -> Result<Spec, serde_json::Error> {
        serde_json::from_str(json)
    }
}

macro_rules! specs {
    ($($name:literal),* $(,)?) => {
        const SPECS: &[(&str, &str)] = &[$(($name, include_str!(concat!("../../fig/", $name, ".json")))),*];
    };
}
specs!["bun", "cargo", "cat", "cd", "docker", "docker-compose", "gh", "git", "ls", "next", "node", "npm", "npx", "pip", "pnpm", "python", "rustc", "rustup", "uv", "vite", "yarn"];

/// The names of the commands that have a specification.
pub fn commands() -> impl Iterator<Item = &'static str> {
    SPECS.iter().map(|(n, _)| *n)
}

/// The specification of `command` (`pnpm`, `cargo`), parsed the first time it is asked for.
pub fn get(command: &str) -> Option<&'static Spec> {
    static PARSED: [OnceLock<Option<Spec>>; SPECS.len()] = [const { OnceLock::new() }; SPECS.len()];
    let i = SPECS.iter().position(|(n, _)| *n == command)?;
    PARSED[i].get_or_init(|| Spec::from_json(SPECS[i].1).map_err(|e| eprintln!("spécification « {command} » illisible : {e}")).ok()).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_spec_parses() {
        assert_eq!(SPECS.len(), 21);
        for name in commands() {
            assert!(get(name).is_some(), "{name}");
        }
    }
}
