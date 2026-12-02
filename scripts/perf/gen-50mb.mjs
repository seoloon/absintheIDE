// Usage: node scripts/gen-50mb.mjs <out> — 50 MB of 80-column text lines, for the terminal throughput test.
import { createWriteStream } from "node:fs";
const out = process.argv[2];
if (!out) { console.error("usage: gen-50mb.mjs <out>"); process.exit(1); }
const line = (i) => `${String(i).padStart(8, "0")} ${"abcdefghijklmnopqrstuvwxyz0123456789".repeat(2).slice(0, 70)}\n`;
const w = createWriteStream(out);
let bytes = 0, i = 0;
while (bytes < 50 * 1024 * 1024) { const l = line(i++); bytes += l.length; w.write(l); }
w.end(() => console.log(`${out}: ${bytes} bytes, ${i} lines`));
