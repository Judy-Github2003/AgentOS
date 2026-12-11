// Exercise the built desktop application's own local WebView with an isolated test profile.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const [exe, outputDir] = process.argv.slice(2);
assert.ok(exe && outputDir);
await mkdir(outputDir, { recursive: true });
const reservation = createServer();
reservation.listen(0, "127.0.0.1");
await once(reservation, "listening");
const port = reservation.address().port;
await new Promise((resolve) => reservation.close(resolve));
const profile = await mkdtemp(join(tmpdir(), "agentos-studio-test-"));
const app = spawn(exe, [], {
  windowsHide: true,
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: profile,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
      "--remote-debugging-address=127.0.0.1 --remote-debugging-port=" + port,
  },
});
let socket;
const pending = new Map();
let seq = 0;
async function until(fn) {
  const end = Date.now() + 30000;
  let cause;
  while (Date.now() < end) {
    if (app.exitCode !== null)
      throw Error("Studio exited with code " + app.exitCode);
    try {
      const result = await fn();
      if (result) return result;
    } catch (e) {
      cause = e;
    }
    await delay(200);
  }
  throw Error("Timed out waiting for Studio. " + (cause?.message ?? ""));
}
async function cdp(method, params) {
  const id = ++seq;
  const promise = new Promise((resolve, reject) =>
    pending.set(id, { resolve, reject }),
  );
  socket.send(JSON.stringify({ id, method, params }));
  return promise;
}
async function evaluate(expression) {
  const r = await cdp("Runtime.evaluate", { expression, returnByValue: true });
  if (r.exceptionDetails) throw Error(r.exceptionDetails.text);
  return r.result.value;
}
const click = (text) =>
  evaluate(
    "(()=>{const b=[...document.querySelectorAll('button')].find(x=>x.textContent===" +
      JSON.stringify(text) +
      ");if(!b||b.disabled)return false;b.click();return true})()",
  );
try {
  const target = await until(async () => {
    const tabs = await (
      await fetch("http://127.0.0.1:" + port + "/json/list")
    ).json();
    return tabs.find(
      (t) =>
        t.type === "page" && /^https?:\/\/tauri\.localhost(?:\/|$)/.test(t.url),
    );
  });
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await once(socket, "open");
  socket.onmessage = (event) => {
    const m = JSON.parse(event.data);
    const job = pending.get(m.id);
    if (!job) return;
    pending.delete(m.id);
    if (m.error) job.reject(Error(m.error.message));
    else job.resolve(m.result);
  };
  await until(() =>
    evaluate(
      "!!document.querySelector('nav') && document.querySelector('pre')?.innerText.includes('registered')",
    ),
  );
  await until(() => click("工具与连接"));
  await until(() => click("读取工具"));
  await until(() =>
    evaluate(
      "document.querySelector('pre')?.innerText.includes('inputSchema')",
    ),
  );
  const list = JSON.parse(
    await evaluate("document.querySelector('pre').innerText"),
  );
  assert.deepEqual(list.tools.map((t) => t.name).sort(), [
    "journal.append",
    "journal.read",
    "runtime.health",
  ]);
  await until(() => click("调用 runtime.health"));
  await until(() =>
    evaluate(
      "document.querySelector('pre')?.innerText.includes('structuredContent')",
    ),
  );
  const health = JSON.parse(
    await evaluate("document.querySelector('pre').innerText"),
  ).structuredContent;
  assert.equal(health.ok, true);
  assert.equal(health.result.journal, "ok");
  assert.ok(health.result.uid > 0);
  const picture = await cdp("Page.captureScreenshot", { format: "png" });
  await writeFile(
    join(outputDir, "studio.png"),
    Buffer.from(picture.data, "base64"),
  );
  console.log(
    JSON.stringify({
      title: await evaluate("document.title"),
      url: target.url,
      tools: list.tools.map((t) => t.name),
      health,
    }),
  );
} finally {
  socket?.close();
  app.kill();
}
