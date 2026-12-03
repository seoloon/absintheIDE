import { test } from "node:test";
import assert from "node:assert/strict";
import { baseName, joinPath, parentPath, relativePath } from "./paths.ts";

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
