//! Installed plugins: `<data>/plugins/<id>/<version>/`, `<id>/data/` (the plugin's own storage) and `state.json`.
//! A package is untrusted input: extracted defensively, and nothing is installed without its permissions accepted.

use absinthe_i18n::tr;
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
    /// Asked for and declined: not asked again by an update.
    refused: BTreeSet<String>,
    /// A development folder, used where it is.
    folder: Option<PathBuf>,
    /// Where it came from: an index's URL, `git:<url>`; none for a file or a folder.
    origin: Option<String>,
    /// `origin` of `previous`: a rollback brings it back with the version.
    previous_origin: Option<String>,
    revoked: Option<String>,
    /// Projects it is off for.
    disabled_in: BTreeSet<String>,
    /// Programs the user picked for it: it may start them.
    programs: BTreeSet<String>,
    /// The values the user gave its settings (`Manifest::setting_value`).
    settings: BTreeMap<String, String>,
}

pub struct Installed {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub enabled: bool,
    pub dev: bool,
    pub can_roll_back: bool,
    pub origin: Option<String>,
    pub revoked: Option<String>,
    pub disabled_in: BTreeSet<String>,
    /// Programs the user picked for it (`pick-program`): it may start them.
    pub programs: BTreeSet<String>,
    /// Read through `Manifest::setting_value`.
    pub settings: BTreeMap<String, String>,
    granted: BTreeSet<String>,
}

impl Installed {
    pub fn enabled_for(&self, project: Option<&str>) -> bool {
        self.enabled && self.revoked.is_none() && project.is_none_or(|p| !self.disabled_in.contains(p))
    }

    /// The manifest with only the granted permissions: what its contributions are checked against.
    pub fn effective(&self) -> Manifest {
        Manifest { permissions: self.granted(), ..self.manifest.clone() }
    }

    /// What the plugin may do now: asked for by this version and accepted by the user.
    pub fn granted(&self) -> Permissions {
        self.manifest.permissions.only(&self.granted)
    }

    /// Asked for by this version and not granted, as `Permissions::list` writes them.
    pub fn refused(&self) -> Vec<String> {
        self.manifest.permissions.list().into_iter().filter(|p| !self.granted.contains(p)).collect()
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
    let err = |e: &dyn std::fmt::Display| tr!("rs.plugins.store.package_refused", e = e);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(package).map_err(|e| err(&e))?).map_err(|e| err(&e))?;
    if zip.len() > limits.files {
        return Err(err(&tr!("rs.plugins.store.too_many_files")));
    }
    let mut left = limits.bytes;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| err(&e))?;
        let name = entry.name().map_err(|e| err(&e))?.into_owned();
        let folder = entry.is_dir();
        let name = name.trim_end_matches('/');
        if !is_inside(name) || entry.is_symlink() {
            return Err(err(&tr!("rs.plugins.store.forbidden_entry", name = name)));
        }
        let path = dest.join(name);
        std::fs::create_dir_all(if folder { &path } else { path.parent().expect("inside dest") }).map_err(|e| err(&e))?;
        if folder {
            continue;
        }
        // Counted while reading: the sizes a zip declares can lie.
        let mut out = std::fs::File::create(&path).map_err(|e| err(&e))?;
        let copied = io::copy(&mut (&mut entry).take(left + 1), &mut out).map_err(|e| err(&e))?;
        left = left.checked_sub(copied).ok_or_else(|| err(&tr!("rs.plugins.store.too_large_once_unpacked")))?;

        // A program of an archive stays one (zips made on macOS or Linux say so).
        #[cfg(unix)]
        if entry.unix_mode().is_some_and(|mode| mode & 0o111 != 0) {
            use std::os::unix::fs::PermissionsExt as _;
            out.set_permissions(std::fs::Permissions::from_mode(0o755)).map_err(|e| err(&e))?;
        }
    }
    Ok(())
}

