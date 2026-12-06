import { test } from "node:test";
import assert from "node:assert/strict";
import { groupContainers, logTime, stripAnsi, subtitle, type DockerContainer } from "./dockerModel.ts";

const c = (name: string, state: string, compose: [string, string] | null = null, ports: DockerContainer["ports"] = []): DockerContainer =>
  ({ id: name, name, image: "img:1", state, status: "", ports, labels: {}, compose, created: 0 });

test("groups_compose_and_counts_running", () => {
  const groups = groupContainers(
    [c("db", "running", ["dev", "db"]), c("cache", "running", ["dev", "cache"]), c("mail", "exited", ["dev", "mail"]), c("solo", "running")],
    { project: "dev", services: ["db", "cache", "mail", "worker"] },
  );
  assert.deepEqual(groups.map((g) => [g.project, g.running, g.total]), [["dev", 2, 4], [null, 1, 1]]);
  assert.deepEqual(groups[0].missing, ["worker"], "defined but not created: shown greyed");
});

test("a_defined_project_with_no_container_is_still_a_group", () => {
  const [g] = groupContainers([], { project: "dev", services: ["db"] });
  assert.deepEqual([g.project, g.running, g.total, g.missing], ["dev", 0, 1, ["db"]]);
});

test("subtitle_lists_each_published_port_once", () => {
  const ports = [{ private: 5432, public: 54320, ip: "0.0.0.0" }, { private: 5432, public: 54320, ip: "::" }, { private: 9000, public: null, ip: null }];
  assert.equal(subtitle(c("db", "running", null, ports)), "img:1 · 5432 → 54320 · 9000");
});

test("log_lines_lose_their_colours_and_keep_the_time", () => {
  assert.equal(stripAnsi("\x1b[31mERROR\x1b[0m done"), "ERROR done");
  assert.match(logTime("2026-12-06T14:31:02.123456789Z"), /^\d\d:\d\d:\d\d$/);
  assert.equal(logTime("nope"), "");
});
