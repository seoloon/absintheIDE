// Phase 3 probes over CDP (isolated instance started with --remote-debugging-port=9222; docs/perf/phase3-windows.md).
// node scripts/perf/phase3-probes.mjs <cmd> [args]
//   palette <n>                Ctrl+K n times → `palette-open` measures
//   filter <query...>          palette, each query typed one key at a time → `palette-filter` measures
//   search <pattern> [n] [max] core search from the page: first results / done (IPC included)
//   ui-search <pattern> [ms]   Ctrl+Maj+F, types the pattern: frame gaps (> 50 ms listed) for ms (default 4000)
//   log [n]                    git_log first page (500) n times
//   history [n]                Ctrl+Maj+H (closed first) → history rows painted, n times
//   termlat <n> <line>         terminal: types <line>, then Space → suggestion menu shown (n times)
//   mem                        app_memory
//   ev <js or @file>           evaluate in the page (pass JS by file: the Volta launcher rewrites >, | and =>)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const targets = await (await fetch("http://127.0.0.1:9222/json")).json();
const page = targets.find((t) => t.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener("open", r));
let id = 0; const pending = new Map();
ws.addEventListener("message", (e) => { const m = JSON.parse(e.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const ev = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); return r.result?.result?.value ?? r.result?.exceptionDetails?.exception?.description; };
const key = async (k, code, vk, modifiers = 0, text) => {
  await send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", key: k, code, windowsVirtualKeyCode: vk, modifiers, ...(text ? { text, unmodifiedText: text } : {}) });
  await send("Input.dispatchKeyEvent", { type: "keyUp", key: k, code, windowsVirtualKeyCode: vk, modifiers });
};
const char = (c) => key(c, c === " " ? "Space" : `Key${c.toUpperCase()}`, c === " " ? 32 : c.toUpperCase().charCodeAt(0), 0, c);
const esc = () => key("Escape", "Escape", 27);
const stats = (v) => { const t = [...v].sort((a, b) => a - b); const q = (p) => t[Math.min(t.length - 1, Math.floor(t.length * p))]; return { n: t.length, p50: +q(0.5).toFixed(1), p95: +q(0.95).toFixed(1), max: +t[t.length - 1].toFixed(1), min: +t[0].toFixed(1) }; };
const [, , cmd, ...args] = process.argv;
const LABEL = "window.__TAURI_INTERNALS__.metadata.currentWindow.label";

if (cmd === "palette") {
  await ev(`performance.clearMeasures("palette-open")`);
  for (let i = 0; i < +(args[0] ?? 30); i++) { await key("k", "KeyK", 75, 2); await sleep(400); await esc(); await sleep(300); }
  const d = await ev(`performance.getEntriesByName("palette-open").map(e => e.duration)`);
  console.log(JSON.stringify({ palette_open: stats(d.slice(1)), first: +d[0].toFixed(1) }));
} else if (cmd === "filter") {
  await ev(`performance.clearMeasures("palette-filter")`);
  for (const q of args) {
    await key("k", "KeyK", 75, 2); await sleep(1500);
    for (const c of q) { await char(c); await sleep(250); }
    const shown = await ev(`[...document.querySelectorAll('[role=dialog] [role=option]')].length`);
    console.error(q, "options:", shown);
    await esc(); await sleep(400);
  }
  const d = await ev(`performance.getEntriesByName("palette-filter").map(e => e.duration)`);
  console.log(JSON.stringify({ palette_filter: stats(d), all: d.map((x) => +x.toFixed(1)) }));
} else if (cmd === "search") {
  const pattern = args[0], n = +(args[1] ?? 5), max = +(args[2] ?? 10000);
  const r = await ev(`(async () => {
    const T = window.__TAURI_INTERNALS__, I = T.invoke, label = ${LABEL};
    if (!window.__t13) { window.__t13 = new Set(); await I("plugin:event|listen", { event: "core", target: { kind: "Any" }, handler: T.transformCallback((e) => { for (const w of window.__t13) w(e.payload); }) }); }
    const runs = [];
    for (let k = 0; k < ${n}; k++) {
      runs.push(await new Promise(async (res) => {
        let sid = null, first = null, files = 0, batches = 0; const early = []; const t0 = performance.now();
        const handle = (p) => { if (p.search !== sid) return; const t = performance.now() - t0; batches++; files += p.files.length; if (first === null && p.files.length) first = t; if (p.done) { window.__t13.delete(w); res({ first, done: t, files, batches, truncated: p.truncated }); } };
        const w = (p) => { if (p.type !== "searchResults") return; if (sid === null) early.push(p); else handle(p); };
        window.__t13.add(w);
        sid = await I("search_start", { window: label, query: { pattern: ${JSON.stringify(pattern)}, regex: false, caseSensitive: false, wholeWord: false, include: [], exclude: [], includeIgnored: false, maxMatches: ${max} } });
        early.forEach(handle);
      }));
      await new Promise((r) => setTimeout(r, 300));
    }
    return runs;
  })()`);
  console.log(JSON.stringify({ pattern, runs: r, first: stats(r.map((x) => x.first ?? NaN)), done: stats(r.map((x) => x.done)) }));
} else if (cmd === "ui-search") {
  await key("F", "KeyF", 70, 10); await sleep(800);
  await ev(`(() => { const el = document.activeElement; window.__gaps = []; window.__stop = false; let last = performance.now(); const f = (t) => { window.__gaps.push(t - last); last = t; if (!window.__stop) requestAnimationFrame(f); }; requestAnimationFrame(f); window.__t0 = performance.now(); return el?.tagName; })()`);
  await key("a", "KeyA", 65, 2); await send("Input.insertText", { text: args[0] }); console.error("typed at", await ev("Math.round(performance.now() - window.__t0)"));
  await sleep(+(args[1] ?? 4000));
  await sleep(1500);
  const r = await ev(`(() => { window.__stop = true; const g = window.__gaps.slice(2); const s = [...g].sort((a,b)=>a-b); let acc = 0; const big = []; for (const x of window.__gaps) { acc += x; if (x > 50) big.push([Math.round(acc - x), Math.round(x)]); } return { frames: g.length, max: Math.max(...g), p99: s[Math.floor(s.length*0.99)], over50: g.filter(x => x > 50).length, big, summary: [...document.querySelectorAll('*')].find(e => e.childElementCount === 0 && /résultats? dans/.test(e.textContent))?.textContent }; })()`);
  console.log(JSON.stringify(r));
} else if (cmd === "log") {
  const r = await ev(`(async () => { const I = window.__TAURI_INTERNALS__.invoke, label = ${LABEL}; const t = []; let n = 0;
    for (let k = 0; k < ${+(args[0] ?? 10)}; k++) { const a = performance.now(); const p = await I("git_log", { window: label, query: { all: false, path: null, skip: 0, limit: 500 } }); t.push(performance.now() - a); n = (p.commits ?? p.rows ?? []).length; }
    return { t, n }; })()`);
  console.log(JSON.stringify({ git_log_500: stats(r.t), commits: r.n }));
} else if (cmd === "history") {
  const rows = `document.querySelectorAll('[role=listbox] [role=option]').length`;
  const t = [];
  for (let i = 0; i < +(args[0] ?? 5); i++) {
    if ((await ev(rows)) > 0) { await key("H", "KeyH", 72, 10); await sleep(1500); }
    await ev(`(() => { window.__h = null; let t0 = null; window.addEventListener("keydown", () => { t0 ??= performance.now(); }, { capture: true, once: true }); new MutationObserver((_, o) => { if (${rows} > 5 && t0 !== null) { o.disconnect(); requestAnimationFrame(() => requestAnimationFrame(() => { window.__h = performance.now() - t0; })); } }).observe(document.body, { childList: true, subtree: true }); })()`);
    await key("H", "KeyH", 72, 10);
    await sleep(2500);
    t.push(await ev(`window.__h`));
  }
  console.log(JSON.stringify({ history_painted_ms: t }));
} else if (cmd === "termlat") {
  const n = +(args[0] ?? 30), line = args[1] ?? "git checkout";
  await ev(`(() => { window.__lat = []; window.__t0 = null; if (!window.__latOn) { window.__latOn = true; window.addEventListener("keydown", (e) => { if (e.key === " ") window.__t0 = performance.now(); }, true); new MutationObserver(() => { const m = document.querySelector("ul[role=listbox][aria-label=Suggestions]"); if (m && window.__t0 !== null) { window.__lat.push(performance.now() - window.__t0); window.__t0 = null; } }).observe(document.body, { childList: true, subtree: true }); } [...document.querySelectorAll('.xterm-helper-textarea')].at(-1).focus(); })()`);
  for (let i = 0; i < n; i++) {
    await send("Input.insertText", { text: line }); await sleep(400);
    await char(" "); await sleep(500);
    await esc(); await sleep(150);
    for (let k = 0; k <= line.length; k++) await key("Backspace", "Backspace", 8, 0);
    await sleep(400);
  }
  console.log(JSON.stringify({ line, menu: stats(await ev(`window.__lat`)) }));
} else if (cmd === "mem") {
  console.log(JSON.stringify(await ev(`window.__TAURI_INTERNALS__.invoke("app_memory")`)));
} else if (cmd === "ev") {
  const fs = await import("node:fs");
  console.log(JSON.stringify(await ev(args[0].startsWith("@") ? fs.readFileSync(args[0].slice(1), "utf8") : args[0])));
}
ws.close();
process.exit(0);
