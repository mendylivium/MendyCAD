// Open web/dist in Chrome, wait until Mendy CAD has started, take a picture.
// Needs nothing but Node 22 or newer and a Chrome:
//   CHROME=/path/to/chrome node browser-test.mjs
import http from "node:http";
import { spawn } from "node:child_process";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const dist = path.join(path.dirname(fileURLToPath(import.meta.url)), "dist");
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".png": "image/png", ".gz": "application/octet-stream" };
const server = http.createServer(async (req, res) => {
  let name = decodeURIComponent(new URL(req.url, "http://x").pathname);
  if (name.endsWith("/")) name += "index.html";
  const file = path.join(dist, path.normalize(name));
  try {
    if (!file.startsWith(dist + path.sep)) throw new Error("outside");
    const data = await readFile(file);
    res.writeHead(200, { "content-type": types[path.extname(file)] ?? "application/octet-stream" }).end(data);
  } catch {
    res.writeHead(404).end();
  }
}).listen(8000);

const chrome = process.env.CHROME ?? "/usr/bin/google-chrome";
const profile = await mkdtemp(path.join(tmpdir(), "mendy-chrome-"));
// Port 0: Chrome takes a free one and writes it into DevToolsActivePort.
const proc = spawn(chrome, ["--headless=new", "--no-sandbox", "--disable-dev-shm-usage", "--no-first-run", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--window-size=1280,800", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
let said = "";
proc.stderr.on("data", (d) => { said = (said + d).slice(-4000); });
let exited = null;
proc.on("exit", (code) => { exited = code; });
proc.on("error", (e) => { exited = e.message; });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// A runner may take a while to start it the first time.
let pageWs = null;
for (let i = 0; i < 300 && !pageWs && exited === null; i++) {
  await sleep(200);
  try {
    const port = (await readFile(path.join(profile, "DevToolsActivePort"), "utf8")).split("\n")[0].trim();
    const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    pageWs = list.find((t) => t.type === "page")?.webSocketDebuggerUrl;
  } catch {}
}
if (!pageWs) {
  console.log(said);
  throw new Error(`Chrome did not start: ${chrome}` + (exited === null ? " (no answer in 60 s)" : ` (it stopped with ${exited})`));
}

const ws = new WebSocket(pageWs);
await new Promise((r) => ws.addEventListener("open", r));
let next = 0;
const waiting = new Map(), log = [];
ws.addEventListener("message", (m) => {
  const msg = JSON.parse(m.data);
  if (msg.id && waiting.has(msg.id)) {
    waiting.get(msg.id)(msg);
    waiting.delete(msg.id);
  } else if (msg.method === "Runtime.consoleAPICalled") {
    const text = msg.params.args.map((a) => a.value ?? a.description ?? "").join(" ");
    log.push(text);
    console.log(text);
  } else if (msg.method === "Runtime.exceptionThrown") {
    const text = "page error: " + (msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text);
    log.push(text);
    console.log(text);
  }
});
const send = (method, params = {}) => new Promise((r) => {
  const id = ++next;
  waiting.set(id, r);
  ws.send(JSON.stringify({ id, method, params }));
});
const evaluate = async (expression) => (await send("Runtime.evaluate", { expression, returnByValue: true })).result?.result?.value;

await send("Runtime.enable");
await send("Page.enable");
await send("Page.navigate", { url: "http://localhost:8000/" });
// Started: the loading screen is gone. Stopped: it shows the error.
let result = null;
for (let i = 0; i < 300 && !result; i++) {
  await sleep(1000);
  const state = await evaluate(`(() => { const l = document.getElementById("loading"); if (!l) return document.readyState === "complete" ? "FAILED" : null; if (l.textContent.includes("stopped")) return "FAILED"; return getComputedStyle(l).display === "none" ? "PASSED" : null; })()`);
  if (state) result = state;
}
await sleep(8000);
const shot = await send("Page.captureScreenshot", { format: "png" });
if (shot.result?.data) await writeFile("screenshot.png", Buffer.from(shot.result.data, "base64"));
const text = await evaluate(`document.getElementById("loading").textContent`);
if (result === "FAILED") console.log(text);
await writeFile("browser.log", log.join("\n"));
ws.close();
proc.kill();
server.close();
console.log("RESULT:", result ?? "TIMED OUT");
process.exit(result === "PASSED" ? 0 : 1);
