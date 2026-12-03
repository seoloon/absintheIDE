//! Where a server runs for a file: never outside the open project, at the nearest folder holding one of
//! its `root_markers`, raised to the highest enclosing workspace (Cargo `[workspace]`, pnpm workspace)
//! so a monorepo gets one server, not one per crate or package.

use std::path::{Path, PathBuf};

use absinthe_core::fs::Fs;
use absinthe_core::project::confine;

use crate::config::{Marker, ServerConfig};

async fn holds(fs: &dyn Fs, dir: &Path, markers: &[Marker]) -> bool {
    for m in markers {
        if let Ok(bytes) = fs.read(&dir.join(&m.file)).await
            && m.contains.as_ref().is_none_or(|c| String::from_utf8_lossy(&bytes).contains(c.as_str()))
        {
            return true;
        }
    }
    false
}

/// shortcut: Cargo `members`/`exclude` are not read — an independent Cargo project nested in a workspace
/// is attached to the workspace; read them if such a layout shows up in real projects.
pub async fn find_root(fs: &dyn Fs, workspace: &Path, file: &Path, server: &ServerConfig) -> Option<PathBuf> {
    let workspace = confine(workspace, workspace)?;
    let file = confine(&workspace, file)?;
    // From the file's folder up to the project root, both included.
    let dirs: Vec<&Path> = file.parent()?.ancestors().take_while(|d| d.starts_with(&workspace)).collect();
    let mut nearest = None;
    if server.root_markers.is_empty() {
        nearest = Some(dirs.len() - 1);
    } else {
        for (i, d) in dirs.iter().enumerate() {
            if holds(fs, d, &server.root_markers).await {
                nearest = Some(i);
                break;
            }
        }
    }
    let nearest = nearest?;
    let mut root = dirs[nearest];
    for d in &dirs[nearest..] {
        if holds(fs, d, &server.workspace_markers).await {
            root = d;
        }
    }
    Some(root.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Registry;
    use absinthe_core::fs::LocalFs;

    fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, content) in files {
            let p = dir.path().join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, content).unwrap();
        }
        dir
    }

    async fn root(ws: &Path, file: &str, server: &str) -> Option<PathBuf> {
        let (reg, _) = Registry::load(None);
        find_root(&LocalFs, ws, &ws.join(file), reg.server(server).unwrap()).await
    }

    #[tokio::test]
    async fn root_detection_requires_marker() {
        let t = tree(&[("notes/a.rs", "fn main() {}"), ("p/Cargo.toml", "[package]")]);
        let ws = t.path().join("notes");
        assert_eq!(root(&ws, "a.rs", "rust-analyzer").await, None, "no Cargo.toml up to the project root: no server");
        // A Cargo.toml above the project root does not count either.
        let inner = t.path().join("p");
        std::fs::create_dir_all(inner.join("sub")).unwrap();
        assert_eq!(root(&inner.join("sub"), "x.rs", "rust-analyzer").await, None);
        // A file outside the project never starts a server.
        let (reg, _) = Registry::load(None);
        let outside = find_root(&LocalFs, &ws, &t.path().join("p/src/main.rs"), reg.server("css").unwrap()).await;
        assert_eq!(outside, None);
        let escaped = find_root(&LocalFs, &ws, &ws.join("../p/main.rs"), reg.server("css").unwrap()).await;
        assert_eq!(escaped, None, "`..` is resolved before the check");
    }

    #[tokio::test]
    async fn root_detection_picks_nearest_workspace_root() {
        let t = tree(&[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]"),
            ("crates/a/Cargo.toml", "[package]\nname = \"a\""),
            ("crates/a/src/lib.rs", ""),
            ("crates/b/Cargo.toml", "[package]\nname = \"b\""),
            ("tools/gen/Cargo.toml", "[package]\nname = \"gen\""),
            ("tools/gen/src/main.rs", ""),
        ]);
        let ws = t.path();
        assert_eq!(root(ws, "crates/a/src/lib.rs", "rust-analyzer").await.as_deref(), Some(ws), "one server for the Cargo workspace");
        assert_eq!(root(ws, "crates/b/src/lib.rs", "rust-analyzer").await.as_deref(), Some(ws));

        let t = tree(&[
            ("package.json", "{}"),
            ("apps/web/package.json", "{\"dependencies\": {}}"),
            ("apps/web/src/app.tsx", ""),
            ("apps/api/Cargo.toml", "[package]"),
            ("apps/api/src/main.rs", ""),
        ]);
        let ws = t.path();
        assert_eq!(root(ws, "apps/web/src/app.tsx", "vtsls").await, Some(ws.join("apps/web")), "no workspace marker: nearest package");
        assert_eq!(root(ws, "apps/api/src/main.rs", "rust-analyzer").await, Some(ws.join("apps/api")), "a Cargo project without workspace");
    }

    #[tokio::test]
    async fn marker_content_is_checked() {
        let t = tree(&[("ui/package.json", "{\"devDependencies\": {\"tailwindcss\": \"4\"}}"), ("api/package.json", "{}")]);
        let ws = t.path();
        assert_eq!(root(ws, "ui/src/App.tsx", "tailwindcss").await, Some(ws.join("ui")));
        assert_eq!(root(ws, "api/index.html", "tailwindcss").await, None, "no Tailwind in this package");
        let t = tree(&[("pnpm-workspace.yaml", "packages: [ui]"), ("package.json", "{}"), ("ui/package.json", "{}")]);
        assert_eq!(root(t.path(), "ui/src/a.ts", "vtsls").await.as_deref(), Some(t.path()), "pnpm workspace");
        // slint-lsp for Rust only in a crate that depends on Slint.
        let t = tree(&[("app/Cargo.toml", "[dependencies]\nslint = \"1.19\""), ("cli/Cargo.toml", "[dependencies]\nclap = \"4\"")]);
        assert_eq!(root(t.path(), "app/src/main.rs", "slint-lsp-rust").await, Some(t.path().join("app")));
        assert_eq!(root(t.path(), "cli/src/main.rs", "slint-lsp-rust").await, None, "no Slint in this crate");
    }

    #[tokio::test]
    async fn empty_markers_mean_project_root() {
        let t = tree(&[("site/styles/a.css", "")]);
        assert_eq!(root(t.path(), "site/styles/a.css", "css").await.as_deref(), Some(t.path()));
    }
}
