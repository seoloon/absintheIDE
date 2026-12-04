import { test } from "node:test";
import assert from "node:assert/strict";
import { baseName, createTarget, joinPath, parentPath, pathToUri, relativePath, uriToPath } from "./paths.ts";

test("pathToUri spells URIs as the core does", () => {
  assert.equal(pathToUri("d:\\a b\\c#1.rs"), "file:///D:/a%20b/c%231.rs");
  assert.equal(pathToUri("/home/me/é+x.rs"), "file:///home/me/%C3%A9+x.rs");
  for (const p of ["D:\\DEV\\x (1)\\a@b.ts", "/p/[id]/page.tsx"]) assert.equal(uriToPath(pathToUri(p)), p);
});

test("relativePath is from the root, never from a sibling sharing its prefix", () => {
  assert.equal(relativePath("C:\\proj\\src\\a.rs", "C:\\proj"), "src\\a.rs");
  assert.equal(relativePath("/p/src/a.rs", "/p/"), "src/a.rs");
  assert.equal(relativePath("C:\\project\\a.rs", "C:\\proj"), "C:\\project\\a.rs");
});

test("joinPath keeps the directory's separator", () => {
  assert.equal(joinPath("C:\\proj\\src", "a.rs"), "C:\\proj\\src\\a.rs");
  assert.equal(joinPath("/home/me/proj", "a.rs"), "/home/me/proj/a.rs");
  assert.equal(joinPath("/home/me/proj/", "a.rs"), "/home/me/proj/a.rs");
});

test("parentPath and baseName", () => {
  assert.equal(parentPath("C:\\proj\\src\\a.rs"), "C:\\proj\\src");
  assert.equal(baseName("/home/me/proj/a.rs"), "a.rs");
  assert.equal(baseName("C:\\proj\\a.rs"), "a.rs");
});

test("createTarget: selected folder, selected file's folder, else root", () => {
  assert.equal(createTarget({ path: "/p/src", isDir: true }, "/p"), "/p/src");
  assert.equal(createTarget({ path: "/p/src/a.rs", isDir: false }, "/p"), "/p/src");
  assert.equal(createTarget(undefined, "/p"), "/p");
});
