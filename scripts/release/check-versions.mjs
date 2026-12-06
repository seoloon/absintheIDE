// node scripts/release/check-versions.mjs — fails when the version differs between Tauri, the UI and the Cargo manifests.
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { fail, mismatches } from "./lib.mjs";

const bad = mismatches(join(dirname(fileURLToPath(import.meta.url)), "..", ".."));
if (bad.length) fail(`versions divergentes :\n${bad.join("\n")}`);
console.log("Versions cohérentes.");
