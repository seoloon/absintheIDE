//! `absinthe-plugin.toml`.

use std::collections::BTreeMap;
use std::path::{Component, Path};

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

pub const MANIFEST: &str = "absinthe-plugin.toml";
/// The version of the plugin API (`absinthe:plugin`), independent from the IDE's.
pub const API_VERSION: Version = Version::new(1, 0, 0);

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub publisher: String,
    #[serde(default)]
    pub description: String,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub api: VersionReq,
    /// `plugin.wasm`, for plugins with logic.
    pub wasm: Option<String>,
    /// Which files' events the code wants: `startup` (all), `language:<id>`, `file:*.<ext>`. Commands and panels
    /// always load it on demand.
    #[serde(default)]
    pub activation: Vec<String>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, VersionReq>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub contributes: Contributes,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Permissions {
    /// Program names (looked up on the `PATH`, never paths).
    pub process: Vec<String>,
    /// Exact HTTPS host names.
    pub network: Vec<String>,
    /// `project:read`, `project:write`.
    pub fs: Vec<String>,
    /// `read`: the text of open documents; `write`: changing them in the editor.
    pub documents: Vec<String>,
    pub secrets: bool,
}

impl Permissions {
    /// Each permission on its own, as shown to the user and compared across versions.
    pub fn list(&self) -> Vec<String> {
        let named = [("process", &self.process), ("network", &self.network), ("fs", &self.fs), ("documents", &self.documents)];
        let mut all: Vec<String> = named.iter().flat_map(|(kind, v)| v.iter().map(move |x| format!("{kind}:{x}"))).collect();
        if self.secrets {
            all.push("secrets".into());
        }
        all
    }

