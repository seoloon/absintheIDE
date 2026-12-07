//! The declarative contributions of the active plugins, merged. The IDE's own entries always win over these
//! (checked where they are used); between plugins, the first one keeps what both claim.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::manifest::{CommandDecl, Manifest, Menu, PanelDecl};

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    pub themes: Vec<Theme>,
    pub keybindings: Vec<Owned<crate::manifest::Keybinding>>,
    pub commands: Vec<Owned<CommandDecl>>,
    pub menus: Vec<Owned<Menu>>,
    pub panels: Vec<Owned<PanelDecl>>,
    pub snippets: Vec<Snippets>,
    /// `languages.toml` texts, one per plugin, in merge order.
    pub languages: Vec<Owned<String>>,
    pub problems: Vec<Problem>,
}

#[derive(Serialize, Debug)]
pub struct Owned<T> {
    pub plugin: String,
    pub item: T,
}

#[derive(Serialize, Debug)]
pub struct Theme {
    /// `<plugin>/<theme>`.
    pub id: String,
    pub label: String,
    pub kind: String,
    pub tokens: BTreeMap<String, String>,
}

#[derive(Serialize, Debug)]
pub struct Snippets {
    pub plugin: String,
    pub language: String,
    pub json: serde_json::Value,
}

#[derive(Serialize, Debug)]
pub struct Problem {
    pub plugin: String,
    pub message: String,
}

static COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(#([0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})|(rgb|rgba|hsl|hsla|oklch)\([0-9.,%/ +-]*(deg)?[0-9.,%/ +-]*\))$").expect("valid pattern")
});
static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^--[a-z0-9-]+$").expect("valid pattern"));

/// CSS variables to colors, nothing else: no other CSS value reaches the page.
pub fn validate_theme(tokens: &serde_json::Value) -> Result<BTreeMap<String, String>, String> {
    let map = tokens.as_object().ok_or("un objet « variable : couleur » est attendu")?;
    map.iter()
        .map(|(k, v)| {
            let v = v.as_str().unwrap_or_default();
            if TOKEN.is_match(k) && COLOR.is_match(v) { Ok((k.clone(), v.to_string())) } else { Err(format!("{k} : « {v} » n'est pas une couleur")) }
        })
        .collect()
}

/// A file of the plugin, read only if it really is inside its folder (a link pointing out is refused).
fn read(dir: &Path, file: &str) -> Result<String, String> {
    let real = dir.join(file).canonicalize().map_err(|e| format!("{file} : {e}"))?;
    if !real.starts_with(dir.canonicalize().map_err(|e| e.to_string())?) {
        return Err(format!("{file} sort du dossier du plugin"));
    }
    std::fs::read_to_string(real).map_err(|e| format!("{file} : {e}"))
}

pub fn merge(active: &[(&Manifest, &Path)]) -> Merged {
    let mut out = Merged::default();
    let (mut keys, mut languages) = (BTreeMap::<String, String>::new(), BTreeSet::<String>::new());
    for (m, dir) in active {
        let mut problem = |message: String| out.problems.push(Problem { plugin: m.id.clone(), message });
        let c = &m.contributes;
        for t in &c.themes {
            match read(dir, &t.tokens).and_then(|text| validate_theme(&serde_json::from_str(&text).map_err(|e| e.to_string())?)) {
                Ok(tokens) => out.themes.push(Theme { id: format!("{}/{}", m.id, t.id), label: t.label.clone(), kind: t.kind.clone(), tokens }),
                Err(e) => problem(format!("thème {} : {e}", t.id)),
            }
        }
        for s in &c.snippets {
            match read(dir, &s.path).and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string())) {
                Ok(json) => out.snippets.push(Snippets { plugin: m.id.clone(), language: s.language.clone(), json }),
                Err(e) => problem(format!("extraits {} : {e}", s.path)),
            }
        }
        if let Some(file) = &c.languages {
            match read(dir, file).and_then(|text| check_languages(m, &text, &mut languages).map(|warnings| (text, warnings))) {
                Ok((text, warnings)) => {
                    warnings.into_iter().for_each(&mut problem);
                    out.languages.push(Owned { plugin: m.id.clone(), item: text });
                }
                Err(e) => problem(e),
            }
        }
        for k in &c.keybindings {
            match keys.get(&k.key.to_lowercase()) {
                Some(other) => problem(format!("raccourci {} déjà pris par {other}", k.key)),
                None => {
                    keys.insert(k.key.to_lowercase(), m.id.clone());
                    out.keybindings.push(Owned { plugin: m.id.clone(), item: k.clone() });
                }
            }
        }
        out.commands.extend(c.commands.iter().map(|x| Owned { plugin: m.id.clone(), item: x.clone() }));
        out.menus.extend(c.menus.iter().map(|x| Owned { plugin: m.id.clone(), item: x.clone() }));
        out.panels.extend(c.panels.iter().map(|x| Owned { plugin: m.id.clone(), item: x.clone() }));
    }
    out
}

/// A declared server is a program that runs: its command must be asked for. Returns the conflicts (not fatal).
fn check_languages(m: &Manifest, text: &str, seen: &mut BTreeSet<String>) -> Result<Vec<String>, String> {
    let doc: toml::Table = toml::from_str(text).map_err(|e| format!("languages.toml : {}", e.message()))?;
    let entries = |key: &str| doc.get(key).and_then(toml::Value::as_array).cloned().unwrap_or_default();
    for server in entries("server") {
        let command = server.get("command").and_then(toml::Value::as_str).unwrap_or_default();
        // `module` and `package` would run the IDE's own shipped programs: not for plugins.
        if !m.permissions.process.iter().any(|p| p == command) || server.get("module").is_some() || server.get("package").is_some() {
            return Err(format!("serveur refusé : « {command} » n'est pas dans permissions.process"));
        }
    }
    let ids = entries("language").into_iter().filter_map(|l| l.get("id")?.as_str().map(str::to_string));
    Ok(ids.filter(|id| !seen.insert(id.clone())).map(|id| format!("langage {id} déjà fourni par un autre plugin")).collect())
}
