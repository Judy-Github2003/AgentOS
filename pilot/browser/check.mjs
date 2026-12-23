import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { once } from "node:events";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { createRequire } from "node:module";

const require = createRequire("/opt/agentos-browser/npm/package.json");
const { chromium } = require("playwright");
const metadata = JSON.parse(
  await readFile(
    "/opt/agentos-browser/npm/node_modules/playwright-core/browsers.json",
    "utf8",
  ),
);
const path = process.argv[2];
assert.ok(path, "provide evidence directory");
await mkdir(path, { recursive: true });
const profile = await mkdtemp(join(tmpdir(), "agentos-pilot-browser-"));
const separate = await mkdtemp(join(tmpdir(), "agentos-pilot-browser-"));
const sample = Buffer.from("AgentOS 采购附件 " + randomUUID(), "utf8");
const checks = {};
const watch = async (name, fn) => {
  const start = performance.now();
  const result = await fn();
  checks[name] = Math.round(performance.now() - start);
  return result;
};
let uploaded = null;
const fixture = createServer(async (req, res) => {
  if (req.url === "/upload" && req.method === "POST") {
    let length = 0;
    const chunks = [];
    for await (const chunk of req) {
      length += chunk.length;
      if (length > 32768) {
        res.writeHead(413).end();
        return;
      }
      chunks.push(chunk);
    }
    uploaded = Buffer.concat(chunks);
    res.end("received");
  } else if (req.url === "/download" && uploaded) {
    res
      .writeHead(200, {
        "Content-Disposition": "attachment; filename=readback.txt",
        "Content-Type": "application/octet-stream",
      })
      .end(uploaded);
  } else {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" })
      .end(`<meta charset="utf-8"><style>h1{font-family:"Noto Sans CJK SC";font-size:36px}</style>
      <h1>采购附件与中文字体</h1><input type=file id=file><button id=send>上传</button><a href=/download>下载</a><output></output>
      <script>document.querySelector("#send").onclick=async()=>{const r=await fetch('/upload',{method:'POST',body:document.querySelector('#file').files[0]});document.querySelector('output').textContent=await r.text();};</script>`);
  }
});
fixture.listen(0, "127.0.0.1");
await once(fixture, "listening");
const url = "http://127.0.0.1:" + fixture.address().port;
let browser;
try {
  browser = await watch("launch", () =>
    chromium.launchPersistentContext(profile, {
      headless: true,
      acceptDownloads: true,
    }),
  );
  const page = await browser.newPage();
  await watch("fixture_navigation", () =>
    page.goto(url, { waitUntil: "domcontentloaded" }),
  );
  await watch("upload", async () => {
    await page
      .locator("#file")
      .setInputFiles({
        name: "capture.txt",
        mimeType: "text/plain",
        buffer: sample,
      });
    await page.locator("#send").click();
    await page.locator("output").getByText("received").waitFor();
    assert.deepEqual(uploaded, sample);
  });
  await watch("download", async () => {
    const download = page.waitForEvent("download");
    await page.getByText("下载").click();
    const file = await download;
    await file.saveAs(join(profile, "readback.txt"));
    assert.deepEqual(await readFile(join(profile, "readback.txt")), sample);
  });
  const cdp = await browser.newCDPSession(page);
  await cdp.send("DOM.enable");
  await cdp.send("CSS.enable");
  const { root } = await cdp.send("DOM.getDocument");
  const { nodeId } = await cdp.send("DOM.querySelector", {
    nodeId: root.nodeId,
    selector: "h1",
  });
  const fonts = (await cdp.send("CSS.getPlatformFontsForNode", { nodeId }))
    .fonts;
  assert.ok(
    fonts.some(
      (f) => f.familyName.includes("Noto Sans CJK") && f.glyphCount > 0,
    ),
    JSON.stringify(fonts),
  );
  await page.screenshot({ path: join(path, "browser-cn.png") });
  await page.evaluate(() =>
    localStorage.setItem("agentos-session", "profile-one"),
  );
  const other = await chromium.launchPersistentContext(separate, {
    headless: true,
  });
  try {
    const second = await other.newPage();
    await second.goto(url);
    assert.equal(
      await second.evaluate(() => localStorage.getItem("agentos-session")),
      null,
    );
  } finally {
    await other.close();
  }
  const erp = {};
  for (const [name, endpoint] of [
    ["odoo", "http://127.0.0.1:18189/web/login"],
    ["dolibarr", "http://127.0.0.1:18181/"],
  ]) {
    const response = await watch(name + "_navigation", () =>
      page.goto(endpoint, { waitUntil: "domcontentloaded" }),
    );
    assert.equal(response.status(), 200);
    await page.locator("input[type=password]").first().waitFor();
    erp[name] = {
      status: response.status(),
      title: await page.title(),
      login_form: true,
    };
  }
  const receipt = {
    playwright: require("playwright/package.json").version,
    chromium: metadata.browsers.filter((b) => b.name.startsWith("chromium")),
    headless: true,
    upload_download_equal: true,
    sha256: createHash("sha256").update(sample).digest("hex"),
    bytes: sample.length,
    fonts,
    profile_isolation: true,
    erp,
    ms: checks,
  };
  await writeFile(
    join(path, "browser.json"),
    JSON.stringify(receipt, null, 2) + "\n",
  );
  console.log(JSON.stringify(receipt));
} finally {
  await browser?.close();
  fixture.closeAllConnections();
  fixture.close();
  await rm(profile, { recursive: true, force: true });
  await rm(separate, { recursive: true, force: true });
}
