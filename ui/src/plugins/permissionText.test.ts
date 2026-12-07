import { test } from "node:test";
import assert from "node:assert/strict";
import { permissionText } from "./permissionText.ts";

test("every kind of permission has a French sentence", () => {
  for (const p of ["process:cargo", "network:example.com", "fs:project:read", "fs:project:write", "documents:read", "secrets"]) assert.notEqual(permissionText(p), p);
});
