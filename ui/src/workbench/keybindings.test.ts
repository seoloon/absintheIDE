import { test } from "node:test";
import assert from "node:assert/strict";
import { BINDINGS, comboKeys, comboLabel, matchShortcut, setEffectiveBindings, shortcutLabel, terminalKeeps, type ShortcutId } from "./keymap.ts";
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
  // One, chosen (preflight F21): « Demander à l’agent » takes CodeMirror's delete-line key.
  const chosen = [{ id: "askAgent", with: "Supprimer la ligne (éditeur)" }];
  assert.deepEqual(effectiveBindings(BINDINGS, {}, false).conflicts, chosen, "the defaults have only that one");
  assert.deepEqual(effectiveBindings(BINDINGS, {}, true).conflicts, chosen, "nor more on macOS");
  // A key CodeMirror keeps in the editor (Mod-d: select the next occurrence), which a window shortcut would take.
  assert.deepEqual(effectiveBindings(BINDINGS, { askAgent: "", palette: "Ctrl+D" }, false).conflicts, [{ id: "palette", with: "Sélectionner l’occurrence suivante (éditeur)" }]);
  // Two of ours: both are reported, each with the other's name.
  assert.deepEqual(sorted(effectiveBindings(BINDINGS, { askAgent: "", palette: "Ctrl+P" }, false).conflicts), [
    { id: "palette", with: "Aller au fichier" },
    { id: "quickOpen", with: "Rechercher ou lancer une commande" },
  ]);
  // A window shortcut is taken before the editor's: Alt+Entrée would never reach « Afficher les corrections ».
  assert.deepEqual(sorted(effectiveBindings(BINDINGS, { askAgent: "", palette: "Alt+Entrée" }, false).conflicts).map((c) => c.id), ["palette", "quickFix"]);
  // The editor and a terminal never have the focus together: the same keys are no conflict.
  const of = (id: ShortcutId) => BINDINGS.find((b) => b.id === id)!;
  assert.equal(formatCombo(of("terminalSuggest"), false), formatCombo(of("completion"), false), "Ctrl+Espace in both, no conflict (checked above)");
  assert.equal(matchShortcut(key(" ", { ctrlKey: true }), false, "terminal"), "terminalSuggest");
  assert.equal(matchShortcut(key(" ", { ctrlKey: true }), false, "window"), null, "never taken from the window");
  // CodeMirror's search keys (F3, Maj+F3) and Mod-Enter, which the commit message field (no code editor) shares.
  assert.deepEqual(effectiveBindings(BINDINGS, { askAgent: "", palette: "F3" }, false).conflicts, [{ id: "palette", with: "Occurrence suivante (éditeur)" }]);
  assert.deepEqual(effectiveBindings(BINDINGS, { askAgent: "", format: "Maj+F3" }, false).conflicts, [{ id: "format", with: "Occurrence précédente (éditeur)" }]);
  // A character and its physical key are one key: "Ctrl+/" against « Commenter la ligne » ([Slash]).
  assert.deepEqual(sorted(effectiveBindings(BINDINGS, { askAgent: "", format: "Ctrl+/" }, false).conflicts).map((c) => c.id), ["format", "toggleComment"]);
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

test("a_character_this_keyboard_types_only_with_shift_or_altgr_is_refused", () => {
  // AZERTY, without Maj: « ! » on QWERTY's Slash key, « : » on Period, « , » on KeyM, « à » on Digit0.
  const azerty = new Map([["Slash", "!"], ["Period", ":"], ["KeyM", ","], ["Digit0", "à"], ["KeyK", "k"]]);
  const r = effectiveBindings(BINDINGS, { palette: "Ctrl+@", format: "Ctrl+/", quickOpen: "Ctrl+!", goToLine: "Ctrl+[Slash]" }, false, azerty);
  assert.equal(r.errors.length, 2, r.errors.join("\n"));
  assert.match(r.errors.find((e) => e.includes("palette"))!, /Maj ou AltGr/);
  assert.match(r.errors.find((e) => e.includes("format"))!, /\[Slash\]/, "the physical key to write instead");
  assert.equal(r.bindings.find((b) => b.id === "quickOpen")!.key, "!", "typed without Maj here: kept");
  assert.equal(r.bindings.find((b) => b.id === "goToLine")!.code, "Slash");
  assert.equal(r.bindings.find((b) => b.id === "palette")!.key, "k", "refused: the default stays");
  assert.equal(effectiveBindings(BINDINGS, { palette: "Ctrl+@" }, false).errors.length, 0, "layout unknown: accepted");
});

