import { test } from "node:test";
import assert from "node:assert/strict";
import { highlight } from "./highlight.ts";

test("a rust fence gets keyword and string spans, and the text is unchanged", () => {
  const code = 'fn main() { let s = "hi"; }';
  const spans = highlight(code, "rust");
  assert.equal(spans.map((s) => s.text).join(""), code);
  assert.ok(spans.some((s) => s.cls?.includes("keyword")) && spans.some((s) => s.cls?.includes("string")));
});

test("an unknown language stays plain", () => {
  assert.deepEqual(highlight("a b", "brainfuck"), [{ text: "a b" }]);
  assert.deepEqual(highlight("a b", undefined), [{ text: "a b" }]);
});
