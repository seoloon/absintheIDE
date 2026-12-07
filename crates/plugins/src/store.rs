//! Installed plugins: `<data>/plugins/<id>/<version>/`, `<id>/data/` (the plugin's own storage) and `state.json`.
//! A package is untrusted input: extracted defensively, and nothing is installed without its permissions accepted.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::manifest::{MANIFEST, Manifest, Permissions, is_inside, parse};

#[derive(Clone, Copy)]
pub struct Limits {
    pub files: usize,
    pub bytes: u64,
}

pub const LIMITS: Limits = Limits { files: 20_000, bytes: 500 * 1024 * 1024 };

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct State {
    version: String,
    previous: Option<String>,
    disabled: bool,
    granted: BTreeSet<String>,
    /// A development folder, used where it is.
    folder: Option<PathBuf>,
}

pub struct Installed {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub enabled: bool,
    pub dev: bool,
    pub can_roll_back: bool,
    granted: BTreeSet<String>,
}

impl Installed {
    /// The manifest with only the granted permissions: what its contributions are checked against.
    pub fn effective(&self) -> Manifest {
        Manifest { permissions: self.granted(), ..self.manifest.clone() }
    }

    /// What the plugin may do now: asked for by this version and accepted by the user.
    pub fn granted(&self) -> Permissions {
        self.manifest.permissions.only(&self.granted)
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// What the user must accept before it is installed.
    pub new_permissions: Vec<String>,
}

fn load(dir: &Path) -> Result<Manifest, String> {
    parse(&std::fs::read_to_string(dir.join(MANIFEST)).map_err(|e| format!("{} : {e}", dir.join(MANIFEST).display()))?)
}

/// Extracts a `.absplugin` into `dest` (which must not exist yet).
pub fn extract(package: &Path, dest: &Path, limits: Limits) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("paquet refusé : {e}");
    let mut zip = zip::ZipArchive::new(std::fs::File::open(package).map_err(|e| err(&e))?).map_err(|e| err(&e))?;
    if zip.len() > limits.files {
        return Err(err(&"trop de fichiers"));
    }
    let mut left = limits.bytes;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| err(&e))?;
        let name = entry.name().map_err(|e| err(&e))?.into_owned();
        let folder = entry.is_dir();
        let name = name.trim_end_matches('/');
        if !is_inside(name) || entry.is_symlink() {
            return Err(err(&format!("entrée interdite « {name} »")));
        }
        let path = dest.join(name);
        std::fs::create_dir_all(if folder { &path } else { path.parent().expect("inside dest") }).map_err(|e| err(&e))?;
        if folder {
            continue;
        }
        // Counted while reading: the sizes a zip declares can lie.
        let mut out = std::fs::File::create(&path).map_err(|e| err(&e))?;
        let copied = io::copy(&mut (&mut entry).take(left + 1), &mut out).map_err(|e| err(&e))?;
        left = left.checked_sub(copied).ok_or_else(|| err(&"trop volumineux une fois décompressé"))?;
    }
    Ok(())
}

