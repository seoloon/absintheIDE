import { test } from "node:test";
import assert from "node:assert/strict";
import { Text } from "@codemirror/state";
import { offsetOf } from "./diagnostics.ts";

test("positions_are_clamped_utf16", () => {
  // « 😀 » is two UTF-16 code units, like LSP counts them.
  const doc = Text.of(["a😀b", "xy"]);
  assert.equal(offsetOf(doc, { line: 0, character: 3 }), 3, "after the emoji");
  assert.equal(offsetOf(doc, { line: 0, character: 4 }), 4, "end of line");
  assert.equal(offsetOf(doc, { line: 1, character: 1 }), 6);
  // Diagnostics computed on an older text: clamped into the current one, never thrown.
  assert.equal(offsetOf(doc, { line: 0, character: 99 }), 4, "past the line end → line end");
  assert.equal(offsetOf(doc, { line: 9, character: 0 }), doc.length, "past the last line → end of document");
  assert.equal(offsetOf(doc, { line: -1, character: -5 }), 0);
});
