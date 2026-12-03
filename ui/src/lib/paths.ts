/** Joins a child name to a directory path using the directory's own separator. */
export function joinPath(dir: string, name: string): string {
  const sep = dir.includes("\\") ? "\\" : "/";
  return dir.endsWith(sep) ? dir + name : dir + sep + name;
}

export function parentPath(p: string): string {
  const i = Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
  return i > 0 ? p.slice(0, i) : p;
}

export function baseName(p: string): string {
  return p.split(/[\\/]/).pop() ?? p;
}

/** Servers do not agree on Windows URIs (`file:///d%3A/…`, `file:///d:/…`): the core's spelling is `file:///D:/…`. */
export const normalizeUri = (uri: string): string =>
  uri.replace(/^file:\/\/\/([a-z])(?::|%3a)/i, (_, drive: string) => `file:///${drive.toUpperCase()}:`);

/** `file:///D:/a%20b/c.rs` → `D:\a b\c.rs`; `file:///p/c.rs` → `/p/c.rs`. */
export function uriToPath(uri: string): string {
  const path = decodeURIComponent(normalizeUri(uri).replace(/^file:\/\//, ""));
  return /^\/[A-Z]:/.test(path) ? path.slice(1).replace(/\//g, "\\") : path;
}

/** `path` from `root` (« src\main.rs »), or `path` itself when it is not inside `root`. */
export function relativePath(path: string, root: string): string {
  const base = /[\\/]$/.test(root) ? root : root + (root.includes("\\") ? "\\" : "/");
  return path.startsWith(base) ? path.slice(base.length) : path;
}

/** `path` written with `root`'s separator (a path can arrive as `D:\p\crates/core/a.rs`). */
export const withRootSeparator = (path: string, root: string): string => (root.includes("\\") ? path.replace(/\//g, "\\") : path);

/** Where « Nouveau fichier/dossier » creates: the selected folder, a selected file's folder, else the root. */
export function createTarget(selected: { path: string; isDir: boolean } | undefined, root: string): string {
  return !selected ? root : selected.isDir ? selected.path : parentPath(selected.path);
}
