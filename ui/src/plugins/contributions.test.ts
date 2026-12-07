import { test } from "node:test";
import assert from "node:assert/strict";
import { BINDINGS } from "../workbench/keymap.ts";
import { effectiveBindings } from "../workbench/keybindings.ts";
import { menuCommands, panelShortcut, pluginBindings, snippetBody, toChanges, type Merged } from "./contributions.ts";

const merged = {
  commands: [{ plugin: "a.b", item: { id: "a.b.go", title: "Go", terminal: null, wasm: true } }],
  keybindings: [
    { plugin: "a.b", item: { command: "a.b.go", key: "F8" } },
    { plugin: "a.b", item: { command: "a.b.go", key: "Ctrl+S" } },
    { plugin: "a.b", item: { command: "a.b.go", key: "Ctrl+Alt+E" } },
  ],
  menus: [
    { plugin: "a.b", item: { where: "editor", command: "a.b.go", when: "language:lua" } },
    { plugin: "a.b", item: { where: "explorer", command: "a.b.go", when: null } },
  ],
} as unknown as Merged;

test("a built-in shortcut wins, AltGr is refused, the rest is bound", () => {
  const { bindings, problems } = pluginBindings(merged, BINDINGS, {}, false);
  assert.deepEqual(bindings.map((b) => b.command), ["a.b.go"]);
  assert.equal(problems.length, 2);
  assert.match(problems.join("\n"), /Enregistrer/);
  assert.match(problems.join("\n"), /AltGr/);
});

test("the user's keybindings.json moves or disables a plugin's shortcut", () => {
  assert.equal(pluginBindings(merged, BINDINGS, { "plugin.a.b.go": "" }, false).bindings.length, 0);
  assert.equal(pluginBindings(merged, BINDINGS, { "plugin.a.b.go": "F4" }, false).bindings[0].combo.key, "f4");
  assert.deepEqual(effectiveBindings(BINDINGS, { "plugin.a.b.go": "F4" }, false).errors, []);
});

test("menu entries follow their place and language", () => {
  assert.equal(menuCommands(merged, "editor", "lua").length, 1);
  assert.equal(menuCommands(merged, "editor", "rust").length, 0);
  assert.equal(menuCommands(merged, "explorer", undefined).length, 1);
});

test("a VS Code snippet body is written the way CodeMirror reads it", () => {
  assert.equal(snippetBody("for ${1:i} in $2 do\n\t$0\nend"), "for ${1:i} in ${2} do\n\t${}\nend");
});

test("positions of a plugin's edit are clamped to the document", () => {
  const lines = ["ab", "cde"];
  const doc = { lines: 2, line: (n: number) => ({ from: n === 1 ? 0 : 3, to: n === 1 ? 2 : 6, text: lines[n - 1] }), length: 6 };
  assert.deepEqual(toChanges(doc, [{ startLine: 1, startCharacter: 1, endLine: 9, endCharacter: 9, text: "x" }]), [{ from: 4, to: 6, insert: "x" }]);
});

test("a panel can ask to move around, never to run anything", () => {
  const ctrl = { ctrlKey: true, metaKey: false, shiftKey: false, altKey: false };
  assert.equal(panelShortcut({ ...ctrl, key: "k", code: "KeyK" }, false), "palette");
  assert.equal(panelShortcut({ ...ctrl, key: "F5", code: "F5" }, false), null);
  assert.equal(panelShortcut({ ...ctrl, ctrlKey: false, key: "F5", code: "F5" }, false), null);
  assert.equal(panelShortcut({ ...ctrl, key: "`", code: "Backquote" }, false), null);
  assert.equal(panelShortcut(null, false), null);
});

test("a plugin never takes the editor's own keys", () => {
  const only = { ...merged, keybindings: [{ plugin: "a.b", item: { command: "a.b.go", key: "Ctrl+Z" } }] } as Merged;
  const { bindings, problems } = pluginBindings(only, BINDINGS, {}, false);
  assert.equal(bindings.length, 0);
  assert.match(problems[0], /Annuler/);
});
