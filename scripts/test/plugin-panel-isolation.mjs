// A plugin's panel must reach nothing. Run against a test instance (never the real identifier) started with
// WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222", with `examples/plugins/notes-panel` installed
// and its panel open:  node scripts/test/plugin-panel-isolation.mjs
const targets = async () => (await fetch("http://127.0.0.1:9222/json")).json();
const frame = (await targets()).find((t) => t.type === "iframe" && t.url.startsWith("http://absinthe-plugin.localhost/"));
if (!frame) throw new Error("no plugin panel is open");

async function evaluate(expression) {
  const ws = new WebSocket(frame.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener("open", r));
  const answer = new Promise((r) => ws.addEventListener("message", (e) => { const m = JSON.parse(e.data); if (m.id === 1) r(m.result?.result?.value); }));
  ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
  const value = await answer;
  ws.close();
  return value;
}

const probe = await evaluate(`(async () => {
  const refused = async (f) => { try { await Promise.race([f(), new Promise((_, no) => setTimeout(() => no(new Error("no answer")), 3000))]); return false; } catch { return true; } };
  return {
    "opaque origin": self.origin === "null",
    "no command answers": await refused(() => window.__TAURI_INTERNALS__.invoke("plugins_list", { window: "home" })),
    "no IPC request": await refused(() => fetch("http://ipc.localhost/plugins_list", { method: "POST", body: "{}" })),
    "no network": await refused(() => fetch("https://example.com")),
    "no parent document": await refused(async () => parent.document.title),
    "no top navigation": await refused(async () => { top.location.href = "https://example.com"; }),
  };
})()`);

await evaluate(`location.href = "https://example.com/?leak=1"; true`);
await new Promise((r) => setTimeout(r, 3000));
const after = (await targets()).find((t) => t.id === frame.id);
if (after) frame.webSocketDebuggerUrl = after.webSocketDebuggerUrl;
probe["no navigation away"] = !after || (await evaluate("location.protocol")) === "chrome-error:";

for (const [name, ok] of Object.entries(probe)) console.log(`${ok ? "ok  " : "FAIL"} ${name}`);
process.exit(Object.values(probe).every(Boolean) ? 0 : 1);
