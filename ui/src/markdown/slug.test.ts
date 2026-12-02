import { test } from "node:test";
import assert from "node:assert/strict";
import { slug } from "./slug.ts";

test("slug_matches_github_anchors", () => {
  assert.equal(slug("1. Vision du projet"), "1-vision-du-projet");
  assert.equal(slug("Système de panneaux et de fenêtres"), "système-de-panneaux-et-de-fenêtres");
  assert.equal(slug("  Phase 0 — Architecture "), "phase-0--architecture");
});
