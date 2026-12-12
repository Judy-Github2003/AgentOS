import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { execute, readJson, writeJson } from "./mall-campaign-lib.mjs";

const args = parseArgs({ options: {
  admin: { type: "string" }, frozen: { type: "string" }, current: { type: "string" }, out: { type: "string" },
} }).values;
assert.ok(args.admin && args.frozen && args.current && args.out, "Supply --admin --frozen --current --out");
const target = "81fc17e5a19f452bd854b106a9d59fa1ed5c7eac";
const verified = await execute("git.exe", ["-C", args.admin, "rev-parse", "HEAD"]).done;
assert.equal(verified.code, 0);
assert.equal(verified.stdout.trim(), target);
const file = "src/views/oms/order/deliverOrderList.vue";
const pinnedSource = await execute("git.exe", ["-C", args.admin, "show", target + ":" + file]).done;
assert.equal(pinnedSource.code, 0);
assert.match(pinnedSource.stdout, /deliverySn\s*:\s*item\.orderSn/);
const frozenBytes = await readFile(args.frozen);
const before = JSON.parse(frozenBytes);
assert.equal(before.rows.order[0].tracking, before.rows.order[0].order_sn);
assert.equal(before.checks.find(check => check.field === "shipment_details").passed, false);
const after = await readJson(args.current);
assert.equal(after.ok, true);
assert.equal(after.isolation.distro, "AgentOS-Mall-Reliability-024");
assert.match(after.rows.order[0].tracking, /^AGENTOS-TRACK-MALL-024-/);
assert.notEqual(after.rows.order[0].tracking, after.rows.order[0].order_sn);
await writeJson(args.out, {
  verified: true, target, path: file, pinnedBrowserMapping: "deliverySn: item.orderSn",
  frozenReceiptSha256: createHash("sha256").update(frozenBytes).digest("hex"),
  browserOrder: before.rows.order[0].order_sn, adapterOrder: after.rows.order[0].order_sn,
  adapterExpectedTracking: after.expected.delivery_sn, adapterPersistedTracking: after.rows.order[0].tracking,
});