    /// Only what is also in `granted` (as `list` writes it).
    pub fn only(&self, granted: &std::collections::BTreeSet<String>) -> Permissions {
        let keep = |kind: &str, v: &[String]| v.iter().filter(|x| granted.contains(&format!("{kind}:{x}"))).cloned().collect();
        Permissions {
            process: keep("process", &self.process),
            network: keep("network", &self.network),
            fs: keep("fs", &self.fs),
            documents: keep("documents", &self.documents),
            secrets: self.secrets && granted.contains("secrets"),
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Contributes {
    /// A file in the `languages.toml` format.
    pub languages: Option<String>,
    pub themes: Vec<ThemeDecl>,
    pub commands: Vec<CommandDecl>,
    pub keybindings: Vec<Keybinding>,
    pub menus: Vec<Menu>,
    pub snippets: Vec<SnippetDecl>,
    pub panels: Vec<PanelDecl>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Keybinding {
    pub command: String,
    pub key: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    /// `editor`, `editor-tab`, `explorer` or `problems`.
    #[serde(rename = "where")]
    pub place: String,
    pub command: String,
    /// `language:<id>`.
    pub when: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SnippetDecl {
    pub language: String,
    /// A file in VS Code's snippet format.
    pub path: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PanelDecl {
    pub id: String,
    pub title: String,
    /// The HTML page, inside the plugin.
    pub entry: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ThemeDecl {
    pub id: String,
    pub label: String,
    /// `dark` or `light`.
    pub kind: String,
    pub tokens: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CommandDecl {
    pub id: String,
    pub title: String,
    /// Run in a visible terminal: the program, then its arguments.
    pub terminal: Option<Vec<String>>,
    /// Handled by the plugin's WebAssembly.
    #[serde(default)]
    pub wasm: bool,
}

impl Manifest {
    /// Whether an event about `file` (of `language`) is for this plugin's code.
    pub fn wants_event(&self, language: Option<&str>, file: &str) -> bool {
        self.wasm.is_some()
            && self.activation.iter().any(|a| match a.split_once(':') {
                Some(("language", id)) => language == Some(id),
                Some(("file", pattern)) => pattern.strip_prefix('*').map_or(file == pattern, |end| file.ends_with(end)),
                _ => a == "startup",
            })
    }
}

/// `[a-z0-9-]`, not empty: safe as a folder name, a URL host label and a keychain service part.
pub fn is_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `publisher.name`.
pub fn is_id(s: &str) -> bool {
    s.split_once('.').is_some_and(|(a, b)| is_name(a) && is_name(b))
}

/// A path that stays inside the plugin's folder, on every system (`\`, drive letters and NTFS streams refused).
pub fn is_inside(path: &str) -> bool {
    !path.is_empty() && !path.contains(['\\', ':', '\0']) && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

pub fn parse(text: &str) -> Result<Manifest, String> {
    let m: Manifest = toml::from_str(text).map_err(|e| format!("{MANIFEST} : {e}"))?;
    validate(&m).map_err(|e| format!("{MANIFEST} : {e}"))?;
    Ok(m)
}

fn validate(m: &Manifest) -> Result<(), String> {
    let c = &m.contributes;
    if !is_id(&m.id) {
        return Err(format!("identifiant invalide « {} » (éditeur.nom en [a-z0-9-])", m.id));
    }
    let files = m.wasm.iter().chain(c.languages.iter()).chain(c.themes.iter().map(|t| &t.tokens)).chain(c.snippets.iter().map(|s| &s.path)).chain(c.panels.iter().map(|p| &p.entry));
    if let Some(bad) = files.into_iter().find(|f| !is_inside(f)) {
        return Err(format!("chemin hors du plugin : {bad}"));
    }
    if let Some(bad) = m.permissions.process.iter().find(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))) {
        return Err(format!("programme à nommer sans chemin : {bad}"));
    }
    if let Some(bad) = m.permissions.network.iter().find(|h| h.is_empty() || !h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')) {
        return Err(format!("hôte invalide : {bad}"));
    }
    if let Some(bad) = m.permissions.fs.iter().find(|a| !["project:read", "project:write"].contains(&a.as_str())) {
        return Err(format!("permission de fichiers inconnue : {bad}"));
    }
    if let Some(bad) = m.permissions.documents.iter().find(|a| !["read", "write"].contains(&a.as_str())) {
        return Err(format!("permission de documents inconnue : {bad}"));
    }
    let own = format!("{}.", m.id);
    for cmd in &c.commands {
        if !cmd.id.strip_prefix(&own).is_some_and(is_name) {
            return Err(format!("la commande {} doit s'appeler {own}<nom>", cmd.id));
        }
        match &cmd.terminal {
            Some(argv) => {
                if argv.first().is_none_or(|p| !m.permissions.process.contains(p)) {
                    return Err(format!("la commande {} lance un programme absent de permissions.process", cmd.id));
                }
            }
            None if !cmd.wasm => return Err(format!("la commande {} ne fait rien (terminal ou wasm)", cmd.id)),
            None if m.wasm.is_none() => return Err(format!("la commande {} demande wasm, que le plugin n'a pas", cmd.id)),
            None => {}
        }
    }
    let own = |id: &str| c.commands.iter().any(|x| x.id == id);
    if let Some(bad) = c.keybindings.iter().map(|k| &k.command).chain(c.menus.iter().map(|x| &x.command)).find(|id| !own(id)) {
        return Err(format!("commande inconnue de ce plugin : {bad}"));
    }
    if let Some(bad) = c.menus.iter().find(|x| !["editor", "editor-tab", "explorer", "problems"].contains(&x.place.as_str())) {
        return Err(format!("menu inconnu : {}", bad.place));
    }
    if let Some(bad) = c.panels.iter().find(|p| !is_name(&p.id)) {
        return Err(format!("identifiant de panneau invalide : {}", bad.id));
    }
    if let Some(t) = c.themes.iter().find(|t| !is_name(&t.id) || !["dark", "light"].contains(&t.kind.as_str())) {
        return Err(format!("thème invalide : {}", t.id));
    }
    Ok(())
}
