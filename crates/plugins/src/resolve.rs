//! Which installed plugins can run, and why the others cannot.

use std::collections::{BTreeMap, BTreeSet};

use semver::Version;
use serde::Serialize;

use crate::manifest::Manifest;

#[derive(Serialize, Debug, PartialEq, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Status {
    Active,
    Disabled,
    Incompatible { needs: String, have: String },
    MissingDependency { id: String, req: String },
    Cycle,
}

pub fn resolve(installed: &[Manifest], disabled: &BTreeSet<String>, api: &Version) -> BTreeMap<String, Status> {
    let mut out: BTreeMap<String, Status> = BTreeMap::new();
    for m in installed {
        if disabled.contains(&m.id) {
            out.insert(m.id.clone(), Status::Disabled);
        } else if !m.api.matches(api) {
            out.insert(m.id.clone(), Status::Incompatible { needs: m.api.to_string(), have: api.to_string() });
        }
    }
    // A plugin becomes active once all it needs is: what never does is missing something, or is part of a cycle.
    loop {
        let ready = installed.iter().find(|m| {
            !out.contains_key(&m.id)
                && m.dependencies.iter().all(|(id, req)| out.get(id) == Some(&Status::Active) && installed.iter().any(|d| &d.id == id && req.matches(&d.version)))
        });
        let Some(m) = ready else { break };
        out.insert(m.id.clone(), Status::Active);
    }
    let left: Vec<&Manifest> = installed.iter().filter(|m| !out.contains_key(&m.id)).collect();
    for m in &left {
        let broken = m.dependencies.iter().find(|(id, req)| {
            !installed.iter().any(|d| d.id == **id && req.matches(&d.version)) || out.get(*id).is_some_and(|s| *s != Status::Active)
        });
        let status = broken.map_or(Status::Cycle, |(id, req)| Status::MissingDependency { id: id.clone(), req: req.to_string() });
        out.insert(m.id.clone(), status);
    }
    out
}
