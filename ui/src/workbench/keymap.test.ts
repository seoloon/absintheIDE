import { test } from "node:test";
import assert from "node:assert/strict";
import { BINDINGS, matchShortcut, shortcutLabel, terminalKeeps } from "./keymap.ts";

const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean; code: string }> = {}) => ({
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

test("new_terminal_follows_the_physical_key_left_of_1", () => {
  // AZERTY: the key left of 1 is « ² » (code Backquote); the backtick itself needs AltGr.
  assert.equal(matchShortcut(key("²", { ctrlKey: true, code: "Backquote" }), false), "newTerminal");
  assert.equal(matchShortcut(key("`", { ctrlKey: true, code: "Backquote" }), false), "newTerminal", "QWERTY");
  assert.equal(matchShortcut(key("`", { ctrlKey: true, code: "Backquote" }), true), "newTerminal", "macOS: Ctrl, not Cmd");
  // AltGr+è (AZERTY 7) types a backtick with Ctrl+Alt: not the shortcut.
  assert.equal(matchShortcut(key("`", { ctrlKey: true, altKey: true, code: "Digit7" }), false), null);
});

test("labels_follow_platform_and_layout", () => {
  assert.equal(shortcutLabel("save", false), "Ctrl+S");
  assert.equal(shortcutLabel("save", true), "⌘S");
  assert.equal(shortcutLabel("newWindow", false), "Ctrl+Maj+N");
  assert.equal(shortcutLabel("newWindow", true), "⇧⌘N");
  assert.equal(shortcutLabel("nextTab", false), "Ctrl+Tab");
  assert.equal(shortcutLabel("newTerminal", false), "Ctrl+`");
  assert.equal(shortcutLabel("newTerminal", false, new Map([["Backquote", "²"]])), "Ctrl+²");
  assert.equal(shortcutLabel("newTerminal", true), "⌃`");
  assert.equal(shortcutLabel("settings", false), "Ctrl+,");
});

test("every_binding_has_a_label_for_the_settings_list", () => {
  for (const b of BINDINGS) assert.ok(b.label.length > 0, b.id);
});
