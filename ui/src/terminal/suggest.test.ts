import { test } from "node:test";
import assert from "node:assert/strict";
import { acceptText, extending, InputGate, menuAction, opensMenu } from "./suggest.ts";

test("insert_suffix_or_erase_then_insert", () => {
  // The suggestion extends what was typed: only the rest is written.
  assert.equal(acceptText("te", "test"), "st");
  assert.equal(acceptText("", "lint"), "lint");
  assert.equal(acceptText("test", "test"), "");
  // It does not (fuzzy, quoted, another case): as many DEL as characters typed, then the whole word.
  assert.equal(acceptText("tst", "test"), "\x7f\x7f\x7ftest");
  assert.equal(acceptText("my", "'my dir/'"), "\x7f\x7f'my dir/'");
  assert.equal(acceptText("Te", "test"), "\x7f\x7ftest");
  // Characters, not UTF-16 units.
  assert.equal(acceptText("é🎉", "été"), "\x7f\x7fété");
});

test("enter_in_input_counts_as_running_until_next_prompt", () => {
  const g = new InputGate();
  assert.equal(g.input, false, "unknown until the shell says");
  g.onCore("input");
  assert.equal(g.input, true);
  // Enter runs the line: running here, even if the shell never says `C` (a prompt that marks itself).
  g.onEnter();
  assert.equal(g.input, false);
  g.onCore("input");
  assert.equal(g.input, false, "a late `input` of the same prompt does not count");
  g.onCore("running");
  assert.equal(g.input, false);
  g.onCore("prompt");
  assert.equal(g.input, false);
  g.onCore("input");
  assert.equal(g.input, true, "the next prompt waits for input");
  // Enter at a prompt that is not waiting for input changes nothing.
  g.onCore("running");
  g.onEnter();
  g.onCore("prompt");
  g.onCore("input");
  assert.equal(g.input, true);
});

test("keys_are_taken_only_while_the_menu_is_open", () => {
  for (const key of ["Tab", "Enter", "ArrowUp", "ArrowDown", "Escape"]) assert.equal(menuAction(key, false), null, key);
  assert.equal(menuAction("ArrowUp", true), "up");
  assert.equal(menuAction("ArrowDown", true), "down");
  assert.equal(menuAction("Tab", true), "accept");
  assert.equal(menuAction("Enter", true), "accept");
  assert.equal(menuAction("Escape", true), "close");
  assert.equal(menuAction("a", true), null, "typing goes to the shell");
  assert.equal(menuAction("Backspace", true), null);
});

test("menu_opens_after_a_space_or_a_dash", () => {
  assert.equal(opensMenu(" "), true);
  assert.equal(opensMenu("-"), true);
  assert.equal(opensMenu("a"), false);
  assert.equal(opensMenu("\r"), false);
  // A paste is not typing.
  assert.equal(opensMenu("cargo test "), false);
});

test("a_typed_menu_keeps_what_extends_the_word", () => {
  const items = [{ label: "node_modules/", insert: "node_modules/" }, { label: "nom.txt", insert: "nom.txt" }, { label: "Nomad", insert: "Nomad" }, { label: "test", insert: "test" }];
  assert.deepEqual(extending(items, "nom").map((s) => s.label), ["nom.txt", "Nomad"]);
  assert.deepEqual(extending(items, "").length, 4);
  // Quoted inserts extend the unquoted word: the menu stays once a quote is opened (`cd "docs/s`).
  const quoted = [{ label: "sub dir/", insert: "'docs/sub dir/'" }, { label: "design/", insert: "\"docs/design/\"" }];
  assert.deepEqual(extending(quoted, "docs/s").map((s) => s.label), ["sub dir/"]);
  assert.deepEqual(extending(quoted, "docs/").length, 2);
});
