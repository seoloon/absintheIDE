import { test } from "node:test";
import assert from "node:assert/strict";
import { BINDINGS, comboLabel, matchShortcut, setEffectiveBindings, shortcutLabel, terminalKeeps, type Binding, type ShortcutId } from "./keymap.ts";
import { effectiveBindings, formatCombo, parseCombo, recordCombo, type Combo } from "./keybindings.ts";

const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean; code: string }> = {}) => ({
  key: k, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...mods,
});
const combo = (text: string, isMac = false): Combo => {
  const c = parseCombo(text, isMac);
  assert.equal(typeof c, "object", `${text}: ${String(c)}`);
  return c as Combo;
};
const sorted = <T extends { id: string }>(l: T[]) => [...l].sort((a, b) => a.id.localeCompare(b.id));

test("conflicts_and_altgr_are_reported", () => {
  assert.deepEqual(effectiveBindings(BINDINGS, {}, false).conflicts, [], "the defaults have none");
  assert.deepEqual(effectiveBindings(BINDINGS, {}, true).conflicts, [], "nor on macOS");
  // A key CodeMirror keeps in the editor (Shift-Mod-k: delete the line), which a window shortcut would take.
  assert.deepEqual(effectiveBindings(BINDINGS, { palette: "Ctrl+Maj+K" }, false).conflicts, [{ id: "palette", with: "Supprimer la ligne (éditeur)" }]);
  // Two of ours: both are reported, each with the other's name.
  assert.deepEqual(sorted(effectiveBindings(BINDINGS, { palette: "Ctrl+P" }, false).conflicts), [
    { id: "palette", with: "Aller au fichier" },
    { id: "quickOpen", with: "Rechercher ou lancer une commande" },
  ]);
  // A window shortcut is taken before the editor's: Alt+Entrée would never reach « Afficher les corrections ».
  assert.deepEqual(sorted(effectiveBindings(BINDINGS, { palette: "Alt+Entrée" }, false).conflicts).map((c) => c.id), ["palette", "quickFix"]);
  // The editor and a terminal never have the focus together: the same keys are no conflict.
  const withTerminal: Binding[] = [...BINDINGS, { id: "terminalSuggest" as ShortcutId, label: "Suggestions du terminal", key: " ", display: "Espace", ctrl: true, scope: "terminal" }];
  assert.deepEqual(effectiveBindings(withTerminal, {}, false).conflicts, []);
  // Ctrl+Alt is AltGr on Windows: refused, with why, and the default stays.
  const altGr = effectiveBindings(BINDINGS, { palette: "Ctrl+Alt+K" }, false);
  assert.equal(altGr.bindings.find((b) => b.id === "palette")!.key, "k");
  assert.equal(altGr.errors.length, 1);
  assert.match(altGr.errors[0], /AltGr/);
  assert.match(String(parseCombo("Ctrl+Alt+K", false)), /AltGr/);
  assert.equal(typeof parseCombo("Ctrl+Alt+K", true), "object", "macOS: Ctrl+Option is no AltGr");
  // Recorded: letters by character (AZERTY's A is on QWERTY's Q), the rest by its physical key (AltGr elsewhere).
  assert.equal(recordCombo(key("a", { ctrlKey: true, shiftKey: true, code: "KeyQ" }), false), "Ctrl+Maj+A");
  assert.equal(recordCombo(key("²", { ctrlKey: true, code: "Backquote" }), false), "Ctrl+[Backquote]");
  assert.equal(recordCombo(key("&", { ctrlKey: true, code: "Digit1" }), false), "Ctrl+[Digit1]");
  assert.equal(recordCombo(key("F5", { shiftKey: true, code: "F5" }), false), "Maj+F5");
  assert.equal(recordCombo(key("Enter", { altKey: true, code: "Enter" }), false), "Alt+Entrée");
  assert.equal(recordCombo(key("k", { metaKey: true, code: "KeyK" }), true), "Cmd+K");
  assert.match(String(parseCombo(recordCombo(key("k", { ctrlKey: true, altKey: true, code: "KeyK" }), false), false)), /AltGr/);
});

