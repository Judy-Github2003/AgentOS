import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { join } from "node:path";
import { writeFile, mkdir } from "node:fs/promises";

const { chromium } = createRequire("/opt/agentos-browser/npm/package.json")(
  "playwright",
);
const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
const input = JSON.parse(Buffer.concat(chunks).toString("utf8"));
const [out] = process.argv.slice(2);
assert.ok(out);
await mkdir(out, { recursive: true });
const browser = await chromium.launch({ headless: true });
const report = {};
try {
  for (const [name, conf] of Object.entries(input)) {
    const ctx = await browser.newContext();
    try {
      const page = await ctx.newPage();
      const t = performance.now();
      await page.goto(conf.login_url);
      await page
        .locator(name === "odoo" ? "input[name=login]" : "input[name=username]")
        .fill(conf.login);
      const field = page.locator("input[type=password]").first();
      await field.fill(conf.password);
      await field.press("Enter");
      await page
        .locator("input[type=password]")
        .first()
        .waitFor({ state: "detached", timeout: 20000 });
      const response = await page.goto(conf.record_url);
      assert.equal(response.status(), 200);
      await page
        .getByText(conf.reference, { exact: false })
        .first()
        .waitFor({ timeout: 15000 });
      assert.equal(await page.locator("input[type=password]").count(), 0);
      await page.screenshot({
        path: join(out, "browser-" + name + "-record.png"),
      });
      report[name] = {
        status: 200,
        reference: conf.reference,
        surface: "authenticated reader",
        ms: Math.round(performance.now() - t),
      };
    } finally {
      await ctx.close();
    }
  }
  await writeFile(
    join(out, "browser-erp.json"),
    JSON.stringify(report, null, 2) + "\n",
  );
  console.log(JSON.stringify(report));
} finally {
  await browser.close();
}
