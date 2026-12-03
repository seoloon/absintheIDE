//! The pages of a Next.js app (« Routes » panel): `app/**/page.tsx` (App Router) and `pages/**` (Pages
//! Router), with or without `src/`. To move to `crates/project` in Phase 3.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Route {
    /// `/blog/[slug]`, as Next.js writes dynamic segments.
    pub url: String,
    /// The file, as given (relative to the app's folder).
    pub file: String,
}

const EXTENSIONS: [&str; 5] = ["tsx", "ts", "jsx", "js", "mdx"];

fn url(segments: &[&str]) -> String {
    format!("/{}", segments.join("/"))
}

/// The routes of an app's files (paths relative to the folder of its `next.config.*`, `/` separated), by URL.
pub fn list(paths: &[&str]) -> Vec<Route> {
    let mut routes: Vec<Route> = paths.iter().filter_map(|&file| Some(Route { url: route_of(file)?, file: file.to_string() })).collect();
    routes.sort_by(|a, b| a.url.cmp(&b.url).then(a.file.cmp(&b.file)));
    routes
}

fn route_of(file: &str) -> Option<String> {
    let rel = file.strip_prefix("src/").unwrap_or(file);
    let (stem, ext) = rel.rsplit_once('.')?;
    if !EXTENSIONS.contains(&ext) {
        return None;
    }
    let mut parts: Vec<&str> = stem.split('/').collect();
    match parts.first().copied() {
        Some("app") => {
            if parts.pop() != Some("page") {
                return None;
            }
            // `_private` folders are not routes; groups `(x)` and slots `@x` are not in the URL.
            if parts.iter().any(|p| p.starts_with('_')) {
                return None;
            }
            let segments: Vec<&str> = parts[1..].iter().copied().filter(|p| !(p.starts_with('(') && p.ends_with(')')) && !p.starts_with('@')).collect();
            Some(url(&segments))
        }
        Some("pages") => {
            // `_app`, `_document`, `_error`… and API routes are not pages.
            if parts.get(1) == Some(&"api") || parts.last().is_some_and(|p| p.starts_with('_')) {
                return None;
            }
            if parts.last() == Some(&"index") {
                parts.pop();
            }
            Some(url(&parts[1..]))
        }
        _ => None,
    }
}

const SKIP: [&str; 5] = ["node_modules", ".git", ".next", "target", "dist"];

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, keep: &dyn Fn(&Path) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name();
        if SKIP.iter().any(|s| name == *s) {
            continue;
        }
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth > 0 {
                walk(&path, depth - 1, out, keep);
            }
        } else if keep(&path) {
            out.push(path);
        }
    }
}

/// A Next.js app of a project: its folder and its routes (`file` absolute).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct App {
    pub dir: PathBuf,
    pub routes: Vec<Route>,
}

/// Every Next.js app of `root` (a folder with a `next.config.*`, at most 3 levels down) and its routes.
/// Reads the disk: call it off the main thread.
pub fn scan(root: &Path) -> Vec<App> {
    let mut configs = Vec::new();
    walk(root, 3, &mut configs, &|p| p.file_stem().is_some_and(|s| s == "next.config"));
    let mut dirs: Vec<PathBuf> = configs.iter().filter_map(|c| c.parent().map(Path::to_path_buf)).collect();
    dirs.sort();
    dirs.dedup();
    dirs.into_iter()
        .map(|dir| {
            let mut files = Vec::new();
            for top in ["app", "pages", "src/app", "src/pages"] {
                walk(&dir.join(top), 32, &mut files, &|_| true);
            }
            let rel: Vec<String> = files.iter().filter_map(|f| Some(f.strip_prefix(&dir).ok()?.to_string_lossy().replace('\\', "/"))).collect();
            let routes = list(&rel.iter().map(String::as_str).collect::<Vec<_>>())
                .into_iter()
                .map(|r| Route { file: dir.join(r.file.replace('/', std::path::MAIN_SEPARATOR_STR)).display().to_string(), url: r.url })
                .collect();
            App { dir, routes }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_app_and_pages_routes() {
        let files = [
            "app/page.tsx",
            "app/(marketing)/about/page.tsx",
            "app/blog/[slug]/page.tsx",
            "app/blog/[slug]/layout.tsx",
            "app/@modal/login/page.tsx",
            "app/_components/page.tsx",
            "app/api/route.ts",
            "src/app/shop/[...all]/page.jsx",
            "pages/index.tsx",
            "pages/docs/[id].tsx",
            "pages/_app.tsx",
            "pages/_document.tsx",
            "pages/api/hello.ts",
            "pages/legal/index.mdx",
            "pages/styles.css",
            "lib/page.tsx",
        ];
        let routes: Vec<(String, String)> = list(&files).into_iter().map(|r| (r.url, r.file)).collect();
        let expected = [
            ("/", "app/page.tsx"),
            ("/", "pages/index.tsx"),
            ("/about", "app/(marketing)/about/page.tsx"),
            ("/blog/[slug]", "app/blog/[slug]/page.tsx"),
            ("/docs/[id]", "pages/docs/[id].tsx"),
            ("/legal", "pages/legal/index.mdx"),
            ("/login", "app/@modal/login/page.tsx"),
            ("/shop/[...all]", "src/app/shop/[...all]/page.jsx"),
        ];
        assert_eq!(routes, expected.map(|(u, f)| (u.to_string(), f.to_string())));
    }

    #[test]
    fn scan_finds_apps_by_their_config() {
        let dir = tempfile::tempdir().unwrap();
        let web = dir.path().join("apps").join("web");
        std::fs::create_dir_all(web.join("app").join("blog")).unwrap();
        std::fs::create_dir_all(web.join("node_modules").join("x").join("app")).unwrap();
        std::fs::write(web.join("next.config.mjs"), "").unwrap();
        std::fs::write(web.join("app").join("page.tsx"), "").unwrap();
        std::fs::write(web.join("app").join("blog").join("page.tsx"), "").unwrap();
        std::fs::write(web.join("node_modules").join("x").join("next.config.js"), "").unwrap();
        let apps = scan(dir.path());
        assert_eq!(apps.len(), 1, "node_modules skipped");
        assert_eq!(apps[0].dir, web);
        let urls: Vec<&str> = apps[0].routes.iter().map(|r| r.url.as_str()).collect();
        assert_eq!(urls, ["/", "/blog"]);
        assert_eq!(apps[0].routes[1].file, web.join("app").join("blog").join("page.tsx").display().to_string());
    }
}
