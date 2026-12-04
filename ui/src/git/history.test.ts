import { test } from "node:test";
import assert from "node:assert/strict";
import { checksText, edgePath, lanesOf, matches, prBadge, prCreateCommand, relativeDate, reloadLimit } from "./history.ts";

test("a_reload_reads_the_pages_shown_never_more_than_the_core_gives", () => {
  assert.equal(reloadLimit(0), 500);
  assert.equal(reloadLimit(501), 1000);
  assert.equal(reloadLimit(12_345), 5000, "the core's cap: the rest comes back by scrolling");
});

test("relative_dates_as_in_jet01", () => {
  const now = new Date(2026, 11, 4, 15, 0).getTime() / 1000; // a Friday
  const at = (d: number, h: number) => new Date(2026, 11, d, h, 0).getTime() / 1000;
  assert.equal(relativeDate(now - 20, now), "à l’instant");
  assert.equal(relativeDate(now - 12 * 60, now), "12 min");
  assert.equal(relativeDate(at(4, 13), now), "2 h");
  assert.equal(relativeDate(at(3, 22), now), "hier");
  assert.equal(relativeDate(at(1, 10), now), "mar.");
  assert.equal(relativeDate(new Date(2026, 10, 12).getTime() / 1000, now), "12 nov.");
  assert.equal(relativeDate(new Date(2025, 10, 12).getTime() / 1000, now), "12 nov. 2025");
});

test("graph_edges_bend_where_jet01_does", () => {
  assert.equal(edgePath(0, 0, "straight", -23), "M10 -23V23");
  // A merge bends as it leaves its commit, then goes straight down.
  assert.equal(edgePath(0, 1, "merge", 23), "M10 23C10 34.5 24 34.5 24 46V69");
  // A branch goes straight, then bends into the commit it forked from.
  assert.equal(edgePath(1, 0, "branch", -23), "M24 -23V0C24 11.5 10 11.5 10 23");
  assert.equal(lanesOf([{ lane: 0, color: 0, edges: [{ fromLane: 0, toLane: 2, kind: "merge", color: 1 }] }]), 3);
});

test("filter_subject_author_or_hash", () => {
  const c = { oid: "a41f9c2e00", parents: [], author: "Antoine", email: "a@x", time: 0, refs: [], subject: "test(core): fichier corrompu" };
  assert.ok(matches(c, "CORROMPU") && matches(c, "antoine") && matches(c, "a41f") && matches(c, " "));
  assert.ok(!matches(c, "9c2e") && !matches(c, "zz"));
});

test("pull_request_texts", () => {
  assert.equal(checksText({ passed: 2, failed: 0, pending: 0 }), "2 vérifications passées");
  assert.equal(checksText({ passed: 1, failed: 1, pending: 3 }), "1 vérification échouée · 1 vérification passée · 3 en cours");
  assert.equal(checksText({ passed: 0, failed: 0, pending: 0 }), "aucune vérification");
  const pr = { number: 12, draft: true, state: "OPEN", url: "u", checks: { passed: 0, failed: 0, pending: 0 } };
  assert.equal(prBadge(pr), "Brouillon #12");
  assert.equal(prBadge({ ...pr, draft: false }), "Ouverte #12");
  assert.equal(prBadge({ ...pr, state: "MERGED" }), "Fusionnée #12");
  assert.equal(prCreateCommand(" Détacher la fenêtre ", "main", true), "gh pr create --title \"Détacher la fenêtre\" --body-file - --base main --draft");
  assert.equal(prCreateCommand("fix", "release/1.0", false), "gh pr create --title fix --body-file - --base release/1.0");
  assert.equal(prCreateCommand('a "b" $c', "main", false), String.raw`gh pr create --title "a \"b\" \$c" --body-file - --base main`);
});
