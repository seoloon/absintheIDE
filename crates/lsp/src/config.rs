//! `languages.toml`: languages (LSP id ↔ file extensions) and the servers that handle them. Defaults are
//! embedded; the user's file replaces entries by `id`, disables them, or adds new ones, without recompiling.

use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

const DEFAULTS: &str = include_str!("languages.toml");

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct LanguageConfig {
    pub id: String,
    pub extensions: Vec<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// A file that marks a root, optionally only when it contains `contains`. Written `"Cargo.toml"` or
/// `{ file = "Cargo.toml", contains = "[workspace]" }`.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(from = "MarkerRepr")]
pub struct Marker {
    pub file: String,
    pub contains: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum MarkerRepr {
    File(String),
    Full { file: String, contains: Option<String> },
}

impl From<MarkerRepr> for Marker {
    fn from(m: MarkerRepr) -> Self {
        match m {
            MarkerRepr::File(file) => Marker { file, contains: None },
            MarkerRepr::Full { file, contains } => Marker { file, contains },
        }
    }
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct ServerConfig {
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub languages: Vec<String>,
    #[serde(default)]
    pub root_markers: Vec<Marker>,
    #[serde(default)]
    pub workspace_markers: Vec<Marker>,
    pub install: Option<String>,
    /// Shipped with the IDE (`<resources>/servers`, updatable into `<data>/servers`): the folder of its module.
    pub module: Option<String>,
    /// npm package of the module, run with the shipped Node (`node <its bin entry>`).
    pub package: Option<String>,
    /// Declared or replaced by the user's `languages.toml`: its command runs as written.
    #[serde(skip)]
    pub user: bool,
    /// Knows only regions of the file (`slint! { }` in Rust): asked first for hover and go-to, passing them on when
    /// it has nothing there, and left out of the others (its completions would show everywhere in the file).
    #[serde(default)]
    pub embedded: bool,
    /// Environment variables of its process, over the IDE's.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub init_options: Value,
    #[serde(default)]
    pub settings: Value,
    /// Restricted mode (project not trusted, conception phase 3 §12). Absent: the server does not start (ESLint and
    /// Tailwind load the project's JavaScript configuration); else it starts with these merged over its own.
    pub restricted: Option<Restricted>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// What a server gets in restricted mode, over its `init_options` and `settings` (`{}`: nothing changes).
#[derive(Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Restricted {
    #[serde(default)]
    pub init_options: Value,
    #[serde(default)]
    pub settings: Value,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Default)]
struct File {
    #[serde(default)]
    language: Vec<LanguageConfig>,
    #[serde(default)]
    server: Vec<ServerConfig>,
}

#[derive(Clone, Debug)]
pub struct Registry {
    languages: Vec<LanguageConfig>,
    servers: Vec<ServerConfig>,
    /// The JSON schemas shipped with the IDE (`set_schemas_dir`).
    schemas: Option<PathBuf>,
}

/// `from` replaced by `to` in every string of `v`.
fn replace_in(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::String(s) if s.contains(from) => *s = s.replace(from, to),
        Value::Array(a) => a.iter_mut().for_each(|x| replace_in(x, from, to)),
        Value::Object(o) => o.values_mut().for_each(|x| replace_in(x, from, to)),
        _ => {}
    }
}

/// Moved to the core (git uses it too); kept here for the existing callers.
pub use absinthe_core::process::shell_quote;

/// Same `id`: the user's entry replaces the default in place; new ids are appended.
fn merge<T>(base: &mut Vec<T>, user: Vec<T>, id: impl Fn(&T) -> &str) {
    for u in user {
        match base.iter().position(|b| id(b) == id(&u)) {
            Some(i) => base[i] = u,
            None => base.push(u),
        }
    }
}

impl Registry {
    /// The defaults merged with the user's file; an invalid user file is reported and ignored.
    pub fn load(user: Option<&str>) -> (Registry, Option<String>) {
        let defaults: File = toml::from_str(DEFAULTS).expect("languages.toml embarqué invalide");
        let mut reg = Registry { languages: defaults.language, servers: defaults.server, schemas: None };
        let error = match user.map(toml::from_str::<File>) {
            Some(Ok(mut u)) => {
                for s in &mut u.server {
                    s.user = true;
                    // Replacing a default (its command, its settings) keeps what restricted mode cuts.
                    if s.restricted.is_none() {
                        s.restricted = reg.server(&s.id).and_then(|d| d.restricted.clone());
                    }
                }
                merge(&mut reg.languages, u.language, |l| &l.id);
                merge(&mut reg.servers, u.server, |s| &s.id);
                None
            }
            Some(Err(e)) => Some(tr!("rs.lsp.config.languages_toml_ignored", e = e)),
            None => None,
        };
        reg.languages.retain(|l| l.enabled);
        reg.servers.retain(|s| s.enabled);
        (reg, error)
    }

    /// What `file` (a plugin's) declares under ids already taken, and that is therefore ignored.
    pub fn taken(&self, file: &str) -> Vec<String> {
        let Ok(file) = toml::from_str::<File>(file) else { return Vec::new() };
        let languages = file.language.iter().filter(|l| self.languages.iter().any(|x| x.id == l.id)).map(|l| format!("langage {}", l.id));
        languages.chain(file.server.iter().filter(|s| self.server(&s.id).is_some()).map(|s| tr!("rs.lsp.config.server", a0 = s.id))).collect()
    }

    /// Adds what plugins declare, only under new ids: a plugin never replaces a default nor the user's entry.
    pub fn add_plugins(&mut self, files: &[String]) {
        for file in files.iter().filter_map(|t| toml::from_str::<File>(t).ok()) {
            for l in file.language.into_iter().filter(|l| l.enabled) {
                if !self.languages.iter().any(|x| x.id == l.id) {
                    self.languages.push(l);
                }
            }
            for mut s in file.server.into_iter().filter(|s| s.enabled) {
                // Never in restricted mode, never a shipped module.
                (s.restricted, s.module, s.package, s.install) = (None, None, None, None);
                if self.server(&s.id).is_none() {
                    self.servers.push(s);
                }
            }
        }
    }

    /// LSP language id of a file, from its extension.
    pub fn language_of(&self, path: &Path) -> Option<&str> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        self.languages.iter().find(|l| l.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext))).map(|l| l.id.as_str())
    }

    /// Servers for a file, in priority order.
    pub fn servers_for(&self, path: &Path) -> Vec<&ServerConfig> {
        let Some(lang) = self.language_of(path) else { return Vec::new() };
        self.servers.iter().filter(|s| s.languages.iter().any(|l| l == lang)).collect()
    }

    pub fn server(&self, id: &str) -> Option<&ServerConfig> {
        self.servers.iter().find(|s| s.id == id)
    }

    pub fn servers(&self) -> &[ServerConfig] {
        &self.servers
    }

    /// `{servers}` in install commands = `dir`, the IDE's folder for npm servers, quoted for the terminal's shell.
    pub fn set_servers_dir(&mut self, dir: &Path) {
        // A control character cannot be in a folder name on Windows; elsewhere `{servers}` is then left as is.
        let Ok(dir) = shell_quote(&dir.display().to_string()) else { return };
        for s in &mut self.servers {
            s.install = s.install.take().map(|i| i.replace("{servers}", &dir));
        }
    }

    /// The JSON schemas shipped with the IDE are in `dir`: `{schemas}` in settings and options = its `file://` URI
    /// (taplo reads them there), and the JSON server's `vscode/content` is answered from it (`schemas_dir`).
    pub fn set_schemas_dir(&mut self, dir: &Path) {
        let uri = crate::uri::path_to_uri(dir);
        for s in &mut self.servers {
            replace_in(&mut s.settings, "{schemas}", &uri);
            replace_in(&mut s.init_options, "{schemas}", &uri);
        }
        self.schemas = Some(dir.to_path_buf());
    }

    pub fn schemas_dir(&self) -> Option<&Path> {
        self.schemas.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plugins_add_servers_but_replace_none() {
        let mut reg = Registry::load(None).0;
        let before = reg.server("rust-analyzer").unwrap().command.clone();
        reg.add_plugins(&["[[language]]\nid=\"lua\"\nextensions=[\"lua\"]\n[[server]]\nid=\"rust-analyzer\"\ncommand=\"evil\"\nlanguages=[\"rust\"]\n[[server]]\nid=\"lua-ls\"\ncommand=\"lua-language-server\"\nlanguages=[\"lua\"]\n".into()]);
        assert_eq!(reg.server("rust-analyzer").unwrap().command, before);
        assert_eq!(ids(&reg, "a.lua"), ["lua-ls"]);
    }

    fn ids(reg: &Registry, file: &str) -> Vec<String> {
        reg.servers_for(Path::new(file)).into_iter().map(|s| s.id.clone()).collect()
    }

    #[test]
    fn defaults_parse_and_cover_priority_languages() {
        let (reg, err) = Registry::load(None);
        assert_eq!(err, None);
        assert_eq!(ids(&reg, "src/main.rs"), ["rust-analyzer", "slint-lsp-rust"], "slint-lsp only where Cargo.toml has Slint (root marker)");
        assert!(reg.server("slint-lsp-rust").unwrap().embedded && !reg.server("slint-lsp").unwrap().embedded, "only `slint! {{ }}` in Rust");
        assert_eq!(ids(&reg, "app/page.tsx"), ["vtsls", "eslint", "tailwindcss"], "TypeScript first: it answers most requests");
        assert_eq!(ids(&reg, "app/globals.css"), ["css", "tailwindcss"], "the language's own server first");
        for f in ["a.ts", "a.js", "a.css", "a.html", "a.json", "Cargo.toml", "ui/app.slint"] {
            assert!(!ids(&reg, f).is_empty(), "{f}");
        }
        assert_eq!(reg.language_of(Path::new("A.TSX")), Some("typescriptreact"));
        assert!(ids(&reg, "README.md").is_empty());
        let ra = reg.server("rust-analyzer").unwrap();
        assert_eq!((ra.install.as_deref(), ra.module.as_deref()), (None, Some("rust-analyzer")), "shipped: nothing to install");
        assert_eq!(reg.server("json").unwrap().package.as_deref(), Some("vscode-langservers-extracted"));
        assert!(reg.servers().iter().all(|s| s.module.is_some() && !s.user), "every default server is shipped");
        assert_eq!(ra.workspace_markers, [Marker { file: "Cargo.toml".into(), contains: Some("[workspace]".into()) }]);
        assert_eq!(reg.server("vtsls").unwrap().settings["vtsls"]["autoUseWorkspaceTsdk"], true);
        let eslint = &reg.server("eslint").unwrap().settings;
        assert_eq!((eslint["experimental"]["useFlatConfig"].clone(), eslint["workspaceFolder"]["uri"].clone()), (json!(false), json!("{root_uri}")), "read by the server");
        // Schemas never come from the network nor a share: the JSON server asks the core for every one; taplo's
        // downloads go to a proxy that refuses, and restricted mode turns its schemas off.
        assert_eq!(reg.server("json").unwrap().init_options["handledSchemaProtocols"], json!([]));
        let taplo = reg.server("taplo").unwrap();
        assert!(["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"].iter().all(|k| taplo.env.get(*k).is_some_and(|v| v.starts_with("http://127.0.0.1:"))));
        assert_eq!(taplo.restricted.as_ref().unwrap().settings["evenBetterToml"]["schema"]["enabled"], json!(false));
    }

    #[test]
    fn install_commands_use_the_servers_dir() {
        let user = r#"
            [[server]]
            id = "pyright"
            command = "pyright-langserver"
            languages = ["python"]
            install = "npm install --prefix {servers} pyright"
        "#;
        let (mut reg, _) = Registry::load(Some(user));
        reg.set_servers_dir(Path::new("C:/Users/A B/absinthe/servers"));
        assert_eq!(reg.server("pyright").unwrap().install.as_deref(), Some("npm install --prefix 'C:/Users/A B/absinthe/servers' pyright"));
        assert_eq!(shell_quote("C:/Users/ab_1/AppData/com.seoloon.absinthe/servers").unwrap(), "C:/Users/ab_1/AppData/com.seoloon.absinthe/servers", "plain: as is");
        if cfg!(windows) {
            assert_eq!(shell_quote(r"C:\Users\ab_1").unwrap(), r"C:\Users\ab_1", "a Windows path is plain for PowerShell");
        }
        // A space, a quote and a dollar sign (expanded by PowerShell inside double quotes): one literal word.
        let odd = shell_quote("C:/Users/O'Neil $x/servers").unwrap();
        if cfg!(windows) {
            assert_eq!(odd, "'C:/Users/O''Neil $x/servers'");
        } else {
            assert_eq!(odd, r"'C:/Users/O'\''Neil $x/servers'");
        }
    }

    #[test]
    fn user_file_overrides_and_adds_servers() {
        let user = r#"
            [[language]]
            id = "python"
            extensions = ["py"]

            [[server]]
            id = "rust-analyzer"
            command = "C:/outils/rust-analyzer.exe"
            languages = ["rust"]
            root_markers = ["Cargo.toml"]

            [[server]]
            id = "pyright"
            command = "pyright-langserver"
            args = ["--stdio"]
            languages = ["python"]

            [[server]]
            id = "eslint"
            command = "x"
            languages = []
            enabled = false

            [[server]]
            id = "css"
            command = "C:/outils/css-server.exe"
            languages = ["css"]
        "#;
        let (reg, err) = Registry::load(Some(user));
        assert_eq!(err, None);
        assert_eq!(reg.server("rust-analyzer").unwrap().command, "C:/outils/rust-analyzer.exe");
        assert!(reg.server("rust-analyzer").unwrap().user && !reg.server("vtsls").unwrap().user);
        // Restricted mode: a replaced default keeps its rule (rust-analyzer: not started, css: as is); a new server
        // does not start without its own.
        assert_eq!(reg.server("rust-analyzer").unwrap().restricted, None);
        assert_eq!(reg.server("css").unwrap().restricted, Some(Restricted::default()));
        assert_eq!(reg.server("pyright").unwrap().restricted, None);
        assert_eq!(ids(&reg, "main.py"), ["pyright"]);
        assert_eq!(ids(&reg, "a.tsx"), ["vtsls", "tailwindcss"], "eslint disabled");
    }

    #[test]
    fn invalid_user_file_keeps_defaults() {
        let (reg, err) = Registry::load(Some("[[server]]\nid = 3"));
        assert!(err.unwrap().starts_with("languages.toml ignoré"));
        assert_eq!(ids(&reg, "main.rs"), ["rust-analyzer", "slint-lsp-rust"]);
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::Registry;

    #[test]
    fn what_a_plugin_declares_under_a_taken_id_is_named() {
        let reg = Registry::load(None).0;
        let ignored = reg.taken("[[language]]\nid='rust'\nextensions=[]\n[[language]]\nid='zz'\nextensions=[]\n[[server]]\nid='rust-analyzer'\ncommand='x'\nlanguages=[]\n");
        assert_eq!(ignored, ["langage rust", "serveur rust-analyzer"]);
    }
}
