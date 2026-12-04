//! Docker Compose: the services of `compose.yaml` (or `docker-compose.yml`…) at the root, and their images.

use super::{ProjectProfile, Scan, Service};

const FILES: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"];

/// The `services:` of a Compose file, in order, with their `image:`.
// shortcut: reads the block layout Compose files use (no flow mappings `{ }`, anchors or merge keys); a YAML parser
// would be needed for those.
pub(super) fn services(text: &str) -> Vec<Service> {
    let mut out: Vec<Service> = Vec::new();
    let (mut inside, mut service_indent) = (false, None::<usize>);
    for line in text.lines() {
        let content = line.split(" #").next().unwrap_or("").trim_end();
        let trimmed = content.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = content.len() - trimmed.len();
        if indent == 0 {
            inside = trimmed == "services:";
            service_indent = None;
            continue;
        }
        if !inside {
            continue;
        }
        let indent_of_services = *service_indent.get_or_insert(indent);
        let unquote = |v: &str| v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        if indent == indent_of_services {
            if let Some(name) = trimmed.strip_suffix(':') {
                out.push(Service { name: unquote(name), image: None });
            }
        } else if indent > indent_of_services
            && let Some(image) = trimmed.strip_prefix("image:")
            && let Some(last) = out.last_mut()
            && last.image.is_none()
        {
            last.image = Some(unquote(image));
        }
    }
    out
}

pub(super) async fn detect(s: &Scan<'_>, p: &mut ProjectProfile) {
    let Some(file) = FILES.iter().find(|f| s.has("", f)) else { return };
    let Some(text) = s.read(file).await else { return };
    p.services = services(&text);
    p.tech("compose", "Docker Compose", None);
    p.tool("docker");
}
