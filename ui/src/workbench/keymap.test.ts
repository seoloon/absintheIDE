import { test } from "node:test";
import assert from "node:assert/strict";
import { BINDINGS, CONTEXT_MENU_OWNERS, keepsShiftF10, matchShortcut, shortcutLabel, terminalKeeps } from "./keymap.ts";

const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean; code: string; keyCode: number }> = {}) => ({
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
  for (const id of ["nextTab", "prevTab", "newTerminal", "cargoBuild", "gitPanel"] as const) assert.equal(terminalKeeps(id, false), false, id);
  // The Agents panel: shells do not use Ctrl+Maj+A (preflight F24). « Demander à l’agent » stays the shell's.
  assert.equal(terminalKeeps("agentsDashboard", false), false);
  assert.equal(terminalKeeps("askAgent", false), true);
  // On macOS the shortcuts use Cmd, which shells do not receive.
  assert.equal(terminalKeeps("closeTab", true), false);
});

test("search_panel_is_ctrl_shift_f_and_its_options_alt_letters", () => {
  assert.equal(matchShortcut(key("F", { ctrlKey: true, shiftKey: true }), false), "searchPanel");
  assert.equal(shortcutLabel("searchPanel", false), "Ctrl+Maj+F");
  assert.equal(matchShortcut(key("f", { ctrlKey: true }), false), "find", "Ctrl+F stays the file's search");
  assert.equal(matchShortcut(key("F", { shiftKey: true, altKey: true }), false, "editor"), "format", "Maj+Alt+F stays format");
  assert.equal(matchShortcut(key("c", { altKey: true }), false, "editor"), "searchCase");
  assert.equal(matchShortcut(key("w", { altKey: true }), false, "editor"), "searchWord");
  assert.equal(matchShortcut(key("r", { altKey: true }), false, "editor"), "searchRegex");
  assert.equal(matchShortcut(key("c", { altKey: true }), false), null, "only in the panel's fields");
  assert.equal(shortcutLabel("searchRegex", false), "Alt+R");
  assert.equal(terminalKeeps("searchPanel", false), false);
});

test("option_letter_on_mac_is_the_letter_s_key", () => {
  // Option changes the character on macOS (Option+C is « ç », Option+Maj+F « Ï »): the key decides there.
  assert.equal(matchShortcut(key("ç", { altKey: true, code: "KeyC", keyCode: 67 }), true, "editor"), "searchCase");
  assert.equal(matchShortcut(key("Ï", { altKey: true, shiftKey: true, code: "KeyF", keyCode: 70 }), true, "editor"), "format");
  assert.equal(matchShortcut(key("ç", { altKey: true, code: "KeyC", keyCode: 67 }), false, "editor"), null, "elsewhere the character decides (AltGr layouts)");
  // AZERTY: the W key sits where QWERTY has Z (code KeyZ), the Z key where QWERTY has W (code KeyW).
  assert.equal(matchShortcut(key("‹", { altKey: true, code: "KeyZ", keyCode: 87 }), true, "editor"), "searchWord", "⌥W is the W key of the layout");
  assert.notEqual(matchShortcut(key("Å", { altKey: true, code: "KeyW", keyCode: 90 }), true, "editor"), "searchWord", "⌥Z is not whole word");
});