/// Builds a `.absplugin` from a plugin folder (its manifest checked first).
pub fn pack(dir: &Path, dest: &Path) -> Result<(), String> {
    load(dir)?;
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(dest).map_err(|e| err(&e))?);
    let mut todo = vec![dir.to_path_buf()];
    while let Some(folder) = todo.pop() {
        for entry in std::fs::read_dir(&folder).map_err(|e| err(&e))? {
            let entry = entry.map_err(|e| err(&e))?;
            let (path, kind) = (entry.path(), entry.file_type().map_err(|e| err(&e))?);
            let name = path.strip_prefix(dir).expect("under dir").to_string_lossy().replace('\\', "/");
            if kind.is_dir() && !["target", ".git", "node_modules"].contains(&name.as_str()) {
                todo.push(path);
            } else if kind.is_file() && path != dest {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).map_err(|e| err(&e))?;
                zip.write_all(&std::fs::read(&path).map_err(|e| err(&e))?).map_err(|e| err(&e))?;
            }
        }
    }
    zip.finish().map_err(|e| err(&e))?;
    Ok(())
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Store { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn states(&self) -> BTreeMap<String, State> {
        std::fs::read(self.root.join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save(&self, states: &BTreeMap<String, State>) -> Result<(), String> {
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        let tmp = self.root.join("state.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(states).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(tmp, self.root.join("state.json")).map_err(|e| e.to_string())
    }

    fn change(&self, id: &str, f: impl FnOnce(&mut State) -> Result<(), String>) -> Result<(), String> {
        let mut states = self.states();
        f(states.get_mut(id).ok_or_else(|| format!("plugin non installé : {id}"))?)?;
        self.save(&states)
    }

    /// Installed plugins whose manifest still reads, by id.
    pub fn list(&self) -> Vec<Installed> {
        self.states()
            .into_iter()
            .filter_map(|(id, s)| {
                let dir = s.folder.clone().unwrap_or_else(|| self.root.join(&id).join(&s.version));
                let manifest = load(&dir).ok().filter(|m| m.id == id)?;
                Some(Installed { manifest, dir, enabled: !s.disabled, dev: s.folder.is_some(), can_roll_back: s.previous.is_some(), granted: s.granted })
            })
            .collect()
    }

    /// Reads what installing `source` (a `.absplugin` or a folder) would do.
    pub fn plan(&self, source: &Path) -> Result<Plan, String> {
        let m = if source.is_dir() {
            load(source)?
        } else {
            let staging = self.staging(source)?;
            let m = load(&staging);
            let _ = std::fs::remove_dir_all(staging);
            m?
        };
        let granted = self.states().get(&m.id).map(|s| s.granted.clone()).unwrap_or_default();
        let new_permissions = m.permissions.list().into_iter().filter(|p| !granted.contains(p)).collect();
        Ok(Plan { id: m.id, name: m.name, version: m.version.to_string(), publisher: m.publisher, new_permissions })
    }

    fn staging(&self, package: &Path) -> Result<PathBuf, String> {
        let staging = self.root.join(".staging");
        let _ = std::fs::remove_dir_all(&staging);
        extract(package, &staging, LIMITS).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&staging);
        })?;
        Ok(staging)
    }

    /// Installs or updates. `accepted` must cover every permission not granted before: all or nothing.
    pub fn install(&self, source: &Path, accepted: &[String]) -> Result<(), String> {
        let plan = self.plan(source)?;
        if let Some(missing) = plan.new_permissions.iter().find(|p| !accepted.contains(p)) {
            return Err(format!("permission non acceptée : {missing}"));
        }
        let mut states = self.states();
        let mut state = states.get(&plan.id).cloned().unwrap_or_default();
        state.granted.extend(plan.new_permissions.clone());
        if source.is_dir() {
            state.folder = Some(source.to_path_buf());
            state.previous = None;
        } else {
            let staging = self.staging(source)?;
            // The manifest that was accepted is the one installed.
            let m = load(&staging)?;
            if m.version.to_string() != plan.version || m.id != plan.id || m.permissions.list().iter().any(|p| !state.granted.contains(p) && plan.new_permissions.contains(p)) {
                return Err("le paquet a changé pendant l'installation".into());
            }
            let dest = self.root.join(&plan.id).join(&plan.version);
            std::fs::create_dir_all(dest.parent().expect("under root")).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir_all(&dest);
            std::fs::rename(&staging, &dest).map_err(|e| e.to_string())?;
            if state.folder.is_none() && !state.version.is_empty() && state.version != plan.version {
                // Only one previous version is kept.
                if let Some(older) = state.previous.take().filter(|v| *v != plan.version) {
                    let _ = std::fs::remove_dir_all(self.root.join(&plan.id).join(older));
                }
                state.previous = Some(state.version.clone());
            }
            state.folder = None;
        }
        state.version = plan.version;
        states.insert(plan.id, state);
        self.save(&states)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        self.change(id, |s| {
            s.disabled = !enabled;
            Ok(())
        })
    }

    pub fn revoke(&self, id: &str, permission: &str) -> Result<(), String> {
        self.change(id, |s| {
            s.granted.remove(permission);
            Ok(())
        })
    }

    pub fn rollback(&self, id: &str) -> Result<(), String> {
        self.change(id, |s| {
            let previous = s.previous.take().ok_or("pas de version précédente")?;
            s.version = previous;
            Ok(())
        })
    }

    /// Removes the plugin's files (never a development folder); `data` also removes what it stored.
    pub fn uninstall(&self, id: &str, data: bool) -> Result<(), String> {
        let mut states = self.states();
        states.remove(id).ok_or_else(|| format!("plugin non installé : {id}"))?;
        self.save(&states)?;
        let dir = self.root.join(id);
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if data || entry.file_name() != "data" {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let _ = std::fs::remove_dir(dir);
        Ok(())
    }
}
