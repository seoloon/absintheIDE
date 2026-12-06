import { test } from "node:test";
import assert from "node:assert/strict";
import { columnWidths, copyText, sortOrder, type Cell, type Column, type Row } from "./gridModel.ts";

const t = (text: string): Cell => ({ kind: "text", text });
const nul: Cell = { kind: "null" };
const cols: Column[] = [{ name: "id", ty: "" }, { name: "name", ty: "" }];
const rows: Row[] = [[t("2"), t("O'Neil, \"Bob\"")], [t("10"), nul], [t("1"), t("a\tb")]];

test("selection_copy_formats", () => {
  const all = { r0: 0, c0: 0, r1: 2, c1: 1 };
  assert.equal(copyText(cols, rows, all, "tsv"), "2\tO'Neil, \"Bob\"\n10\t\n1\ta b");
  assert.equal(copyText(cols, rows, all, "csv"), 'id,name\r\n2,"O\'Neil, ""Bob"""\r\n10,\r\n1,a\tb');
  assert.deepEqual(JSON.parse(copyText(cols, rows, all, "json")), [{ id: "2", name: "O'Neil, \"Bob\"" }, { id: "10", name: null }, { id: "1", name: "a\tb" }]);
  assert.equal(copyText(cols, rows, { r0: 1, c0: 0, r1: 0, c1: 1 }, "insert", "t"), "INSERT INTO t (\"id\", \"name\") VALUES ('2', 'O''Neil, \"Bob\"');\nINSERT INTO t (\"id\", \"name\") VALUES ('10', NULL);");
  // One column, corners given backwards.
  assert.equal(copyText(cols, rows, { r0: 2, c0: 0, r1: 0, c1: 0 }, "tsv"), "2\n10\n1");
});

test("column_widths_from_sample", () => {
  const long: Row[] = Array.from({ length: 300 }, (_, i) => [t(String(i)), t(i < 200 ? "ab" : "x".repeat(500))]);
  const [id, name] = columnWidths(cols, long);
  assert.ok(id >= 72 && id < 120, `${id}`);
  assert.ok(name < 100, "only the first 200 rows are measured");
  assert.equal(columnWidths(cols, [[t("1"), t("y".repeat(500))]])[1], 360, "capped");
});

test("local_sort_keeps_nulls_last", () => {
  assert.deepEqual(sortOrder(rows, 0, "asc"), [2, 0, 1], "numbers by value: 1, 2, 10");
  assert.deepEqual(sortOrder(rows, 0, "desc"), [1, 0, 2]);
  assert.deepEqual(sortOrder(rows, 1, "asc").at(-1), 1, "NULL last ascending");
  assert.deepEqual(sortOrder(rows, 1, "desc").at(-1), 1, "NULL last descending too");
});
