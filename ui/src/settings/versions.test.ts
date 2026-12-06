import { test } from "node:test";
import assert from "node:assert/strict";
import { isNewer } from "./versions.ts";

test("newer_compares_numeric_parts", () => {
  assert.ok(isNewer("0.174.0", "0.139.0"));
  assert.ok(isNewer("2.1.338", "2.1.337"));
  assert.ok(isNewer("1.10.0", "1.9.9"));
  assert.ok(!isNewer("1.0.0", "1.0.0"));
  assert.ok(!isNewer("1.0.0-beta.1", "1.0.0"));
  assert.ok(!isNewer("1.2", "1.2.0"));
});
