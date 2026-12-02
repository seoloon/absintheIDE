import { test } from "node:test";
import assert from "node:assert/strict";
import { percentile } from "./stats.ts";

test("p95 of 1..100 is 95", () => {
  const xs = Array.from({ length: 100 }, (_, i) => i + 1);
  assert.equal(percentile(xs, 0.95), 95);
});
test("p50 of unsorted input", () => {
  assert.equal(percentile([5, 1, 3], 0.5), 3);
});
test("empty input gives NaN", () => {
  assert.ok(Number.isNaN(percentile([], 0.95)));
});
