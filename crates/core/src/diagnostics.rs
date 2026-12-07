//! The diagnostic bundle (conception phase 6 §7): built here, read by the user, saved where they choose. Never sent.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use regex::{NoExpand, Regex};

use crate::logging::redact;

pub struct DiagnosticInputs {
    /// `system.txt`.
    pub system: String,
    /// Other texts to attach, as `(name, content)`.
    pub extra: Vec<(String, String)>,
    /// The log folder: the two newest logs and every crash report are taken.
    pub logs: PathBuf,
    pub home: PathBuf,
    pub user: String,
}

pub struct BundleFile {
    pub name: String,
    pub content: String,
}

/// The home folder as `~` (any separator, any case, doubled in JSON), then the user name as a word of its own.
pub fn sanitize_paths(text: &str, home: &Path, user: &str) -> String {
    let parts: Vec<String> = home.to_string_lossy().split(['/', '\\']).filter(|p| !p.is_empty()).map(regex::escape).collect();
    let mut out = text.to_string();
    if !parts.is_empty() {
        let lead = if home.to_string_lossy().starts_with('/') { r"[\\/]+" } else { "" };
        if let Ok(re) = Regex::new(&format!(r"(?i){lead}{}", parts.join(r"[\\/]+"))) {
            out = re.replace_all(&out, NoExpand("~")).into_owned();
        }
    }
    if !user.is_empty()
        && let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(user)))
    {
        out = re.replace_all(&out, NoExpand("<utilisateur>")).into_owned();
    }
    out
}

/// Everything the bundle could hold, already redacted and anonymized: what is shown is what gets written.
pub fn build_bundle(inputs: &DiagnosticInputs) -> Vec<BundleFile> {
    let clean = |text: &str| sanitize_paths(&redact(text), &inputs.home, &inputs.user);
    let mut files = vec![BundleFile { name: "system.txt".into(), content: clean(&inputs.system) }];
    files.extend(inputs.extra.iter().map(|(name, content)| BundleFile { name: name.clone(), content: clean(content) }));
    let mut names: Vec<String> = std::fs::read_dir(&inputs.logs).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    // In writing order (`.10` comes after `.2`).
    let mut logs: Vec<String> = crate::logging::files(&inputs.logs).iter().filter_map(|p| p.file_name()?.to_str().map(String::from)).collect();
    logs.drain(..logs.len().saturating_sub(2));
    let crashes = names.iter().filter(|n| n.starts_with("crash-") && n.ends_with(".txt"));
    for (folder, name) in logs.iter().map(|n| ("logs", n)).chain(crashes.map(|n| ("crashes", n))) {
        if let Ok(bytes) = std::fs::read(inputs.logs.join(name)) {
            files.push(BundleFile { name: format!("{folder}/{name}"), content: clean(&String::from_utf8_lossy(&bytes)) });
        }
    }
    files
}

/// Writes the kept files (`(name, content)`) and the user's note.
pub fn write_zip(files: &[(String, String)], note: &str, dest: &Path) -> io::Result<()> {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(dest)?);
    let note = (!note.is_empty()).then(|| ("note.txt".to_string(), note.to_string()));
    for (name, content) in files.iter().chain(note.iter()) {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).map_err(io::Error::other)?;
        zip.write_all(content.as_bytes())?;
    }
    zip.finish().map_err(io::Error::other)?;
    Ok(())
}
