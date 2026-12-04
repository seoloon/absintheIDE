// rust-analyzer memory with one configuration, scenario of the IDE: initialize (IDE capabilities), config sent as
// initializationOptions AND as the answer to workspace/configuration (section rust-analyzer), open one .rs file,
// wait for quiescence, hover + completion, then sample private bytes of RA + its children for N minutes.
// Windows (memory read with PowerShell). SAVE=1: didSave after the requests (cargo check of checkOnSave counted).
// usage: node scripts/perf/ra-memory.mjs <ra.exe> <root> <rel file> <config json or 'null'> <minutes> <label>
import { spawn, execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [ra, root, rel, cfgArg, minutes, label] = process.argv.slice(2);
const cfg = JSON.parse(cfgArg);
const file = join(root, rel);
const uri = pathToFileURL(file).href.replace(/^file:\/\/\/([a-z]):/, (_, d) => `file:///${d.toUpperCase()}:`);
const text = readFileSync(file, "utf8");
const t0 = Date.now();
const el = () => ((Date.now() - t0) / 1000).toFixed(1);

const p = spawn(ra, [], { cwd: root, stdio: ["pipe", "pipe", "ignore"] });
let buf = Buffer.alloc(0);
const waiters = new Map();
let nextId = 1;
let quiescent = false, sawBusy = false, health = "ok";
const diags = new Map();
let configPulls = 0;

function send(msg) {
  const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", ...msg }));
  p.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
  p.stdin.write(body);
}
function request(method, params) {
  const id = nextId++;
  send({ id, method, params });
  return new Promise((res) => waiters.set(id, res));
}
function onMessage(m) {
  if (m.id !== undefined && m.method === undefined) { waiters.get(m.id)?.(m); waiters.delete(m.id); return; }
  if (m.method === "workspace/configuration") { configPulls++; send({ id: m.id, result: m.params.items.map((i) => i.section === "rust-analyzer" ? cfg : null) }); return; }
  if (m.id !== undefined) { send({ id: m.id, result: null }); return; }
  if (m.method === "experimental/serverStatus") {
    quiescent = m.params.quiescent; health = m.params.health;
    if (!quiescent) sawBusy = true;
  }
  if (m.method === "textDocument/publishDiagnostics") diags.set(m.params.uri, m.params.diagnostics);
}
p.stdout.on("data", (d) => {
  buf = Buffer.concat([buf, d]);
  for (;;) {
    const h = buf.indexOf("\r\n\r\n");
    if (h < 0) return;
    const len = Number(/Content-Length: (\d+)/i.exec(buf.subarray(0, h).toString())[1]);
    if (buf.length < h + 4 + len) return;
    onMessage(JSON.parse(buf.subarray(h + 4, h + 4 + len).toString()));
    buf = buf.subarray(h + 4 + len);
  }
});

// Private bytes (= status bar / PrivateUsage) of RA and its descendants, MB.
function memory() {
  const ps = `$all=Get-CimInstance Win32_Process|Select ProcessId,ParentProcessId,Name;$s=@{${p.pid}=1};do{$n=0;foreach($q in $all){if($s.ContainsKey([int]$q.ParentProcessId) -and -not $s.ContainsKey([int]$q.ProcessId)){$s[[int]$q.ProcessId]=1;$n++}}}while($n);$t=0;$k=@();foreach($i in $s.Keys){$g=Get-Process -Id $i -EA SilentlyContinue;if($g){$t+=$g.PrivateMemorySize64;$k+=$g.ProcessName+'='+[math]::Round($g.PrivateMemorySize64/1MB)}};[math]::Round($t/1MB).ToString()+' '+($k -join ',')`;
  return execFileSync("powershell", ["-NoProfile", "-Command", ps]).toString().trim();
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const pos = (needle, after = 0) => {
  const i = text.indexOf(needle);
  const before = text.slice(0, i + after).split("\n");
  return { line: before.length - 1, character: before.at(-1).length };
};

// The IDE's client capabilities (crates/lsp/src/mux.rs, client_capabilities).
const caps = {"general":{"positionEncodings":["utf-16"],"markdown":{"parser":"marked"}},"textDocument":{"synchronization":{"didSave":true,"dynamicRegistration":false},"completion":{"completionItem":{"snippetSupport":true,"documentationFormat":["markdown","plaintext"],"insertReplaceSupport":false},"completionList":{"itemDefaults":["commitCharacters","editRange","insertTextFormat"]},"contextSupport":true},"hover":{"contentFormat":["markdown","plaintext"]},"signatureHelp":{"contextSupport":true,"signatureInformation":{"documentationFormat":["markdown","plaintext"],"parameterInformation":{"labelOffsetSupport":true},"activeParameterSupport":true}},"definition":{},"declaration":{},"implementation":{},"typeDefinition":{},"references":{},"formatting":{},"rangeFormatting":{},"rename":{"prepareSupport":true},"codeAction":{"codeActionLiteralSupport":{"codeActionKind":{"valueSet":["","quickfix","refactor","refactor.extract","refactor.inline","refactor.rewrite","source","source.organizeImports","source.fixAll"]}},"resolveSupport":{"properties":["edit"]},"dataSupport":true},"inlayHint":{},"semanticTokens":{"requests":{"full":true},"tokenTypes":["type","parameter","variable","property","function","macro","keyword","comment","string","number","operator","enum","enumMember"],"tokenModifiers":[],"formats":["relative"]},"publishDiagnostics":{"versionSupport":true,"relatedInformation":true}},"workspace":{"configuration":true,"workspaceFolders":true,"applyEdit":true,"workspaceEdit":{"documentChanges":true}},"window":{"workDoneProgress":true,"showMessage":{}},"experimental":{"serverStatusNotification":true}};
await request("initialize", {
  processId: process.pid, rootUri: pathToFileURL(root).href, rootPath: root,
  workspaceFolders: [{ uri: pathToFileURL(root).href, name: "root" }], initializationOptions: cfg, capabilities: caps,
});
send({ method: "initialized", params: {} });
send({ method: "textDocument/didOpen", params: { textDocument: { uri, languageId: "rust", version: 1, text } } });

while (!(sawBusy && quiescent)) { await sleep(250); if (Date.now() - t0 > 900_000) break; }
const tq = el();
const memQ = memory();
let t = Date.now();
const hover = await request("textDocument/hover", { textDocument: { uri }, position: pos("System::new", 2) });
const hoverMs = Date.now() - t;
t = Date.now();
const comp = await request("textDocument/completion", { textDocument: { uri }, position: pos("sys.refresh_processes", 4), context: { triggerKind: 1 } });
const compMs = Date.now() - t;
t = Date.now();
const hover2 = await request("textDocument/hover", { textDocument: { uri }, position: pos("tauri::command]", 9) });
const hover2Ms = Date.now() - t;
const items = comp.result ? (Array.isArray(comp.result) ? comp.result : comp.result.items).length : 0;
let peak = Number(memQ.split(" ")[0]), last = "";
if (process.env.SAVE === "1") send({ method: "textDocument/didSave", params: { textDocument: { uri } } });
const end = Date.now() + Number(minutes) * 60_000;
while (Date.now() < end) {
  await sleep(10_000);
  last = memory();
  peak = Math.max(peak, Number(last.split(" ")[0]));
}
const d = diags.get(uri) ?? [];
console.log(JSON.stringify({
  label, cfg, quiescentAt: tq, health, configPulls, memAtQuiescent: memQ, memFinal: last, peak,
  hover: hover.result ? hover.result.contents.value.split("\n").slice(0, 4).join(" ").slice(0, 80) : null, hoverMs,
  hoverTauriCommand: hover2.result ? hover2.result.contents.value.split("\n").slice(0, 3).join(" ").slice(0, 80) : null, hover2Ms,
  completionItems: items, compMs, diagnostics: d.length, diagnosticSample: d.slice(0, 3).map((x) => `${x.code}:${x.message.slice(0, 60)}`),
}));
p.kill();
process.exit(0);
