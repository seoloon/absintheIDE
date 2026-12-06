import { test } from "node:test";
import assert from "node:assert/strict";
import { badges, nodeKey, rows, type DbNode, type Profile, type TreeState } from "./dbModel.ts";

const base: Omit<Profile, "id" | "name" | "engine"> = { ssl: "prefer", readOnly: false, production: false };
const pg: Profile = { ...base, id: "a", name: "absinthe-dev", engine: "postgres" };
const node = (path: string[], kind: DbNode["kind"], label = path[path.length - 1]): DbNode => ({ path, kind, label, detail: null, count: null });

test("tree_lazy_load_and_badges", () => {
  const redis: Profile = { ...base, id: "b", name: "cache", engine: "redis" };
  const prod: Profile = { ...base, id: "c", name: "core-prod", engine: "postgres", ssh: "bastion", readOnly: true, production: true };
  assert.deepEqual(badges(pg), ["PG"]);
  assert.deepEqual(badges(redis), ["REDIS"]);
  assert.deepEqual(badges(prod), ["PG", "SSH · LECTURE", "PRODUCTION"]);
  // Nothing loaded: only the connections. Expanding without children loaded shows nothing under it.
  const tree: TreeState = { children: {}, expanded: new Set([nodeKey("a", [])]) };
  assert.deepEqual(rows([pg, redis], tree).map((r) => r.type), ["connection", "connection"]);
  // Loaded level by level: only expanded nodes show their children.
  tree.children[nodeKey("a", [])] = [node(["public"], "schema")];
  tree.children[nodeKey("a", ["public"])] = [node(["public", "Tables"], "folder")];
  tree.children[nodeKey("a", ["public", "Tables"])] = [node(["public", "Tables", "projects"], "table")];
  assert.deepEqual(rows([pg], tree).map((r) => [r.depth, r.type === "node" ? r.node.label : r.profile.name]), [[0, "absinthe-dev"], [1, "public"]]);
  tree.expanded.add(nodeKey("a", ["public"]));
  tree.expanded.add(nodeKey("a", ["public", "Tables"]));
  assert.deepEqual(rows([pg], tree).map((r) => r.depth), [0, 1, 2, 3]);
  // Collapsing the connection hides everything below, loaded or not.
  tree.expanded.delete(nodeKey("a", []));
  assert.equal(rows([pg], tree).length, 1);
});
