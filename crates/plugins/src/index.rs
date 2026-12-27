//! A static, signed list of plugins and their versions (`index.json` + `index.json.minisig`). Nothing in it is trusted
//! before its signature is checked, and no package before its SHA-256 matches.

use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::path::Path;

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::manifest::API_VERSION;
use crate::media::Logo;
use crate::store::Installed;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Index {
    pub plugins: Vec<IndexPlugin>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct IndexPlugin {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub publisher: String,
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Logo>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub readme: String,
    /// `Manifest::is_theme`, for the catalogue's two lists.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub theme: bool,
    pub versions: Vec<IndexVersion>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct IndexVersion {
    pub version: Version,
    pub api: VersionReq,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, VersionReq>,
    /// Why this version must not run any more.
    pub revoked: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub id: String,
    pub from: String,
    pub to: String,
    pub url: String,
    pub sha256: String,
    pub new_permissions: Vec<String>,
}

/// `key`: the base64 line of a minisign public key.
pub fn verify(json: &[u8], signature: &str, key: &str) -> Result<Index, String> {
    let refused = |e: &dyn std::fmt::Display| tr!("rs.plugins.index.index_refused", e = e);
    let key = minisign_verify::PublicKey::from_base64(key.trim()).map_err(|e| refused(&e))?;
    let signature = minisign_verify::Signature::decode(signature).map_err(|e| refused(&e))?;
    key.verify(json, &signature, false).map_err(|e| refused(&e))?;
    serde_json::from_slice(json).map_err(|e| refused(&e))
}

fn hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn check(package: &[u8], sha256: &str) -> Result<(), String> {
    if hex(package).eq_ignore_ascii_case(sha256) { Ok(()) } else { Err(tr!("rs.plugins.index.package_refused_its_hash_is").into()) }
}

/// Adds (or replaces) `package`'s version, to be served at `url`.
pub fn add(index: &mut Index, package: &Path, url: &str) -> Result<(), String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staging = std::env::temp_dir().join(format!("absinthe-index-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let read = crate::store::extract(package, &staging, crate::store::LIMITS)
        .and_then(|()| crate::manifest::parse(&std::fs::read_to_string(staging.join(crate::manifest::MANIFEST)).map_err(|e| e.to_string())?))
        .map(|m| (crate::media::icon(&staging, &m), crate::media::readme(&staging), m));
    let _ = std::fs::remove_dir_all(&staging);
    let (icon, readme, m) = read?;
    let data = std::fs::read(package).map_err(|e| e.to_string())?;
    let version = IndexVersion {
        version: m.version.clone(),
        api: m.api.clone(),
        url: url.into(),
        sha256: hex(&data),
        size: data.len() as u64,
        permissions: m.permissions.list(),
        dependencies: m.dependencies.clone(),
        revoked: None,
    };
    let at = index.plugins.iter().position(|p| p.id == m.id).unwrap_or_else(|| {
        index.plugins.push(IndexPlugin { id: m.id.clone(), name: String::new(), description: String::new(), publisher: String::new(), repository: None, icon: None, readme: String::new(), theme: false, versions: Vec::new() });
        index.plugins.len() - 1
    });
    let entry = &mut index.plugins[at];
    entry.theme = m.is_theme();
    (entry.name, entry.description, entry.publisher, entry.repository) = (m.name, m.description, m.publisher, m.repository);
    (entry.icon, entry.readme) = (icon, readme);
    entry.versions.retain(|v| v.version != version.version);
    entry.versions.push(version);
    Ok(())
}

impl IndexPlugin {
    /// The newest version this IDE can run, matching `req`.
    pub fn best(&self, req: &VersionReq) -> Option<&IndexVersion> {
        self.versions.iter().filter(|v| v.revoked.is_none() && v.api.matches(&API_VERSION) && req.matches(&v.version)).max_by_key(|v| &v.version)
    }
}

impl Index {
    fn find(&self, id: &str) -> Option<&IndexPlugin> {
        self.plugins.iter().find(|p| p.id == id)
    }

    /// `id` and what it needs, dependencies first.
    pub fn install_order(&self, id: &str) -> Result<Vec<(String, IndexVersion)>, String> {
        let mut out: Vec<(String, IndexVersion)> = Vec::new();
        let mut todo = vec![(id.to_string(), VersionReq::STAR)];
        while let Some((id, req)) = todo.pop() {
            if let Some(at) = out.iter().position(|(have, _)| *have == id) {
                // Needed again by something found later: it goes first.
                let moved = out.remove(at);
                out.push(moved);
                continue;
            }
            let version = self.find(&id).and_then(|p| p.best(&req)).ok_or_else(|| tr!("rs.plugins.index.not_found_in_the_index", id = id, req = req))?;
            todo.extend(version.dependencies.iter().map(|(i, r)| (i.clone(), r.clone())));
            out.push((id, version.clone()));
            if out.len() > 100 {
                return Err(tr!("rs.plugins.index.too_many_dependencies").into());
            }
        }
        out.reverse();
        Ok(out)
    }

    /// Newer versions of what was installed from `source` (this index): another index listing the same id does not
    /// take a plugin over.
    pub fn updates(&self, installed: &[Installed], source: &str) -> Vec<Update> {
        installed
            .iter()
            .filter(|i| !i.dev && i.origin.as_deref() == Some(source))
            .filter_map(|i| {
                let best = self.find(&i.manifest.id)?.best(&VersionReq::STAR).filter(|v| v.version > i.manifest.version)?;
                let have = i.manifest.permissions.list();
                Some(Update {
                    id: i.manifest.id.clone(),
                    from: i.manifest.version.to_string(),
                    to: best.version.to_string(),
                    url: best.url.clone(),
                    sha256: best.sha256.clone(),
                    new_permissions: best.permissions.iter().filter(|p| !have.contains(p)).cloned().collect(),
                })
            })
            .collect()
    }

    /// Installed versions the index withdrew, and why.
    pub fn revoked(&self, installed: &[Installed]) -> Vec<(String, String)> {
        installed
            .iter()
            .filter_map(|i| {
                let version = self.find(&i.manifest.id)?.versions.iter().find(|v| v.version == i.manifest.version)?;
                Some((i.manifest.id.clone(), version.revoked.clone()?))
            })
            .collect()
    }
}