test("user_override_and_disable", () => {
  try {
    const r = effectiveBindings(BINDINGS, { palette: "Ctrl+Maj+J", quickOpen: "", nope: "Ctrl+B", goToLine: "Ctrl+" }, false);
    assert.equal(r.errors.length, 2, r.errors.join("\n"));
    assert.ok(r.errors.some((e) => e.includes("nope")), "an unknown command");
    assert.ok(r.errors.some((e) => e.includes("goToLine")), "an unreadable combination");
    setEffectiveBindings(r.bindings);
    assert.equal(matchShortcut(key("J", { ctrlKey: true, shiftKey: true }), false), "palette");
    assert.equal(matchShortcut(key("k", { ctrlKey: true }), false), null, "the old keys are free");
    assert.equal(shortcutLabel("palette", false), "Ctrl+Maj+J");
    assert.equal(matchShortcut(key("p", { ctrlKey: true }), false), null, "disabled");
    assert.equal(shortcutLabel("quickOpen", false), "", "disabled: no keys shown");
    assert.equal(matchShortcut(key("g", { ctrlKey: true }), false), "goToLine", "unreadable: the default stays");
    // A focused terminal keeps a shell's keys (Ctrl and a character); a moved shortcut is judged by its new keys.
    assert.equal(terminalKeeps("palette", false), false, "Ctrl+Maj+J is no shell key");
    assert.equal(terminalKeeps("save", false), true, "Ctrl+S: still the shell's");
    setEffectiveBindings(effectiveBindings(BINDINGS, { gitPanel: "Ctrl+B" }, false).bindings);
    assert.equal(terminalKeeps("gitPanel", false), true, "Ctrl+B: the shell's");
    // macOS: Cmd.
    setEffectiveBindings(effectiveBindings(BINDINGS, { palette: "Cmd+Maj+J" }, true).bindings);
    assert.equal(matchShortcut(key("J", { metaKey: true, shiftKey: true }), true), "palette");
    assert.equal(shortcutLabel("palette", true), "⇧⌘J");
  } finally {
    setEffectiveBindings(BINDINGS);
  }
});

test("parse_and_format_roundtrip_fr_en", () => {
  for (const isMac of [false, true]) {
    for (const b of BINDINGS) {
      const text = formatCombo(b, isMac);
      const back = combo(text, isMac);
      assert.equal(comboLabel(back, isMac), comboLabel(b, isMac), `${b.id}: ${text}`);
      assert.equal(formatCombo(back, isMac), text, `${b.id}: ${text}`);
    }
  }
  assert.deepEqual(combo("Ctrl+Shift+K"), combo("Ctrl+Maj+K"));
  assert.deepEqual(combo("alt+enter"), combo("Alt+Entrée"));
  assert.deepEqual(combo("Ctrl+Space"), combo("Ctrl+Espace"));
  assert.deepEqual(combo("Shift+Escape"), combo("Maj+Échap"));
  assert.deepEqual(combo("shift+f7"), combo("Maj+F7"));
  assert.equal(formatCombo(combo("ctrl+shift+k"), false), "Ctrl+Maj+K");
  assert.equal(formatCombo(combo("Ctrl+[Backquote]"), false), "Ctrl+[Backquote]");
  assert.equal(comboLabel(combo("Ctrl+[Backquote]"), false, new Map([["Backquote", "²"]])), "Ctrl+²");
  assert.equal(formatCombo(combo("Command+K", true), true), "Cmd+K");
  assert.equal(comboLabel(combo("Ctrl+K", true), true), "⌃K", "macOS: Ctrl is Control");
  for (const bad of ["", "Ctrl+Maj", "Ctrl+Toto", "Ctrl++", "Hyper+K", "[Nope"]) assert.equal(typeof parseCombo(bad, false), "string", bad);
});
