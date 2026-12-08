import { test } from "node:test";
import assert from "node:assert/strict";
import { ChangeSet, Text } from "@codemirror/state";
import { placeEdits, placeList, toSnippet, type LspItem } from "./completion.ts";

const doc = Text.of(["import a from 'a';", "  @apply hover:fle"]);
const offset = (p: { line: number; character: number }) => (p.line < doc.lines ? doc.line(p.line + 1).from + p.character : null);
const range = (s: number, e: number) => ({ start: { line: 1, character: s }, end: { line: 1, character: e } });
const pos = doc.length;

test("merged_list_keeps_each_items_own_range", () => {
  // The CSS server replaces the word, Tailwind the whole class with its variant (more items: the list's range).
  const items: LspItem[] = [
    { label: "flex-col", textEdit: { range: range(9, 18), newText: "hover:flex-col" } },
    { label: "flex", textEdit: { range: range(9, 18), newText: "hover:flex" } },
    { label: "flex-basis", textEdit: { range: range(15, 18), newText: "flex-basis" } },
    { label: "float" },
  ];
  const placed = placeList({ items }, doc, pos, { from: pos - 3, to: pos }, offset);
  const line = doc.line(2).from;
  assert.deepEqual([placed.from, placed.to], [line + 9, line + 18], "the range most items replace");
  assert.equal(placed.items[0].own, undefined);
  assert.deepEqual(placed.items[2].own, { from: line + 15, to: line + 18 }, "the CSS item keeps its own");
  assert.equal(placed.items[3].own, undefined, "no range: the list's");
  assert.deepEqual(placed.items.map((i) => i.text), ["hover:flex-col", "hover:flex", "flex-basis", "float"]);
  assert.ok(placed.validFor?.test("hover"), "complete list: filtered locally while typing");
  assert.equal(placeList({ isIncomplete: true, items }, doc, pos, null, offset).validFor, undefined, "incomplete: asked again");
  // No item with a range: the word at the cursor.
  assert.deepEqual(placeList({ items: [{ label: "x" }] }, doc, pos, { from: pos - 3, to: pos }, offset).from, pos - 3);
  // List defaults (Tailwind) give the range and the snippet format.
  const dflt = placeList({ items: [{ label: "a" }], itemDefaults: { editRange: range(16, 18), insertTextFormat: 2 } }, doc, pos, null, offset);
  assert.deepEqual([dflt.from, dflt.items[0].snippet], [line + 16, true]);
});

test("extra_edits_above_the_insertion_follow_the_typing", () => {
  const imp = { range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } }, newText: "import { x } from './x';\n" };
  assert.deepEqual(placeEdits([imp], pos, null, offset), [{ from: 0, to: 0, insert: imp.newText }]);
  // Typed meanwhile at the cursor: the import stays at the top; one after the insertion point is left out.
  const typed = ChangeSet.of([{ from: pos, insert: "x" }], doc.length).desc;
  assert.deepEqual(placeEdits([imp, { range: range(18, 18), newText: "!" }], pos - 3, typed, offset), [{ from: 0, to: 0, insert: imp.newText }]);
  // The import's place was changed meanwhile: left out rather than misplaced.
  const edited = ChangeSet.of([{ from: 0, to: 1, insert: "I" }], doc.length).desc;
  assert.deepEqual(placeEdits([{ ...imp, range: { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } } }], pos, edited, offset), []);
});

test("lsp_snippets_become_codemirror_snippets", () => {
  assert.equal(toSnippet("vec![$0]"), "vec![${0}]");
  assert.equal(toSnippet("fn ${1:name}() \\$x"), "fn ${1:name}() $x");
});
