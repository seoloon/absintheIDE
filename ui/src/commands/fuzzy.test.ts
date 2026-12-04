import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fuzzyFilter, fuzzyMatch } from "./fuzzy.ts";

interface Case { name: string; query: string; candidates: string[]; expected: string[]; scores: number[] }
// The cases `nucleo-matcher` is checked against in the core (crates/search/tests/fuzzy_cases.rs).
const cases = JSON.parse(readFileSync(new URL("../../../crates/search/tests/fixtures/fuzzy-cases.json", import.meta.url), "utf8")) as Case[];

test("same_order_as_core_cases", () => {
  assert.ok(cases.length >= 8);
  for (const c of cases) {
    const ranked = fuzzyFilter(c.query, c.candidates, (s) => s);
    assert.deepEqual(ranked.map((h) => h.item), c.expected, c.name);
    assert.deepEqual(ranked.map((h) => h.score), c.scores, `${c.name}: nucleo's scores`);
  }
});

test("positions_are_the_matched_letters", () => {
  assert.deepEqual(fuzzyMatch("lt", "layout_tests.rs")?.positions, [0, 7], "word starts rather than the first letters met");
  assert.deepEqual(fuzzyMatch("test", "layout_tests.rs")?.positions, [7, 8, 9, 10]);
  assert.deepEqual(fuzzyMatch("regl", "Réglages")?.positions, [0, 1, 2, 3], "an accented letter is found at its place");
  // An astral character is one letter for the matcher, two UTF-16 units for the interface.
  assert.deepEqual(fuzzyMatch("ab", "😀ab")?.positions, [2, 3], "UTF-16 offsets after an astral character");
  assert.deepEqual(fuzzyMatch("😀b", "x😀ab")?.positions, [1, 4], "an astral character matched at its offset");
  assert.equal(fuzzyMatch("zz", "layout"), null);
  assert.deepEqual(fuzzyMatch("", "layout"), { score: 0, positions: [] });
});
