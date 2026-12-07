import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";

// The guide is in English: so are the names it takes from the interface.
process.env.ABSINTHE_LANG = "en";
const { shortcutsPage } = await import("./shortcutsPage.ts");

// `UPDATE_DOCS=1 pnpm test` rewrites the page after a shortcut changed.
test("the shortcuts page of the guide matches the bindings", () => {
  const file = new URL("../../../docs/book/src/shortcuts.md", import.meta.url);
  if (process.env.UPDATE_DOCS) writeFileSync(file, shortcutsPage());
  assert.equal(readFileSync(file, "utf8").replace(/\r\n/g, "\n"), shortcutsPage());
});
