import { test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";

// A real CodeMirror editor in a DOM: the keys go through its own event handling, as in the app.
const dom = new JSDOM("<!doctype html><body></body>");
const win = dom.window as unknown as Record<string, unknown>;
win.requestAnimationFrame = (f: () => void) => setTimeout(f, 0);
win.cancelAnimationFrame = (id: number) => clearTimeout(id);
Object.assign(globalThis, { window: dom.window, document: dom.window.document, MutationObserver: dom.window.MutationObserver, requestAnimationFrame: win.requestAnimationFrame, cancelAnimationFrame: win.cancelAnimationFrame });
const { EditorState } = await import("@codemirror/state");
const { EditorView, keymap } = await import("@codemirror/view");
const { editorShortcuts } = await import("./editorKeys.ts");
const { BINDINGS, setEffectiveBindings, windowLeaves } = await import("./keymap.ts");
const { effectiveBindings } = await import("./keybindings.ts");

type Mods = Partial<{ ctrlKey: boolean; shiftKey: boolean; altKey: boolean }>;

/** An editor whose IDE shortcuts and CodeMirror's own keys (as its keymaps have them) record what ran. */
function editor() {
  const ran: string[] = [];
  const cmd = (name: string) => () => { ran.push(name); return true; };
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc: "abc",
      extensions: [
        editorShortcuts({ save: cmd("save"), find: cmd("find"), selectAll: cmd("selectAll"), copy: cmd("copy"), toggleComment: cmd("comment") }),
        keymap.of([{ key: "Mod-s", run: cmd("cm:Mod-s") }, { key: "Mod-f", run: cmd("cm:Mod-f") }, { key: "Mod-a", run: cmd("cm:Mod-a") }, { key: "Shift-Mod-k", run: cmd("cm:deleteLine") }]),
      ],
    }),
  });
  /** Presses `key` (code `code`) in the editor: what ran, and whether the webview's own action was prevented. */
  const press = (key: string, code: string, mods: Mods = {}) => {
    ran.length = 0;
    const e = new dom.window.KeyboardEvent("keydown", { key, code, bubbles: true, cancelable: true, ...mods });
    view.contentDOM.dispatchEvent(e);
    return { ran: [...ran], prevented: e.defaultPrevented };
  };
  return { view, press };
}
const use = (user: Record<string, string>) => setEffectiveBindings(effectiveBindings(BINDINGS, user, false).bindings);

test("editor_shortcuts_follow_the_bindings_in_use", () => {
  const { view, press } = editor();
  try {
    use({});
    assert.deepEqual(press("s", "KeyS", { ctrlKey: true }), { ran: ["save"], prevented: true }, "the IDE's save, before CodeMirror's Mod-s");
    assert.deepEqual(press("!", "Slash", { ctrlKey: true }), { ran: ["comment"], prevented: true }, "AZERTY: the physical key");
    assert.deepEqual(press("c", "KeyC", { ctrlKey: true }), { ran: [], prevented: false }, "Ctrl+C unchanged: the webview's own copy");
    // (A browser sends « K » with its keyCode, which CodeMirror reads; jsdom has none: « k ».)
    assert.deepEqual(press("k", "KeyK", { ctrlKey: true, shiftKey: true }), { ran: ["cm:deleteLine"], prevented: true }, "CodeMirror keeps its other keys");

    // Moved: the new keys run the command, the old ones no longer do anything (CodeMirror's nor the webview's).
    use({ save: "Ctrl+Maj+S", copy: "Ctrl+Maj+C", selectAll: "" });
    assert.deepEqual(press("S", "KeyS", { ctrlKey: true, shiftKey: true }), { ran: ["save"], prevented: true });
    assert.deepEqual(press("s", "KeyS", { ctrlKey: true }), { ran: [], prevented: true }, "Ctrl+S: not CodeMirror's Mod-s either");
    assert.deepEqual(press("C", "KeyC", { ctrlKey: true, shiftKey: true }), { ran: ["copy"], prevented: true });
    assert.deepEqual(press("c", "KeyC", { ctrlKey: true }), { ran: [], prevented: true }, "Ctrl+C no longer copies");
    assert.deepEqual(press("a", "KeyA", { ctrlKey: true }), { ran: [], prevented: true }, "disabled: not CodeMirror's Mod-a");

    // A default key given to another command runs that one.
    use({ find: "", selectAll: "Ctrl+F" });
    assert.deepEqual(press("f", "KeyF", { ctrlKey: true }), { ran: ["selectAll"], prevented: true });
    // An IDE editor binding on a CodeMirror key wins over it (the conflict is reported in « Réglages »).
    use({ toggleComment: "Ctrl+Maj+K" });
    assert.deepEqual(press("K", "KeyK", { ctrlKey: true, shiftKey: true }), { ran: ["comment"], prevented: true });
  } finally {
    setEffectiveBindings(BINDINGS);
    view.destroy();
  }
});

test("the_window_leaves_an_editor_its_save_and_find_and_a_list_its_shift_f10", () => {
  const at = (...inside: string[]) => ({ closest: (sel: string) => (sel.split(",").some((s) => inside.includes(s)) ? {} : null) });
  const key = (k: string, mods: Mods = {}) => ({ key: k, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...mods });
  try {
    assert.equal(windowLeaves("save", key("s", { ctrlKey: true }), at(".cm-content"), false), true, "the editor saves itself");
    assert.equal(windowLeaves("save", key("s", { ctrlKey: true }), at(), false), false);
    assert.equal(windowLeaves("palette", key("k", { ctrlKey: true }), at(".cm-content"), false), false);
    assert.equal(windowLeaves("debugStart", key("F5"), at("[data-keys-recorder]"), false), true, "recording keys");
    assert.equal(windowLeaves("runTask", key("F10", { shiftKey: true }), at('[role="tree"]'), false), true, "a list's context menu");
    use({ runTask: "Ctrl+F10" });
    assert.equal(windowLeaves("runTask", key("F10", { ctrlKey: true }), at('[role="tree"]'), false), false, "moved: no context menu key any more");
  } finally {
    setEffectiveBindings(BINDINGS);
  }
});

test("a_codemirror_panel_field_leaves_save_and_find_to_the_window", async () => {
  // The in-file search field is inside `.cm-editor` but not in its content: the editor's key handler never sees its
  // keys, so the window must save (Ctrl+F then Ctrl+S did nothing).
  const { openSearchPanel, search } = await import("@codemirror/search");
  const ran: string[] = [];
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({ doc: "abc", extensions: [search({ top: true }), editorShortcuts({ save: () => ran.push("save"), find: () => ran.push("find") })] }),
  });
  try {
    setEffectiveBindings(BINDINGS);
    openSearchPanel(view);
    const field = view.dom.querySelector(".cm-panel input") as HTMLElement;
    assert.ok(field, "the search panel's field");
    const e = new dom.window.KeyboardEvent("keydown", { key: "s", code: "KeyS", ctrlKey: true, bubbles: true, cancelable: true });
    field.dispatchEvent(e);
    assert.deepEqual(ran, [], "the editor's handler does not run for a panel field");
    const ctrl = (k: string) => ({ key: k, ctrlKey: true, metaKey: false, shiftKey: false, altKey: false });
    assert.equal(windowLeaves("save", ctrl("s"), field, false), false, "so the window saves");
    assert.equal(windowLeaves("find", ctrl("f"), field, false), false);
    assert.equal(windowLeaves("save", ctrl("s"), view.contentDOM, false), true, "the text itself: the editor saves");
  } finally {
    view.destroy();
  }
});
