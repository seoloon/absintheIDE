// node scripts/release/bump.mjs <version>   e.g. 0.2.0 or 0.2.0-beta.1
// Writes the version everywhere it lives (Tauri, UI, workspace, path dependencies) and opens its CHANGELOG.md section.
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { addChangelogSection, fail, mismatches, SEMVER, setVersions } from "./lib.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const version = process.argv[2];
if (!version || !SEMVER.test(version)) fail("usage : node scripts/release/bump.mjs <version>   (ex. 0.2.0 ou 0.2.0-beta.1)");
setVersions(root, version);
addChangelogSection(root, version);
const bad = mismatches(root);
if (bad.length) fail(`versions incohérentes après la mise à jour :\n${bad.join("\n")}`);
console.log(`Version ${version} écrite. Complétez la section de CHANGELOG.md, lancez cargo check (Cargo.lock), commitez, puis étiquetez v${version}.`);
