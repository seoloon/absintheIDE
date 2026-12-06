import { test } from "node:test";
import assert from "node:assert/strict";
import { complete, tablesIn } from "./sqlCompletion.ts";

const schema = { projects: ["id", "name", "root"], windows: ["id", "project_id", "updated_at"], panels: ["id"] };
const at = (sql: string) => complete(schema, sql.replace("|", ""), sql.indexOf("|"));
const labels = (r: ReturnType<typeof at>) => r?.options.map((o) => o.label);

test("tables_columns_and_aliases", () => {
  // Tables by prefix.
  assert.deepEqual(labels(at("select * from pr|")), ["projects"]);
  // Columns of an alias, after the dot, with what is already typed after it.
  assert.deepEqual(labels(at("select w.| from projects p left join windows w on w.project_id = p.id")), ["id", "project_id", "updated_at"]);
  const r = at("select p.na| from projects p");
  assert.deepEqual([labels(r), r?.from], [["id", "name", "root"], 9], "the editor filters by what follows `from`");
  // The table's own name works as a qualifier; an unknown one offers nothing.
  assert.deepEqual(labels(at("select projects.| from projects")), ["id", "name", "root"]);
  assert.equal(at("select zz.| from projects"), null);
  // Bare word: columns of the tables the statement mentions come with the tables.
  assert.deepEqual(labels(at("select ro| from projects p")), ["root"]);
  // Only the current statement counts.
  assert.deepEqual(labels(at("select * from windows; select up| from projects")), []);
  // Aliases: `as`, schema-qualified, and keywords are not taken for aliases.
  assert.equal(tablesIn("select 1 from public.projects as pr join windows on true where x", schema).get("pr"), "projects");
  assert.equal(tablesIn("select 1 from projects where x", schema).has("where"), false);
  assert.equal(at("select | from projects"), null, "nothing typed: nothing offered unless asked");
});
