import { test } from "node:test";
import assert from "node:assert/strict";
import { matchShortcut, terminalKeeps } from "./keymap.ts";

const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) => ({
  key: k, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...mods,
});

test("mod_s_is_save_on_both_platforms", () => {
  assert.equal(matchShortcut(key("s", { ctrlKey: true }), false), "save");
  assert.equal(matchShortcut(key("s", { metaKey: true }), true), "save");
});

test("ctrl_s_is_not_save_on_mac", () => {
  assert.equal(matchShortcut(key("s", { ctrlKey: true }), true), null);
});

test("ctrl_tab_is_next_tab_everywhere", () => {
  assert.equal(matchShortcut(key("Tab", { ctrlKey: true }), false), "nextTab");
  assert.equal(matchShortcut(key("Tab", { ctrlKey: true }), true), "nextTab");
  assert.equal(matchShortcut(key("Tab", { ctrlKey: true, shiftKey: true }), true), "prevTab");
});

test("shift_changes_the_shortcut", () => {
  assert.equal(matchShortcut(key("N", { ctrlKey: true, shiftKey: true }), false), "newWindow");
  assert.equal(matchShortcut(key("n", { ctrlKey: true }), false), null);
});

test("unknown_combination_is_null", () => {
  assert.equal(matchShortcut(key("q", { ctrlKey: true, altKey: true }), false), null);
  assert.equal(matchShortcut(key("s"), false), null);
});

test("mod_shift_v_opens_markdown_preview", () => {
  assert.equal(matchShortcut(key("V", { ctrlKey: true, shiftKey: true }), false), "preview");
  assert.equal(matchShortcut(key("v", { ctrlKey: true }), false), null, "plain paste stays paste");
});

test("mod_comma_opens_settings", () => {
  assert.equal(matchShortcut(key(",", { ctrlKey: true }), false), "settings");
  assert.equal(matchShortcut(key(",", { metaKey: true }), true), "settings");
});

test("terminal_keeps_ctrl_keys_shells_use_off_mac", () => {
  // Ctrl+W (delete word), Ctrl+O, Ctrl+S, Ctrl+F… belong to the shell; closing a tab must not kill it.
  for (const id of ["closeTab", "openProject", "save", "find", "settings", "preview", "newWindow"] as const) {
    assert.equal(terminalKeeps(id, false), true, id);
  }
  for (const id of ["nextTab", "prevTab", "newTerminal"] as const) assert.equal(terminalKeeps(id, false), false, id);
  // On macOS the shortcuts use Cmd, which shells do not receive.
  assert.equal(terminalKeeps("closeTab", true), false);
});