/// Builds a `.absplugin` from a plugin folder (its manifest checked first).
pub fn pack(dir: &Path, dest: &Path) -> Result<(), String> {
    crate::media::check(dir, &load(dir)?)?;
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

/// One change of `state.json` at a time (windows and the update check change it too).
fn writing() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Store { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Their tools, beside the IDE's servers (`<data>/servers/plugins`).
    pub fn tools(&self) -> crate::tools::Tools {
        crate::tools::Tools::new(self.root.with_file_name("servers").join("plugins"))
    }

    fn states(&self) -> BTreeMap<String, State> {
        let file = self.root.join("state.json");
        let Ok(bytes) = std::fs::read(&file) else { return BTreeMap::new() };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            // Kept before the next save replaces it.
            let _ = std::fs::copy(&file, self.root.join("state.json.bak"));
            BTreeMap::new()
        })
    }

    fn save(&self, states: &BTreeMap<String, State>) -> Result<(), String> {
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        let tmp = self.root.join("state.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(states).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(tmp, self.root.join("state.json")).map_err(|e| e.to_string())
    }

    fn change(&self, id: &str, f: impl FnOnce(&mut State) -> Result<(), String>) -> Result<(), String> {
        let _writing = writing();
        let mut states = self.states();
        f(states.get_mut(id).ok_or_else(|| tr!("rs.plugins.store.plugin_not_installed", id = id))?)?;
        self.save(&states)
    }

    /// Installed plugins whose manifest still reads, by id.
    pub fn list(&self) -> Vec<Installed> {
        self.states()
            .into_iter()
            .filter_map(|(id, s)| {
                let dir = s.folder.clone().unwrap_or_else(|| self.root.join(&id).join(&s.version));
                let manifest = load(&dir).ok().filter(|m| m.id == id)?;
                Some(Installed {
                    manifest,
                    dir,
                    enabled: !s.disabled,
                    dev: s.folder.is_some(),
                    can_roll_back: s.previous.is_some(),
                    origin: s.origin,
                    revoked: s.revoked,
                    disabled_in: s.disabled_in,
                    programs: s.programs,
                    settings: s.settings,
                    granted: s.granted,
                })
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
        let state = self.states().remove(&m.id).unwrap_or_default();
        let new_permissions = m.permissions.list().into_iter().filter(|p| !state.granted.contains(p) && !state.refused.contains(p)).collect();
        Ok(Plan { id: m.id, name: m.name, version: m.version.to_string(), publisher: m.publisher, new_permissions })
    }

    /// A folder of its own for each operation: two windows may install at once.
    fn scratch(&self, kind: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.root.join(format!(".{kind}-{}-{n}", std::process::id()))
    }

    /// The highest `v<version>` tag of a Git repository, packed like a downloaded package (nothing is built).
    pub fn download_git(&self, url: &str) -> Result<PathBuf, String> {
        if !(url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with("git@") || Path::new(url).is_dir()) {
            return Err(tr!("rs.plugins.store.git_address_refused_https_ssh").into());
        }
        let git = |args: &[&str]| -> Result<String, String> {
            let mut command = std::process::Command::new("git");
            command.args(["-c", "protocol.ext.allow=never"]).args(args).env("GIT_TERMINAL_PROMPT", "0").stdin(std::process::Stdio::null());
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
            let out = command.output().map_err(|e| format!("git : {e}"))?;
            if !out.status.success() {
                return Err(format!("git : {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let tags = git(&["ls-remote", "--tags", "--refs", "--", url])?;
        let (_, tag) = tags
            .lines()
            .filter_map(|l| {
                let tag = l.rsplit_once("refs/tags/")?.1;
                Some((semver::Version::parse(tag.strip_prefix('v')?).ok()?, tag.to_string()))
            })
            .max()
            .ok_or(tr!("rs.plugins.store.no_v_version_tag_in"))?;
        let checkout = self.scratch("git");
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        let target = checkout.display().to_string();
        let result = git(&["clone", "--quiet", "--depth", "1", "--branch", &tag, "--", url, &target]).and_then(|_| {
            let package = self.download_path();
            pack(&checkout, &package).map(|()| package)
        });
        // Git marks its objects read-only: removal is best effort.
        let _ = std::fs::remove_dir_all(&checkout);
        result
    }

    /// A package being downloaded: its own file, so two windows never swap packages.
    pub fn download_path(&self) -> PathBuf {
        let mut path = self.scratch("download").into_os_string();
        path.push(".absplugin");
        path.into()
    }

    pub fn set_origin(&self, id: &str, origin: Option<String>) -> Result<(), String> {
        self.change(id, |s| {
            s.origin = origin;
            Ok(())
        })
    }

    pub fn set_revoked(&self, id: &str, reason: Option<String>) -> Result<(), String> {
        self.change(id, |s| {
            s.revoked = reason;
            Ok(())
        })
    }

    pub fn set_enabled_in(&self, id: &str, project: &str, enabled: bool) -> Result<(), String> {
        self.change(id, |s| {
            if enabled {
                s.disabled_in.remove(project);
            } else {
                s.disabled_in.insert(project.into());
            }
            Ok(())
        })
    }

    fn staging(&self, package: &Path) -> Result<PathBuf, String> {
        let staging = self.scratch("staging");
        extract(package, &staging, LIMITS).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&staging);
        })?;
        Ok(staging)
    }

    /// Installs or updates. Of the permissions never seen before, those in `accepted` are granted, the others refused.
    /// `shown` is what the user was asked about: a package asking for anything else is refused.
    pub fn install(&self, source: &Path, shown: &[String], accepted: &[String]) -> Result<(), String> {
        let _writing = writing();
        let plan = self.plan(source)?;
        if plan.new_permissions.iter().any(|p| !shown.contains(p)) {
            return Err(tr!("rs.plugins.store.the_package_changed_during_installation").into());
        }
        let mut states = self.states();
        let mut state = states.get(&plan.id).cloned().unwrap_or_default();
        let (granted, refused): (Vec<String>, Vec<String>) = plan.new_permissions.iter().cloned().partition(|p| accepted.contains(p));
        state.granted.extend(granted);
        state.refused.extend(refused);
        // The origin is the replaced package's: the caller says where this one is from (`set_origin`).
        let replaced = state.origin.take();
        if source.is_dir() {
            state.folder = Some(source.to_path_buf());
            state.previous = None;
        } else {
            let staging = self.staging(source)?;
            // The manifest that was accepted is the one installed.
            let m = load(&staging)?;
            if m.version.to_string() != plan.version || m.id != plan.id || m.permissions.list().iter().any(|p| !state.granted.contains(p) && !state.refused.contains(p)) {
                return Err(tr!("rs.plugins.store.the_package_changed_during_installation").into());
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
                state.previous_origin = replaced;
            }
            state.folder = None;
        }
        state.version = plan.version;
        state.revoked = None;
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
            s.refused.insert(permission.to_string());
            Ok(())
        })
    }

    /// The user picked `path` for it: it may start it from now on.
    pub fn add_program(&self, id: &str, path: &str) -> Result<(), String> {
        self.change(id, |s| {
            s.programs.insert(path.to_string());
            Ok(())
        })
    }

    pub fn remove_program(&self, id: &str, path: &str) -> Result<(), String> {
        self.change(id, |s| {
            s.programs.remove(path);
            Ok(())
        })
    }

    pub fn set_setting(&self, id: &str, key: &str, value: String) -> Result<(), String> {
        self.change(id, |s| {
            s.settings.insert(key.to_string(), value);
            Ok(())
        })
    }

    /// Grants later what the installed version asks for.
    pub fn grant(&self, id: &str, permission: &str) -> Result<(), String> {
        let asked = self.list().into_iter().find(|i| i.manifest.id == id).is_some_and(|i| i.manifest.permissions.list().iter().any(|p| p == permission));
        if !asked {
            return Err(tr!("rs.plugins.store.permission_not_asked", missing = permission));
        }
        self.change(id, |s| {
            s.refused.remove(permission);
            s.granted.insert(permission.to_string());
            Ok(())
        })
    }

    pub fn rollback(&self, id: &str) -> Result<(), String> {
        self.change(id, |s| {
            let previous = s.previous.take().ok_or(tr!("rs.plugins.store.no_previous_version"))?;
            s.version = previous;
            s.origin = s.previous_origin.take();
            s.revoked = None;
            Ok(())
        })
    }

    /// Removes the plugin's files (never a development folder); `data` also removes what it stored.
    pub fn uninstall(&self, id: &str, data: bool) -> Result<(), String> {
        let _writing = writing();
        let mut states = self.states();
        states.remove(id).ok_or_else(|| tr!("rs.plugins.store.plugin_not_installed", id = id))?;
        self.save(&states)?;
        let dir = self.root.join(id);
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if data || entry.file_name() != "data" {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let _ = std::fs::remove_dir(dir);
        let _ = std::fs::remove_dir_all(self.tools().of(id));
        Ok(())
    }
}
