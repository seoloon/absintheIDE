import { test } from "node:test";
import assert from "node:assert/strict";
import { countProblems, errorCounts, groupProblems, type ProblemFilter } from "./problems.ts";
import type { LspDiagnostic } from "./diagnostics.ts";

const at = (line: number, character = 0) => ({ start: { line, character }, end: { line, character: character + 1 } });
const d = (line: number, severity: number | undefined, message: string, extra: Partial<LspDiagnostic> = {}): LspDiagnostic => ({ range: at(line), severity, message, ...extra });

// Store of the window: URI → server → diagnostics (as in clients.ts).
const store = new Map([
  ["file:///D:/p/src/main.rs", new Map([["rust-analyzer@D:\\p", [d(9, 2, "unused variable `x`"), d(2, 1, "mismatched types", { code: "E0308", source: "rustc" }), d(4, 4, "consider removing")]]])],
  ["file:///D:/p/crates/core/src/lib.rs", new Map([["rust-analyzer@D:\\p", [d(0, undefined, "cannot find type `Foo`", { code: "E0412", source: "rustc" })]]])],
  ["file:///D:/p/README.md", new Map([["rust-analyzer@D:\\p", [d(0, 3, "information")]]])],
  ["file:///D:/other/x.rs", new Map([["rust-analyzer@D:\\other", [d(0, 1, "elsewhere")]]])],
]);
const all: ProblemFilter = { error: true, warning: true, info: true, text: "" };

test("groups_and_filters_by_severity", () => {
  const files = groupProblems(store, "D:\\p", all);
  // Files of the project only, sorted by path; problems by position; no severity = error, hint = info.
  assert.deepEqual(files.map((f) => f.path), ["D:\\p\\crates\\core\\src\\lib.rs", "D:\\p\\README.md", "D:\\p\\src\\main.rs"]);
  assert.deepEqual(files[2].problems.map((p) => [p.diagnostic.range.start.line, p.severity]), [[2, "error"], [4, "info"], [9, "warning"]]);
  assert.equal(files[0].problems[0].severity, "error");
  assert.equal(files[2].uri, "file:///D:/p/src/main.rs");

  const errors = groupProblems(store, "D:\\p", { ...all, warning: false, info: false });
  assert.deepEqual(errors.map((f) => [f.path, f.problems.length]), [["D:\\p\\crates\\core\\src\\lib.rs", 1], ["D:\\p\\src\\main.rs", 1]], "files left without problems are dropped");

  // Text: message, code, source or file name, case ignored.
  assert.deepEqual(groupProblems(store, "D:\\p", { ...all, text: "e0412" }).map((f) => f.path), ["D:\\p\\crates\\core\\src\\lib.rs"]);
  assert.deepEqual(groupProblems(store, "D:\\p", { ...all, text: "MAIN.rs" }).flatMap((f) => f.problems.map((p) => p.diagnostic.message)), ["mismatched types", "consider removing", "unused variable `x`"]);
  assert.deepEqual(groupProblems(store, "D:\\p", { ...all, warning: false, text: "unused" }), []);

  assert.deepEqual(countProblems(store, "D:\\p"), { error: 2, warning: 1, info: 2 });
});

test("error_counts_roll_up_to_folders", () => {
  const counts = errorCounts(store, "D:\\p");
  assert.equal(counts.get("D:\\p\\src\\main.rs"), 1);
  assert.equal(counts.get("D:\\p\\crates\\core\\src\\lib.rs"), 1);
  assert.equal(counts.get("D:\\p\\crates\\core\\src"), 1);
  assert.equal(counts.get("D:\\p\\crates"), 1);
  assert.equal(counts.get("D:\\p"), 2, "the project root counts everything");
  assert.equal(counts.get("D:\\p\\README.md"), undefined, "errors only");
  assert.equal(counts.get("D:\\other\\x.rs"), undefined);
});
