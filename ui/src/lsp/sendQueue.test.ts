import { test } from "node:test";
import assert from "node:assert/strict";
import { sendQueue } from "./sendQueue.ts";

const tick = (ms = 0) => new Promise((r) => setTimeout(r, ms));

test("requests_wait_for_flush_and_keep_order", async () => {
  const sent: string[] = [];
  let inFlight = 0, maxInFlight = 0;
  let release!: () => void;
  let flushes = 0;
  const send = sendQueue(
    async (m) => {
      inFlight++; maxInFlight = Math.max(maxInFlight, inFlight);
      // Earlier messages take longer: an unserialized queue would reorder them.
      await tick(sent.length === 0 ? 20 : 1);
      sent.push(JSON.parse(m).tag); inFlight--;
    },
    () => { flushes++; return new Promise<void>((r) => { release = r; }); },
  );
  send(JSON.stringify({ jsonrpc: "2.0", method: "$/cancelRequest", params: {}, tag: "n1" }));
  send(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "textDocument/hover", params: {}, tag: "r1" }));
  send(JSON.stringify({ jsonrpc: "2.0", method: "initialized", params: {}, tag: "n2" }));
  await tick(40);
  assert.deepEqual(sent, ["n1"], "the request waits until local edits reach the core; what follows waits behind it");
  assert.equal(flushes, 1);
  release();
  await tick(40);
  assert.deepEqual(sent, ["n1", "r1", "n2"]);
  assert.equal(maxInFlight, 1);
  // An answer to a server request (id, no method) is not a request: no flush.
  send(JSON.stringify({ jsonrpc: "2.0", id: 7, error: { code: -32601, message: "x" }, tag: "a1" }));
  await tick(10);
  assert.deepEqual(sent, ["n1", "r1", "n2", "a1"]);
  assert.equal(flushes, 1);
});

test("a failed send does not stop the queue", async (t) => {
  const logged = t.mock.method(console, "error", () => {}); // the expected failure, not test noise
  const sent: string[] = [];
  let first = true;
  const send = sendQueue(async (m) => { if (first) { first = false; throw new Error("boom"); } sent.push(m); }, async () => {});
  send("{}");
  send('{"x":1}');
  await tick(10);
  assert.deepEqual(sent, ['{"x":1}']);
  assert.equal(logged.mock.callCount(), 1);
});