// Ctrl+Maj+J is « Dépendances » now: another free combination here.
test("user_override_and_disable", () => {
  try {
    const r = effectiveBindings(BINDINGS, { palette: "Ctrl+Maj+B", quickOpen: "", nope: "Ctrl+B", goToLine: "Ctrl+" }, false);
    assert.equal(r.errors.length, 2, r.errors.join("\n"));
    assert.ok(r.errors.some((e) => e.includes("nope")), "an unknown command");
    assert.ok(r.errors.some((e) => e.includes("goToLine")), "an unreadable combination");
    setEffectiveBindings(r.bindings);
    assert.equal(matchShortcut(key("B", { ctrlKey: true, shiftKey: true }), false), "palette");
    assert.equal(matchShortcut(key("k", { ctrlKey: true }), false), null, "the old keys are free");
    assert.equal(shortcutLabel("palette", false), "Ctrl+Maj+B");
    assert.equal(matchShortcut(key("p", { ctrlKey: true }), false), null, "disabled");
    assert.equal(shortcutLabel("quickOpen", false), "", "disabled: no keys shown");
    assert.equal(matchShortcut(key("g", { ctrlKey: true }), false), "goToLine", "unreadable: the default stays");
    // A focused terminal keeps a shell's keys (Ctrl and a character); a moved shortcut is judged by its new keys.
    assert.equal(terminalKeeps("palette", false), false, "Ctrl+Maj+B is no shell key");
    assert.equal(terminalKeeps("save", false), true, "Ctrl+S: still the shell's");
    setEffectiveBindings(effectiveBindings(BINDINGS, { gitPanel: "Ctrl+B" }, false).bindings);
    assert.equal(terminalKeeps("gitPanel", false), true, "Ctrl+B: the shell's");
    // macOS: Cmd.
    setEffectiveBindings(effectiveBindings(BINDINGS, { palette: "Cmd+Maj+B" }, true).bindings);
    assert.equal(matchShortcut(key("B", { metaKey: true, shiftKey: true }), true), "palette");
    assert.equal(shortcutLabel("palette", true), "⇧⌘B");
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
  assert.deepEqual(combo("Ctrl+Escape"), combo("Ctrl+Échap"));
  assert.deepEqual(combo("shift+f7"), combo("Maj+F7"));
  assert.equal(formatCombo(combo("ctrl+shift+k"), false), "Ctrl+Maj+K");
  assert.equal(formatCombo(combo("Ctrl+[Backquote]"), false), "Ctrl+[Backquote]");
  assert.equal(comboLabel(combo("Ctrl+[Backquote]"), false, new Map([["Backquote", "²"]])), "Ctrl+²");
  assert.equal(formatCombo(combo("Command+K", true), true), "Cmd+K");
  assert.equal(comboLabel(combo("Ctrl+K", true), true), "⌃K", "macOS: Ctrl is Control");
  for (const bad of ["", "Ctrl+Maj", "Ctrl+Toto", "Ctrl++", "Hyper+K", "[Nope"]) assert.equal(typeof parseCombo(bad, false), "string", bad);
  // Alone or with Maj, a key that types, moves or closes would be taken from every field; F-keys may be alone.
  for (const bad of ["K", "Maj+K", "Échap", "Maj+Haut", "Suppr", "Début", "Entrée", "Page suiv.", "[Slash]"]) assert.equal(typeof parseCombo(bad, false), "string", bad);
  assert.equal(typeof parseCombo("Maj+F3", false), "object");
  // Keycaps from the binding (macOS: a cap per modifier, the key's name whole).
  assert.deepEqual(comboKeys(BINDINGS.find((b) => b.id === "quickFix")!, true), ["⌥", "Entrée"]);
  assert.deepEqual(comboKeys(BINDINGS.find((b) => b.id === "references")!, false), ["Maj", "F12"]);
});
