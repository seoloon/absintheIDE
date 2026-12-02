// Usage: node scripts/gen-big-file.mjs <out> [lines=100000] — a syntactically plausible Rust file.
import { writeFileSync } from "node:fs";
const [out, n = "100000"] = process.argv.slice(2);
if (!out) { console.error("usage: gen-big-file.mjs <out> [lines]"); process.exit(1); }
const lines = [];
for (let i = 0; lines.length < Number(n); i++) {
  lines.push(`/// Item ${i}`, `pub fn item_${i}(x: u64) -> u64 {`, `    let s = "value ${i}"; // comment`, `    x.wrapping_mul(${i}) + s.len() as u64`, `}`, ``);
}
writeFileSync(out, lines.slice(0, Number(n)).join("\n") + "\n");
console.log(`${out}: ${n} lines`);
