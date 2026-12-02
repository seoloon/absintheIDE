import { test } from "node:test";
import assert from "node:assert/strict";
import { serialWriter } from "./serialWriter.ts";

test("writes are sent one at a time, in order, batching what arrives meanwhile", async () => {
  const sent: string[] = [];
  let inFlight = 0, maxInFlight = 0;
  const write = serialWriter(async (d) => {
    inFlight++; maxInFlight = Math.max(maxInFlight, inFlight);
    // Later sends resolve faster: an unserialized writer would reorder.
    await new Promise((r) => setTimeout(r, 30 - sent.length * 10));
    sent.push(d); inFlight--;
  });
  write("a"); write("b"); write("c");
  await new Promise((r) => setTimeout(r, 120));
  assert.equal(sent.join(""), "abc");
  assert.deepEqual(sent, ["a", "bc"]);
  assert.equal(maxInFlight, 1);
});

test("a failed send does not stop later writes", async () => {
  const sent: string[] = [];
  let first = true;
  const write = serialWriter(async (d) => { if (first) { first = false; throw new Error("boom"); } sent.push(d); });
  write("x");
  await new Promise((r) => setTimeout(r, 10));
  write("y");
  await new Promise((r) => setTimeout(r, 10));
  assert.deepEqual(sent, ["y"]);
});
