import { test } from "node:test";
import assert from "node:assert/strict";
import { commands, getCommand, registerCommand, type Ctx } from "./registry.ts";

const ids = (ctx: Ctx) => commands(ctx).filter((c) => c.id.startsWith("t.")).map((c) => c.id);

test("when_filters_by_context", () => {
  const offRust = registerCommand({ id: "t.rust", title: "Rust seulement", category: "Test", when: (c) => c.language === "rust", run: () => {} });
  const offAll = registerCommand({ id: "t.all", title: "Partout", category: "Test", run: () => {} });
  const offSel = registerCommand({ id: "t.sel", title: "Sur une sélection", category: "Test", when: (c) => Boolean(c.selection?.text), run: () => {} });
  assert.deepEqual(ids({ windowLabel: "w", language: "rust" }), ["t.rust", "t.all"]);
  assert.deepEqual(ids({ windowLabel: "w", language: "typescript", selection: { from: 0, to: 2, text: "ab" } }), ["t.all", "t.sel"]);
  offRust();
  assert.deepEqual(ids({ windowLabel: "w", language: "rust" }), ["t.all"]);
  assert.equal(getCommand("t.rust"), undefined);
  offAll();
  offSel();
});

test("registering_an_id_again_replaces_it", () => {
  const first = registerCommand({ id: "t.x", title: "Avant", category: "Test", run: () => {} });
  const second = registerCommand({ id: "t.x", title: "Après", category: "Test", run: () => {} });
  assert.equal(getCommand("t.x")?.title, "Après");
  first(); // the replaced registration's removal leaves the new one
  assert.equal(getCommand("t.x")?.title, "Après");
  second();
  assert.equal(getCommand("t.x"), undefined);
});
