import { test } from "node:test";
import assert from "node:assert/strict";
import { emptyResults, merge, rowsOf, started, summaryText } from "./searchStore.ts";
import type { FileMatches } from "./searchStore.ts";

const file = (path: string, ...ranges: number[]): FileMatches => ({ path, matches: ranges.map((n, line) => ({ line, text: "x", ranges: Array.from({ length: n }, (_, i) => [i, i + 1] as [number, number]) })) });

test("merges_batches_and_counts", () => {
  let r = started(emptyResults, 4);
  assert.equal(r.id, 4);
  assert.equal(r.done, false);
  r = merge(r, { search: 4, files: [file("/p/src/b.rs", 2), file("/p/a.rs", 1, 3)], done: false, truncated: false });
  r = merge(r, { search: 4, files: [file("/p/src/a.rs", 1)], done: false, truncated: false });
  assert.deepEqual(r.files.map((f) => f.path), ["/p/a.rs", "/p/src/a.rs", "/p/src/b.rs"], "sorted by path across batches");
  assert.equal(r.fileCount, 3);
  assert.equal(r.matchCount, 7);
  assert.equal(summaryText(r), "7 résultats dans 3 fichiers");
  // An older search's late batch: ignored.
  assert.equal(merge(r, { search: 3, files: [file("/p/old.rs", 1)], done: true, truncated: false }), r);
  r = merge(r, { search: 4, files: [], done: true, truncated: true });
  assert.equal(r.done, true);
  assert.equal(r.truncated, true);
  assert.equal(r.matchCount, 7);
  // A newer search's results may arrive before `search_start` answered: they replace the old ones.
  const newer = merge(r, { search: 5, files: [file("/p/z.rs", 1)], done: false, truncated: false });
  assert.deepEqual([newer.id, newer.fileCount, newer.matchCount, newer.truncated], [5, 1, 1, false]);
  assert.equal(started(newer, 5), newer, "its id, when it comes back, changes nothing");
  // « Arrêter » marks the search done; a batch of it already on its way (the core's last tick) does not undo that.
  const stopped = { ...newer, done: true };
  const late = merge(stopped, { search: 5, files: [file("/p/y.rs", 2)], done: false, truncated: false });
  assert.deepEqual([late.done, late.fileCount, late.matchCount], [true, 2, 3]);
  assert.equal(summaryText({ ...emptyResults, id: 1, fileCount: 1, matchCount: 1, done: true }), "1 résultat dans 1 fichier");
  assert.equal(summaryText({ ...emptyResults, id: 1, done: true }), "Aucun résultat");
});

test("rows_respect_folding", () => {
  const files = [file("/p/a.rs", 1, 2), file("/p/b.rs", 1), file("/p/c.rs", 1, 1, 1)];
  const shape = (folded: Set<string>) => rowsOf(files, folded).map((r) => (r.match ? `  ${r.file.path}:${r.match.line}` : r.file.path));
  assert.deepEqual(shape(new Set()), ["/p/a.rs", "  /p/a.rs:0", "  /p/a.rs:1", "/p/b.rs", "  /p/b.rs:0", "/p/c.rs", "  /p/c.rs:0", "  /p/c.rs:1", "  /p/c.rs:2"]);
  // A folded file keeps its header row only.
  assert.deepEqual(shape(new Set(["/p/a.rs", "/p/c.rs"])), ["/p/a.rs", "/p/b.rs", "  /p/b.rs:0", "/p/c.rs"]);
  // 10,000 results: one row per file and per line, built at once.
  const many = Array.from({ length: 1000 }, (_, i) => file(`/p/${i}.rs`, ...Array(10).fill(1)));
  assert.equal(rowsOf(many, new Set()).length, 11_000);
});
