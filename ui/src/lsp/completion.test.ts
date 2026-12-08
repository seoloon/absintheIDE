import { test } from "node:test";
import assert from "node:assert/strict";
import { ChangeSet, Text } from "@codemirror/state";
import { editsStillFit, placeEdits, placeList, toSnippet, type LspItem } from "./completion.ts";

const doc = Text.of(["import a from 'a';", "  @apply hover:fle"]);
const offset = (p: { line: number; character: number }) => (p.line < doc.lines ? doc.line(p.line + 1).from + p.character : null);
const range = (s: number, e: number) => ({ start: { line: 1, character: s }, end: { line: 1, character: e } });
const pos = doc.length;

test("merged_list_keeps_each_items_own_range", () => {
  // Two ranges in one list (made up: see the next test for the servers' real shapes): the most common is the list's,
  // the other item keeps its own and is matched on the same typed text.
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
  assert.equal(placed.items[2].label, "hover:flex-basis", "range after the list's start: matched on `hover:fle` too");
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
  // Literal braces are escaped for CodeMirror; an LSP-escaped `}` is one of them; `#{` and `${` in text stay text.
  assert.equal(toSnippet("match x {\n\t$0\n\\}"), "match x \\{\n\t${0}\n\\}");
  assert.equal(toSnippet('"#{name}" \\${x}'), '"#\\{name\\}" $\\{x\\}');
  assert.equal(toSnippet("${1|let,const|} ${2:a\\}b}"), "${1:let} ${2:ab}");
});

// The servers' own shapes (probed on the shipped ones): Tailwind's list after a variant, `className="p-2 hover:fle"`:
// no textEdit, `itemDefaults.editRange` after `hover:`, plain labels; the HTML server's tag after `<`.
test("real_server_shapes_are_filtered_on_what_was_typed", () => {
  const tsx = Text.of(["export function App() {", '  return <div className="p-2 hover:fle" />;', "}"]);
  const at = (d: Text) => (p: { line: number; character: number }) => d.line(p.line + 1).from + p.character;
  const cursor = tsx.line(2).from + 38;
  const tw = placeList(
    { isIncomplete: false, itemDefaults: { editRange: { start: { line: 1, character: 35 }, end: { line: 1, character: 38 } } }, items: [{ label: "flex" }, { label: "flex-col" }, { label: "hover:" }] },
    tsx, cursor, { from: cursor - 3, to: cursor }, at(tsx),
  );
  const typed = tsx.sliceString(tw.from, cursor);
  assert.equal(typed, "fle");
  assert.deepEqual(tw.items.map((i) => i.label.startsWith(typed)), [true, true, false]);
  assert.ok(tw.validFor?.test("flex-"), "a `-` inside a class keeps the list: no new question");
  assert.ok(tw.validFor?.test("flex-co"));
  assert.ok(!tw.validFor?.test("flex:"), "a variant's `:` asks again");
  // A second server whose range starts earlier (the whole class) is matched on the same typed text.
  const merged = placeList(
    { items: [
      ...["flex", "flex-col", "grid"].map((label) => ({ label, textEdit: { range: { start: { line: 1, character: 35 }, end: { line: 1, character: 38 } }, newText: label } })),
      { label: "hover:flex-row", textEdit: { range: { start: { line: 1, character: 29 }, end: { line: 1, character: 38 } }, newText: "hover:flex-row" } },
    ] },
    tsx, cursor, null, at(tsx),
  );
  assert.equal(merged.from, tsx.line(2).from + 35);
  assert.equal(merged.items[3].label, "flex-row", "matched on `fle`, not hidden");
  assert.deepEqual(merged.items[3].own, { from: tsx.line(2).from + 29, to: cursor });
  // HTML tag: the range starts after `<`.
  const html = Text.of(["<!doctype html>", "<html><body>", "<butt", "</body></html>"]);
  const hcur = html.line(3).from + 5;
  const tag = placeList({ items: [{ label: "button", textEdit: { range: { start: { line: 2, character: 1 }, end: { line: 2, character: 5 } }, newText: "button" } }] }, html, hcur, null, at(html));
  assert.equal(html.sliceString(tag.from, hcur), "butt");
  assert.ok(tag.items[0].label.startsWith("butt"));
  assert.ok(!tag.validFor?.test("butt-"), "no `-` in the items' words: a `-` asks again");
});

test("late_imports_only_land_in_the_text_they_were_made_for", () => {
  const applied = Text.of(["import a from 'a';", "const x = formatPriceInEuros"]);
  const upTo = applied.length;
  assert.ok(editsStillFit(applied, applied, upTo));
  const typedAfter = ChangeSet.of([{ from: upTo, insert: "(1)" }], applied.length).apply(applied);
  assert.ok(editsStillFit(applied, typedAfter, upTo), "typing after the insertion keeps them");
  const undone = ChangeSet.of([{ from: upTo - 18, to: upTo }], applied.length).apply(applied);
  assert.ok(!editsStillFit(applied, undone, upTo), "undone: left out");
  const other = ChangeSet.of([{ from: upTo - 18, to: upTo, insert: "formatDate" }], applied.length).apply(applied);
  assert.ok(!editsStillFit(applied, other, upTo), "another item accepted over it: left out");
  const above = ChangeSet.of([{ from: 0, insert: "// x\n" }], applied.length).apply(applied);
  assert.ok(!editsStillFit(applied, above, upTo), "an edit above (another window): left out rather than misplaced");
});
