//! The plugins' tools on disk: `<data>/servers/plugins/<plugin>/<tool>/`. A downloaded archive is untrusted input: its
//! hash is checked before anything is read from it, then it is extracted like a package.

use absinthe_i18n::tr;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::manifest::{ToolDecl, platform};
use crate::store::{LIMITS, extract};

pub struct Tools {
    root: PathBuf,
}

impl Tools {
    pub fn new(root: PathBuf) -> Self {
        Tools { root }
    }

    /// Where the tools of `plugin` are installed.
    pub fn of(&self, plugin: &str) -> PathBuf {
        self.root.join(plugin)
    }

    pub fn dir(&self, plugin: &str, tool: &str) -> PathBuf {
        self.of(plugin).join(tool)
    }

    /// The program to start on this machine: installed at the declared version, or shipped in `package`.
    pub fn program(&self, plugin: &str, package: &Path, decl: &ToolDecl) -> Option<PathBuf> {
        let source = decl.platforms.get(platform())?;
        if let Some(path) = &source.path {
            let file = package.join(path);
            // A link of a development folder or a Git checkout may point outside.
            if !file.canonicalize().ok()?.starts_with(package.canonicalize().ok()?) || !file.is_file() {
                return None;
            }
            executable(&file).ok()?;
            return Some(file);
        }
        let dir = self.dir(plugin, &decl.id);
        let file = dir.join(source.program.as_deref()?);
        (std::fs::read_to_string(dir.join("version")).ok()? == marker(decl, source.sha256.as_deref()?) && file.is_file()).then_some(file)
    }

    /// Puts the downloaded `archive` in place of what was installed; on any failure the old version stays.
    pub fn install(&self, plugin: &str, decl: &ToolDecl, archive: &[u8]) -> Result<PathBuf, String> {
        let refused = |e: &dyn std::fmt::Display| tr!("rs.plugins.tools.tool_refused", e = e);
        let source = decl.platforms.get(platform()).ok_or_else(|| refused(&tr!("rs.plugins.tools.not_for_this_system")))?;
        let (Some(sha256), Some(size), Some(program)) = (&source.sha256, source.size, &source.program) else {
            return Err(refused(&tr!("rs.plugins.tools.nothing_to_download")));
        };
        if archive.len() as u64 > size {
            return Err(refused(&tr!("rs.plugins.tools.bigger_than_declared")));
        }
        crate::index::check(archive, sha256)?;
        std::fs::create_dir_all(self.of(plugin)).map_err(|e| refused(&e))?;
        let beside = |kind: &str| self.of(plugin).join(format!(".{kind}-{}-{}", decl.id, std::process::id()));
        let (staging, file, old) = (beside("new"), beside("archive"), beside("old"));
        for leftover in [&staging, &old] {
            let _ = std::fs::remove_dir_all(leftover);
        }
        let done = (|| {
            if archive.starts_with(b"PK") {
                std::fs::write(&file, archive).map_err(|e| refused(&e))?;
                extract(&file, &staging, LIMITS)?;
            } else {
                untar(archive, &staging).map_err(|e| refused(&e))?;
            }
            let entry = staging.join(program);
            if !entry.is_file() {
                return Err(refused(&tr!("rs.plugins.tools.no_program_in_the_archive", program = program)));
            }
            executable(&entry).and_then(|()| std::fs::write(staging.join("version"), marker(decl, sha256))).map_err(|e| refused(&e))?;
            let dest = self.dir(plugin, &decl.id);
            if dest.exists() {
                std::fs::rename(&dest, &old).map_err(|e| refused(&e))?;
            }
            std::fs::rename(&staging, &dest).map_err(|e| {
                let _ = std::fs::rename(&old, &dest);
                refused(&e)
            })?;
            Ok(dest.join(program))
        })();
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_dir_all(staging);
        // Best effort: a file still open keeps it until the next install.
        let _ = std::fs::remove_dir_all(old);
        done
    }

