import { test } from "node:test";
import assert from "node:assert/strict";
import { diagnosticText } from "./diagnosticText.ts";
import type { LspDiagnostic } from "./diagnostics.ts";

const d = (line: number, character: number, severity: number | undefined, message: string, extra: Partial<LspDiagnostic> = {}): LspDiagnostic => ({
  range: { start: { line, character }, end: { line, character: character + 1 } }, severity, message, ...extra,
});

test("formats_and_sorts", () => {
  const root = "D:\\p";
  // One diagnostic: relative path with `/`, 1-based line and column, severity in French, code and source when present.
  assert.equal(
    diagnosticText({ path: "D:\\p\\src\\main.rs", diagnostic: d(11, 4, 1, "mismatched types", { code: "E0308", source: "rustc" }) }, root),
    "src/main.rs:12:5: erreur[E0308] (rustc) mismatched types",
  );
  assert.equal(diagnosticText({ path: "D:\\p\\a.rs", diagnostic: d(0, 0, 2, "unused variable `x`") }, root), "a.rs:1:1: avertissement unused variable `x`");
  assert.equal(diagnosticText({ path: "D:\\p\\a.rs", diagnostic: d(0, 0, undefined, "m", { source: "clippy" }) }, root), "a.rs:1:1: erreur (clippy) m", "no severity = error");
  assert.equal(diagnosticText({ path: "D:\\p\\a.rs", diagnostic: d(0, 0, 3, "m", { code: 7 }) }, root), "a.rs:1:1: info[7] m");
  assert.equal(diagnosticText({ path: "D:\\p\\a.rs", diagnostic: d(0, 0, 4, "m") }, root), "a.rs:1:1: info m", "hints are infos, as in « Problèmes »");
  // Outside the project: the full path. A message on several lines stays on one.
  assert.equal(diagnosticText({ path: "D:\\other\\x.rs", diagnostic: d(1, 2, 1, "first\n  second") }, root), "D:\\other\\x.rs:2:3: erreur first · second");
  // With the code: the concerned line, trimmed, under the diagnostic.
  assert.equal(
    diagnosticText({ path: "/p/src/lib.rs", diagnostic: d(3, 8, 1, "cannot find type `Foo`"), line: "    let x: Foo = 1;" }, "/p/"),
    "src/lib.rs:4:9: erreur cannot find type `Foo`\n    let x: Foo = 1;",
  );
  // Several: one line each, by file then position.
  assert.equal(
    diagnosticText([
      { path: "D:\\p\\src\\main.rs", diagnostic: d(9, 0, 2, "c") },
      { path: "D:\\p\\crates\\lib.rs", diagnostic: d(5, 0, 1, "a") },
      { path: "D:\\p\\src\\main.rs", diagnostic: d(2, 7, 1, "b2") },
      { path: "D:\\p\\src\\main.rs", diagnostic: d(2, 3, 1, "b1") },
    ], root),
    ["crates/lib.rs:6:1: erreur a", "src/main.rs:3:4: erreur b1", "src/main.rs:3:8: erreur b2", "src/main.rs:10:1: avertissement c"].join("\n"),
  );
  assert.equal(diagnosticText([], root), "");
});