test("git_panel_is_ctrl_shift_g", () => {
  assert.equal(matchShortcut(key("G", { ctrlKey: true, shiftKey: true }), false), "gitPanel");
  assert.equal(shortcutLabel("gitPanel", false), "Ctrl+Maj+G");
  assert.equal(matchShortcut(key("Enter", { ctrlKey: true }), false, "editor"), "commit", "in the commit message field");
  assert.equal(matchShortcut(key("Enter", { ctrlKey: true }), false), null, "not a window shortcut");
  assert.equal(matchShortcut(key("H", { ctrlKey: true, shiftKey: true }), false), "gitHistory");
  assert.equal(shortcutLabel("gitHistory", false), "Ctrl+Maj+H");
  assert.equal(terminalKeeps("gitHistory", false), false, "global, even in a terminal");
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

test("language_server_shortcuts_belong_to_the_editor", () => {
  // Handled by the code editor: the window must not swallow them.
  assert.equal(matchShortcut(key("F12"), false), null);
  assert.equal(matchShortcut(key(" ", { ctrlKey: true }), false), null);
  assert.equal(matchShortcut(key(" ", { ctrlKey: true }), false, "editor"), "completion");
  assert.equal(matchShortcut(key(" ", { ctrlKey: true, shiftKey: true }), false, "editor"), "signature");
  assert.equal(matchShortcut(key("F12"), false, "editor"), "definition");
  assert.equal(matchShortcut(key("F12", { shiftKey: true }), false, "editor"), "references");
  assert.equal(matchShortcut(key("F", { shiftKey: true, altKey: true }), false, "editor"), "format");
  assert.equal(shortcutLabel("format", false), "Maj+Alt+F");
  assert.equal(shortcutLabel("references", false), "Maj+F12");
  assert.equal(shortcutLabel("completion", false), "Ctrl+Espace");
  assert.equal(shortcutLabel("signature", false), "Ctrl+Maj+Espace");
  // Rename and quick fix: F2 and Alt+Enter (neither AltGr nor Shift on AZERTY).
  assert.equal(matchShortcut(key("F2"), false), null);
  assert.equal(matchShortcut(key("Enter", { altKey: true }), false), null);
  assert.equal(matchShortcut(key("F2"), false, "editor"), "rename");
  assert.equal(matchShortcut(key("Enter", { altKey: true }), false, "editor"), "quickFix");
  assert.equal(shortcutLabel("rename", false), "F2");
  assert.equal(shortcutLabel("quickFix", false), "Alt+Entrée");
});

test("toggle_comment_follows_the_physical_slash_key", () => {
  // AZERTY: that key types « ! » (« / » would need Maj+:); QWERTY: « / ». The editor matches it, the window never does.
  assert.equal(matchShortcut(key("!", { ctrlKey: true, code: "Slash" }), false, "editor"), "toggleComment");
  assert.equal(matchShortcut(key("/", { ctrlKey: true, code: "Slash" }), false, "editor"), "toggleComment", "QWERTY");
  assert.equal(matchShortcut(key("/", { metaKey: true, code: "Slash" }), true, "editor"), "toggleComment", "macOS: Cmd");
  assert.equal(matchShortcut(key("/", { ctrlKey: true, shiftKey: true, code: "Period" }), false, "editor"), null, "AZERTY Ctrl+Maj+: is not it");
  assert.equal(matchShortcut(key("!", { ctrlKey: true, code: "Slash" }), false), null, "not a window shortcut");
  assert.equal(shortcutLabel("toggleComment", false, new Map([["Slash", "!"]])), "Ctrl+!", "label from the AZERTY layout");
  assert.equal(shortcutLabel("toggleComment", false), "Ctrl+/");
});

test("ctrl_f9_builds_with_cargo", () => {
  // A function key: the same on every layout, no AltGr.
  assert.equal(matchShortcut(key("F9", { ctrlKey: true, code: "F9" }), false), "cargoBuild");
  assert.equal(matchShortcut(key("F9", { metaKey: true, code: "F9" }), true), "cargoBuild");
  assert.equal(matchShortcut(key("F9", { code: "F9" }), false), null, "F9 alone is the debugger's (Task 10)");
  assert.equal(shortcutLabel("cargoBuild", false), "Ctrl+F9");
});

test("debugging_keys_are_the_window_s_and_f9_the_editor_s", () => {
  assert.equal(matchShortcut(key("F5"), false), "debugStart");
  assert.equal(matchShortcut(key("F5", { shiftKey: true }), false), "debugStop");
  assert.equal(matchShortcut(key("F5", { ctrlKey: true }), false), "debugRun");
  assert.equal(matchShortcut(key("F5", { ctrlKey: true }), true), "debugRun", "macOS too: Ctrl+F5");
  assert.equal(matchShortcut(key("F6"), false), "debugPause");
  assert.equal(matchShortcut(key("F10"), false), "stepOver");
  assert.equal(matchShortcut(key("F11"), false), "stepInto");
  assert.equal(matchShortcut(key("F11", { shiftKey: true }), false), "stepOut");
  // F9 toggles a breakpoint in the focused editor (Ctrl+F9 stays Cargo's).
  assert.equal(matchShortcut(key("F9", { code: "F9" }), false, "editor"), "toggleBreakpoint");
  assert.equal(shortcutLabel("debugStop", false), "Maj+F5");
  assert.equal(shortcutLabel("stepOut", true), "⇧F11");
  // A focused terminal does not keep them.
  for (const id of ["debugStart", "debugRun", "debugStop", "debugPause", "stepOver", "stepInto", "stepOut"] as const) assert.equal(terminalKeeps(id, false), false, id);
});

test("no_two_bindings_share_a_key", () => {
  const seen = new Map<string, string>();
  for (const b of BINDINGS) {
    const k = [b.scope, b.code ?? b.key.toLowerCase(), b.mod, b.ctrl, b.shift, b.alt].join("|");
    assert.equal(seen.get(k), undefined, `${b.id} = ${seen.get(k)}`);
    seen.set(k, b.id);
  }
});

test("f7_moves_between_diff_blocks", () => {
  assert.equal(matchShortcut(key("F7"), false, "editor"), "nextChange");
  assert.equal(matchShortcut(key("F7", { shiftKey: true }), false, "editor"), "prevChange");
  assert.equal(matchShortcut(key("F7"), false), null, "the diff's own, not the window's");
  assert.equal(shortcutLabel("prevChange", false), "Maj+F7");
});

test("run_task_is_shift_f10_and_stop_is_ctrl_f2", () => {
  assert.equal(matchShortcut(key("F10", { shiftKey: true }), false), "runTask");
  assert.equal(matchShortcut(key("F10"), false), "stepOver", "F10 alone still steps");
  assert.equal(matchShortcut(key("F2", { ctrlKey: true }), false), "stopTask");
  assert.equal(matchShortcut(key("F2"), false), null, "F2 alone is the editor's rename");
  assert.equal(shortcutLabel("runTask", false), "Maj+F10");
  assert.equal(shortcutLabel("stopTask", false), "Ctrl+F2");
  assert.equal(terminalKeeps("runTask", false), false, "global, even in a terminal");
  assert.equal(terminalKeeps("stopTask", false), false);
});

test("shift_f10_stays_the_context_menu_of_lists_trees_and_fields", () => {
  // A fake element: `closest` answers for the selectors it is inside of.
  const inside = (...matches: string[]) => ({ closest: (sel: string) => (sel.split(",").some((s) => matches.includes(s)) ? {} : null) });
  assert.equal(keepsShiftF10(inside('[role="tree"]')), true, "the explorer");
  assert.equal(keepsShiftF10(inside("input")), true, "a field");
  assert.equal(keepsShiftF10(inside('[contenteditable="true"]')), true, "a code editor");
  assert.equal(keepsShiftF10(inside("textarea", ".xterm")), false, "a terminal's hidden field: the task key wins");
  assert.equal(keepsShiftF10(inside()), false, "a button, the window");
  assert.equal(keepsShiftF10(null), false);
  assert.ok(CONTEXT_MENU_OWNERS.includes('[role="listbox"]'));
});

test("palette_shortcuts_are_ctrl_k_p_shift_p_and_g", () => {
  assert.equal(matchShortcut(key("k", { ctrlKey: true }), false), "palette");
  assert.equal(matchShortcut(key("p", { ctrlKey: true }), false), "quickOpen");
  assert.equal(matchShortcut(key("P", { ctrlKey: true, shiftKey: true }), false), "commands");
  assert.equal(matchShortcut(key("g", { ctrlKey: true }), false), "goToLine", "the window's, before CodeMirror's « occurrence suivante » (F3)");
  assert.equal(matchShortcut(key("G", { ctrlKey: true, shiftKey: true }), false), "gitPanel");
  assert.equal(matchShortcut(key("k", { metaKey: true }), true), "palette");
  assert.equal(shortcutLabel("palette", false), "Ctrl+K");
  assert.equal(shortcutLabel("commands", false), "Ctrl+Maj+P");
  // A focused terminal: the shell keeps Ctrl+K (kill line), Ctrl+P (history) and Ctrl+G; the commands stay reachable.
  for (const id of ["palette", "quickOpen", "goToLine"] as const) assert.equal(terminalKeeps(id, false), true, id);
  for (const id of ["commands", "searchPanel", "gitPanel", "runTask", "stopTask"] as const) assert.equal(terminalKeeps(id, false), false, id);
});

test("ctrl_shift_j_is_the_dependencies_panel", () => {
  // D is kept for « Bases de données » (phase 5); J is a letter on every layout, no AltGr.
  assert.equal(matchShortcut(key("J", { ctrlKey: true, shiftKey: true }), false), "depsPanel");
  assert.equal(matchShortcut(key("J", { metaKey: true, shiftKey: true }), true), "depsPanel");
  assert.equal(matchShortcut(key("D", { ctrlKey: true, shiftKey: true }), false), "dbPanel", "D is « Bases de données »");
  assert.equal(shortcutLabel("depsPanel", false), "Ctrl+Maj+J");
});

test("ctrl_shift_o_is_the_docker_panel", () => {
  assert.equal(matchShortcut(key("O", { ctrlKey: true, shiftKey: true }), false), "dockerPanel");
  assert.equal(shortcutLabel("dockerPanel", false), "Ctrl+Maj+O");
});

test("ctrl_shift_d_is_the_databases_panel", () => {
  assert.equal(shortcutLabel("dbPanel", false), "Ctrl+Maj+D");
});