    /// Moved aside first: the folder of a running program can be renamed, not deleted (Windows).
    pub fn remove(&self, plugin: &str, tool: &str) -> Result<(), String> {
        let old = self.of(plugin).join(format!(".old-{tool}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&old);
        match std::fs::rename(self.dir(plugin, tool), &old) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        // Best effort: what is still open goes with the next removal or install.
        let _ = std::fs::remove_dir_all(old);
        Ok(())
    }
}

/// What `version` holds: the first line is shown, both must still be what the plugin declares.
fn marker(decl: &ToolDecl, sha256: &str) -> String {
    format!("{}\n{}", decl.version, sha256.to_ascii_lowercase())
}

/// The tar reader's own records (long names, pax) are read into memory: none may be large.
const RECORD: u64 = 64 << 10;

fn executable(file: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut mode = std::fs::metadata(file)?.permissions();
        mode.set_mode(mode.mode() | 0o755);
        std::fs::set_permissions(file, mode)?;
    }
    let _ = file;
    Ok(())
}

/// A `.tar.gz` into `dest`, with the refusals of a package: files and folders inside it only, within `LIMITS`.
fn untar(archive: &[u8], dest: &Path) -> Result<(), String> {
    let err = |e: io::Error| e.to_string();
    // The unpacked stream itself is bounded: what is skipped counts too.
    let open = || tar::Archive::new(flate2::read::GzDecoder::new(archive).take(LIMITS.bytes + LIMITS.files as u64 * 1024));
    // This first pass must see the same entries as the second: a pax `size` would move them, a sparse file too.
    for entry in open().entries().map_err(err)?.raw(true) {
        let mut entry = entry.map_err(err)?;
        let kind = entry.header().entry_type();
        if kind.is_file() || kind.is_dir() || kind.is_symlink() || kind.is_hard_link() {
            continue;
        }
        let pax = kind.is_pax_local_extensions() || kind.is_pax_global_extensions();
        if !(pax || kind.is_gnu_longname() || kind.is_gnu_longlink()) || entry.size() > RECORD {
            return Err(tr!("rs.plugins.tools.unreadable_archive").into());
        }
        if pax {
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(err)?;
            if tar::PaxExtensions::new(&data).any(|x| x.map_or(true, |x| x.key_bytes() == b"size")) {
                return Err(tr!("rs.plugins.tools.unreadable_archive").into());
            }
        }
    }
    let mut tar = open();
    let mut left = LIMITS.bytes;
    std::fs::create_dir_all(dest).map_err(err)?;
    for (n, entry) in tar.entries().map_err(err)?.enumerate() {
        let mut entry = entry.map_err(err)?;
        if n >= LIMITS.files {
            return Err(tr!("rs.plugins.store.too_many_files").into());
        }
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let name = name.strip_prefix("./").unwrap_or(&name).trim_end_matches('/');
        let kind = entry.header().entry_type();
        if kind.is_dir() && (name.is_empty() || name == ".") {
            continue;
        }
        if !crate::manifest::is_inside(name) || !(kind.is_file() || kind.is_dir()) {
            return Err(tr!("rs.plugins.store.forbidden_entry", name = name));
        }
        let path = dest.join(name);
        std::fs::create_dir_all(if kind.is_dir() { &path } else { path.parent().expect("inside dest") }).map_err(err)?;
        if kind.is_dir() {
            continue;
        }
        let mut out = std::fs::File::create(&path).map_err(err)?;
        let copied = io::copy(&mut (&mut entry).take(left + 1), &mut out).map_err(err)?;
        left = left.checked_sub(copied).ok_or_else(|| tr!("rs.plugins.store.too_large_once_unpacked").to_string())?;
        #[cfg(unix)]
        if entry.header().mode().is_ok_and(|m| m & 0o111 != 0) {
            executable(&path).map_err(err)?;
        }
    }
    Ok(())
}
