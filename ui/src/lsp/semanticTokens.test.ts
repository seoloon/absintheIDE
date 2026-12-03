import { test } from "node:test";
import assert from "node:assert/strict";
import { decodeTokens } from "./semanticTokens.ts";

// slint-lsp's legend and the start of its answer for `import { Button } from "std-widgets.slint";`.
const types = ["type", "parameter", "variable", "property", "function", "macro", "keyword", "comment", "string"];

test("decodes_relative_positions", () => {
  const data = [
    0, 0, 6, 6, 0, // line 0, col 0: `import` keyword
    0, 9, 6, 0, 0, // same line, 9 further: `Button` type
    0, 9, 4, 6, 0, // same line, 9 further: `from`
    2, 4, 8, 3, 1, // 2 lines down, col 4 (from the line start): property
    0, 2, 1, 99, 0, // a type the legend does not have: left out
  ];
  assert.deepEqual(decodeTokens(data, types), [
    { line: 0, character: 0, length: 6, type: "keyword" },
    { line: 0, character: 9, length: 6, type: "type" },
    { line: 0, character: 18, length: 4, type: "keyword" },
    { line: 2, character: 4, length: 8, type: "property" },
  ]);
  assert.deepEqual(decodeTokens([], types), []);
});
