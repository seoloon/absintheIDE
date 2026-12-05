import { test } from "node:test";
import assert from "node:assert/strict";
import { chipLabel, commandAt, mentionAt, promptBlocks, type Chip } from "./contextChips.ts";

test("selection_label_and_mentions", () => {
  const root = "D:\\p";
  assert.equal(chipLabel({ kind: "selection", path: "D:\\p\\src\\a.rs", from: 25, to: 30, text: "x" }), "Sélection L25–30");
  assert.equal(chipLabel({ kind: "selection", path: "D:\\p\\src\\a.rs", from: 7, to: 7, text: "x" }), "Sélection L7");
  assert.equal(chipLabel({ kind: "file", path: "D:\\p\\src\\workspace.rs" }), "workspace.rs");
  assert.equal(chipLabel({ kind: "problems", path: "D:\\p\\src\\a.rs", text: "" }), "Problèmes · a.rs");

  // `@` starts a mention at the start of the text or after a space; the query runs to the cursor.
  assert.deepEqual(mentionAt("corrige @src/ma", 15), { start: 8, query: "src/ma" });
  assert.deepEqual(mentionAt("@", 1), { start: 0, query: "" });
  assert.equal(mentionAt("moi@exemple.fr", 14), null, "an address is no mention");
  assert.equal(mentionAt("@a b", 4), null, "a space ends it");
  assert.deepEqual(mentionAt("@a b", 2), { start: 0, query: "a" });
  // `/` only as the first word: the agent's commands.
  assert.deepEqual(commandAt("/comp", 5), { start: 0, query: "comp" });
  assert.equal(commandAt("a /comp", 7), null);
  assert.equal(commandAt("/compact maintenant", 19), null);

  // What is sent: the text, then each chip (a file as a link, a selection and problems as text).
  const chips: Chip[] = [
    { kind: "file", path: "D:\\p\\src\\a.rs" },
    { kind: "selection", path: "D:\\p\\src\\a.rs", from: 2, to: 3, text: "let x = 1;\nlet y = 2;" },
  ];
  const blocks = promptBlocks("Explique", chips, root);
  assert.deepEqual(blocks[0], { type: "text", text: "Explique" });
  assert.deepEqual(blocks[1], { type: "resource_link", uri: "file:///D:/p/src/a.rs", name: "src/a.rs" });
  assert.equal(blocks[2].type, "text");
  assert.match((blocks[2] as { text: string }).text, /src\/a\.rs, lignes 2–3/);
  assert.match((blocks[2] as { text: string }).text, /```\nlet x = 1;\nlet y = 2;\n```/);
});
