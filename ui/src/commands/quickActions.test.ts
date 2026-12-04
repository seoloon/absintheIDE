import { test } from "node:test";
import assert from "node:assert/strict";
import { EditorState, Text, type TransactionSpec } from "@codemirror/state";
import { Chunk } from "@codemirror/merge";
import type { EditorView } from "@codemirror/view";
import type { EditorCommands } from "../editor/commands.ts";
import type { ProjectProfile } from "../lib/core.ts";
import { conflictField } from "../git/conflicts.ts";
import { contextCommands, packageScriptAt, setQuickWindow } from "./quickActions.ts";
import type { Ctx } from "./registry.ts";
import { setDepsView, type Dependency } from "../deps/depsStore.ts";

/** An editor on `doc` with the cursor at `pos` (or `pos..to` selected): its state, and dispatch. */
function editor(doc: string, pos: number, to = pos, hunk?: EditorCommands["hunk"]): EditorCommands {
  let state = EditorState.create({ doc, selection: { anchor: pos, head: to }, extensions: [conflictField] });
  const view = { get state() { return state; }, dispatch: (spec: TransactionSpec) => { state = state.update(spec).state; } } as unknown as EditorView;
  return { save: () => {}, find: () => {}, lsp: () => {}, slintPreview: () => {}, servers: [], view, hunk };
}
const titles = (ctx: Ctx) => contextCommands(ctx).map((c) => c.title);
const profile = { scripts: [{ id: "npm:ui:test", label: "pnpm test", command: "pnpm run test", cwd: "ui", source: "packageJson" }] } as unknown as ProjectProfile;
const workspace = { id: 1, name: "p", root: "D:\\p" };

test("git_hunk_and_package_script_actions", async () => {
  // A script of package.json: « Exécuter le script », when the project knows it.
  const pkg = '{\n  "name": "ui",\n  "scripts": {\n    "dev": "vite --port {1420}",\n    "test": "node --test"\n  },\n  "dependencies": {\n    "react": "19"\n  }\n}\n';
  const on = (s: string) => pkg.indexOf(s) + 2;
  assert.equal(packageScriptAt(pkg, on('"test"')), "test");
  assert.equal(packageScriptAt(pkg, on('"dev"')), "dev", "braces inside a command");
  assert.equal(packageScriptAt(pkg, on('"react"')), null, "a dependency");
  assert.equal(packageScriptAt(pkg, on('"name"')), null);
  const file = "D:\\p\\ui\\package.json";
  const ran: string[] = [];
  const off = setQuickWindow({ runTask: (id) => ran.push(id), compareWithClipboard: () => {}, updateDependency: () => {} });
  try {
    const script = { windowLabel: "w", workspace, file, profile, editor: editor(pkg, on('"test"')) };
    assert.deepEqual(titles(script), ["Exécuter le script"]);
    await contextCommands(script)[0].run(script);
    assert.deepEqual(ran, ["npm:ui:test"]);
    assert.deepEqual(titles({ ...script, editor: editor(pkg, on('"dev"')) }), [], "not detected in the project: not offered");
    assert.deepEqual(titles({ ...script, editor: editor(pkg, on('"react"')) }), []);
    assert.deepEqual(titles({ ...script, file: "D:\\p\\ui\\other.json" }), [], "only in a package.json");
  } finally {
    off();
  }

  // A modified Git block under the cursor: its three actions, run by the editor's panel.
  const ops: string[] = [];
  const hunk = Chunk.build(Text.of(["a"]), Text.of(["b"]))[0];
  const block = { windowLabel: "w", workspace, file: "D:\\p\\a.ts", gitHunk: hunk, editor: editor("b", 0, 0, (op) => ops.push(op)) };
  const actions = contextCommands(block);
  assert.deepEqual(actions.map((c) => c.title), ["Rejeter le bloc", "Indexer le bloc", "Afficher le diff"]);
  for (const c of actions) await c.run(block);
  assert.deepEqual(ops, ["discard", "stage", "diff"]);
  assert.deepEqual(titles({ ...block, gitHunk: undefined }), [], "nothing without a block");

  // A conflict: keep ours, theirs or both (in the editor, undoable).
  const conflict = "x\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> topic\n";
  const ed = editor(conflict, conflict.indexOf("ours"));
  const inConflict = { windowLabel: "w", file: "D:\\p\\a.ts", editor: ed };
  assert.deepEqual(titles(inConflict), ["Garder la nôtre", "Garder la leur", "Garder les deux"]);
  await contextCommands(inConflict)[1].run(inConflict);
  assert.equal(ed.view!.state.doc.toString(), "x\ntheirs\n");
  assert.deepEqual(titles({ ...inConflict, editor: editor(conflict, 0) }), [], "outside the conflict");

  // A selection: search the project for it, compare it with the clipboard.
  const sel = editor("let total = 1;", 4, 9);
  const selected = { windowLabel: "w", file: "D:\\p\\a.ts", editor: sel, selection: { from: 4, to: 9, text: "total" } };
  assert.deepEqual(titles(selected), ["Rechercher dans le projet", "Comparer avec le presse-papiers"]);
  assert.deepEqual(titles({ ...selected, selection: { from: 0, to: 14, text: "a\nb" } }), ["Comparer avec le presse-papiers"], "one line only for the search");
});

test("dependency_update_quick_action", async () => {
  const toml = '[package]\nname = "app"\n\n[dependencies]\njson = { package = "serde_json", version = "1.0" }\nitoa = "0.4"\n';
  const json: Dependency = {
    name: "serde_json", manager: "cargo", dir: "app", kind: "normal", requirement: "^1.0", resolved: "1.0.140", latest: "1.0.150", latestCompatible: "1.0.150",
    issues: [], rename: "json", inherited: false, target: null, registry: true,
  };
  const itoa: Dependency = { ...json, name: "itoa", rename: null, requirement: "^0.4", resolved: "0.4.8", latest: "0.4.8", latestCompatible: "0.4.8" };
  setDepsView({ sections: [{ manager: "cargo", dir: "app", manifest: "app/Cargo.toml", lockfile: "Cargo.lock", deps: [json, itoa], error: null, note: null, missing: null }], checking: false, checked: true });
  const asked: [string, string][] = [];
  const off = setQuickWindow({ runTask: () => {}, compareWithClipboard: () => {}, updateDependency: (d, to) => asked.push([d.name, to]) });
  try {
    const ctx = { windowLabel: "w", workspace, file: "D:\\p\\app\\Cargo.toml", editor: editor(toml, toml.indexOf("json") + 1) };
    assert.deepEqual(titles(ctx), ["Mettre à jour vers 1.0.150"]);
    await contextCommands(ctx)[0].run(ctx);
    assert.deepEqual(asked, [["serde_json", "1.0.150"]], "the crate, not the manifest's key");
    assert.deepEqual(titles({ ...ctx, editor: editor(toml, toml.indexOf("itoa") + 1) }), [], "up to date: not offered");
    assert.deepEqual(titles({ ...ctx, file: "D:\\p\\Cargo.toml" }), [], "another manifest");
  } finally {
    off();
    setDepsView({ sections: [], checking: false, checked: false });
  }
});
