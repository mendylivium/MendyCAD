// Open the page in Chrome, wait for the result of the kernel test, take a picture.
import http from "node:http";
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import puppeteer from "puppeteer-core";

const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".png": "image/png" };
const server = http.createServer(async (req, res) => {
  const name = path.basename(new URL(req.url, "http://x").pathname) || "index.html";
  try {
    const data = await readFile(path.join("dist", name));
    res.writeHead(200, { "content-type": types[path.extname(name)] ?? "application/octet-stream" }).end(data);
  } catch {
    res.writeHead(404).end();
  }
}).listen(8000);

const log = [];
let result = null;
const browser = await puppeteer.launch({ executablePath: "/usr/bin/google-chrome", args: ["--no-sandbox", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
const page = await browser.newPage();
await page.setViewport({ width: 1280, height: 800 });
page.on("console", (m) => {
  log.push(m.text());
  console.log(m.text());
  const hit = m.text().match(/kernel test: (PASSED|FAILED)/);
  if (hit) result = hit[1];
});
page.on("pageerror", (e) => { log.push(String(e)); console.log("page error:", String(e)); });
await page.goto("http://localhost:8000/");
for (let i = 0; i < 120 && !result; i++) await new Promise((r) => setTimeout(r, 1000));
await new Promise((r) => setTimeout(r, 10000));
await page.screenshot({ path: "screenshot.png" }).catch((e) => console.log("no screenshot:", String(e)));
await writeFile("browser.log", log.join("\n"));
await browser.close();
server.close();
console.log("RESULT:", result);
process.exit(result === "PASSED" ? 0 : 1);
