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

test("a failed send does not stop later writes", async (t) => {
  const logged = t.mock.method(console, "error", () => {}); // the expected failure, not test noise
  const sent: string[] = [];
  let first = true;
  const write = serialWriter(async (d) => { if (first) { first = false; throw new Error("boom"); } sent.push(d); });
  write("x");
  await new Promise((r) => setTimeout(r, 10));
  write("y");
  await new Promise((r) => setTimeout(r, 10));
  assert.deepEqual(sent, ["y"]);
  assert.equal(logged.mock.callCount(), 1);
});

test("an accepted suggestion keeps its place among the typed keys", async () => {
  const sent: [string, boolean][] = [];
  const write = serialWriter(async (d, accept) => { await new Promise((r) => setTimeout(r, 5)); sent.push([d, accept]); });
  // `cargo t`, Tab (accept « est »), then a space and Enter typed at once.
  write("t"); write("est", true); write(" "); write("\r");
  await new Promise((r) => setTimeout(r, 60));
  assert.deepEqual(sent, [["t", false], ["est", true], [" \r", false]]);
});
