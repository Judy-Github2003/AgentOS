// Independent Mall database acceptance. No third-party Node package is required.
import { strict as assert } from "node:assert";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

const options = {
  "run-id": { type: "string" },
  "product-sn": { type: "string" },
  sku: { type: "string" },
  customer: { type: "string" },
  "order-sn": { type: "string" },
  "delivery-sn": { type: "string" },
  company: { type: "string" },
  category: { type: "string" },
  "address-detail": { type: "string" },
  "cart-receipt": { type: "string" },
  "unit-price": { type: "string", default: "19.90" },
  "pay-amount": { type: "string" },
  "initial-stock": { type: "string", default: "50" },
  quantity: { type: "string", default: "2" },
  "review-status": { type: "string", default: "1" },
  "pay-type": { type: "string" },
  phase: { type: "string", default: "final" },
  "reliability-024": { type: "boolean" },
  "hardening-025": { type: "boolean" },
  out: { type: "string" },
  help: { type: "boolean", short: "h" },
};
const { values: args } = parseArgs({ options });
if (args.help) {
  console.log(
    "Usage: node pilot/checks/mall-verify.mjs --run-id RUN --sku SKU --customer MEMBER " +
    "--order-sn ORDER --delivery-sn TRACK --company CARRIER --out NEW_FILE.json\n" +
    "Use --phase cart before checkout. Pass its output with --cart-receipt for final validation. " +
    "Use --hardening-025 --phase unpaid or --phase closed for recovery evidence. " +
    "See pilot/checks/mall-verify.md for all evidence fields and defaults.",
  );
  process.exit(0);
}

function required(name, max = 200) {
  const value = args[name];
  assert.ok(value && value.length <= max && !/[\u0000-\u001f\u007f]/u.test(value), "Invalid or missing --" + name);
  return value;
}
function whole(value, max) {
  assert.match(String(value), /^\d{1,9}$/u);
  const result = Number(value);
  assert.ok(result <= max, "Integer exceeds accepted limit");
  return result;
}
function minor(value) {
  assert.match(String(value), /^\d{1,8}(?:\.\d{1,2})?$/u, "Amount must be a nonnegative CNY decimal");
  const [yuan, change = ""] = String(value).split(".");
  return Number(yuan) * 100 + Number(change.padEnd(2, "0"));
}
function yuan(cents) {
  return (cents / 100).toFixed(2);
}
function sql(value) {
  // The value is encoded as a byte string rather than interpolated as SQL syntax.
  return "CONVERT(X'" + Buffer.from(value, "utf8").toString("hex") + "' USING utf8mb4)";
}
const out = resolve(required("out", 1024));
const run = required("run-id", 60);
assert.match(run, /^[a-z0-9][a-z0-9_-]{5,59}$/iu, "Expected a synthetic run ID");
const sku = required("sku", 64);
const customer = required("customer", 64);
const phase = args.phase;
assert.ok(["cart", "final", "unpaid", "closed"].includes(phase), "Unknown verification phase");
const recovery = ["unpaid", "closed"].includes(phase);
assert.ok(!recovery || args["hardening-025"] === true, "Recovery checks require the explicit 0.2.5 lab selector.");
const orderSn = phase !== "cart" ? required("order-sn", 64) : null;
const tracking = phase === "final" ? required("delivery-sn", 64) : null;
const carrier = phase === "final" ? required("company", 64) : null;
const quantity = whole(args.quantity, 10000);
const initialStock = whole(args["initial-stock"], 1000000);
assert.ok(quantity > 0 && initialStock >= quantity, "Quantity exceeds synthetic stock");
const unit = minor(args["unit-price"]);
const pay = args["pay-amount"] ? minor(args["pay-amount"]) : unit * quantity;
const review = whole(args["review-status"], 1);
const payType = args["pay-type"] ? whole(args["pay-type"], 2) : null;
assert.ok(payType === null || payType > 0, "Use a nonzero persisted payment type");
for (const name of ["product-sn", "category", "address-detail", "cart-receipt"]) {
  if (args[name] !== undefined) required(name, name === "cart-receipt" ? 1024 : 128);
}
assert.ok([sku, args["product-sn"], customer, tracking].some((value) =>
  value?.toUpperCase().includes(run.toUpperCase())), "One exact synthetic identifier must carry this run ID");

const hardening = args["hardening-025"] === true;
assert.ok(!hardening || !args["reliability-024"], "Choose only one dedicated lab selector.");
const reliability = hardening || args["reliability-024"] === true;
const distro = hardening ? "AgentOS-Mall-Hardening-025" : reliability ? "AgentOS-Mall-Reliability-024" : "AgentOS-Mall-Lab";
const project = hardening ? "agentos-mall-hardening-025" : reliability ? "agentos-mall-reliability-024" : "agentos-mall-lab";
const socket = "unix:///run/agentos-mall/docker.sock";
const dbName = "mall";
const principal = "mall_audit@%";
const wsl = join(process.env.SystemRoot ?? "C:/Windows", "System32", "wsl.exe");
const dockerArgs = [
  "--distribution", distro, "--user", "root", "--exec", "docker",
  "--host=" + socket, "--config=/run/agentos-mall/docker-cli",
];
function docker(command, input) {
  const result = spawnSync(wsl, [...dockerArgs, ...command], {
    input, encoding: "utf8", windowsHide: true, timeout: reliability ? 55000 : 30000, maxBuffer: 1024 * 1024,
  });
  if (result.error || result.status !== 0) {
    throw new Error("Isolated Docker/MySQL command failed (" + (result.error?.code ?? result.status) + ")");
  }
  return result.stdout.trim();
}
const found = docker([
  "ps", "--no-trunc", "--filter", "label=com.docker.compose.project=" + project,
  "--filter", "label=com.docker.compose.service=mysql", "--format", "{{.ID}}\t{{.Names}}",
]).split("\n").filter(Boolean);
assert.equal(found.length, 1, "Expected exactly one running MySQL service in the isolated Compose project");
const [container, containerName] = found[0].trim().split("\t");
assert.match(container, /^[a-f0-9]{64}$/u);
assert.match(containerName, new RegExp("^" + project + "-mysql-\\d+$", "u"));
function mysql(statement) {
  return docker([
    "exec", "-i", container, "mysql", "--defaults-extra-file=/run/mall-audit.cnf",
    "--skip-auto-rehash", "--batch", "--raw", "--skip-column-names",
    "--default-character-set=utf8mb4", "--database=" + dbName,
  ], statement + "\n").split("\n").filter(Boolean);
}
const [identityRow, ...grants] = mysql(
  "SELECT JSON_OBJECT('schema', DATABASE(), 'account', CURRENT_USER(), " +
  "'mysql_version', VERSION(), 'time_zone', @@session.time_zone); SHOW GRANTS;",
);
const identity = JSON.parse(identityRow);
assert.equal(identity.schema, dbName, "Unexpected MySQL schema");
assert.equal(identity.account, principal, "Unexpected verifying MySQL account");
const normal = grants.map((grant) => grant.replaceAll(String.fromCharCode(96), "'"));
const patterns = [
  /^GRANT USAGE ON \*\.\* TO 'mall_audit'@'%'$/iu,
  /^GRANT SELECT ON 'mall'\.\* TO 'mall_audit'@'%'$/iu,
];
assert.ok(normal.length === patterns.length && patterns.every((pattern) =>
  normal.some((grant) => pattern.test(grant))), "Verifier grants exceed SELECT on mall.* or omit the expected grant");

const productKey = "BINARY s.sku_code = BINARY " + sql(sku) +
  (args["product-sn"] ? " AND BINARY p.product_sn = BINARY " + sql(args["product-sn"]) : "");
const memberKey = "BINARY m.username = BINARY " + sql(customer);
const orderKey = phase !== "cart" ? "BINARY o.order_sn = BINARY " + sql(orderSn) : "";
const skus = "pms_sku_stock s JOIN pms_product p ON p.id = s.product_id";
const orderSource = "oms_order o JOIN ums_member m ON m.id=o.member_id";
const selects = [
  "SELECT JSON_OBJECT('kind','product','id',p.id,'name',p.name,'product_sn',p.product_sn," +
    "'sku_id',s.id,'sku',s.sku_code,'price',CAST(p.price AS CHAR),'sku_price',CAST(s.price AS CHAR)," +
    "'publish_status',p.publish_status,'verify_status',p.verify_status,'delete_status',p.delete_status," +
    "'stock',s.stock,'lock_stock',s.lock_stock,'parent_stock',p.stock,'category_id',c.id,'category',c.name," +
    "'verified_rows',(SELECT COUNT(*) FROM pms_product_vertify_record v WHERE v.product_id=p.id AND v.status=1)) " +
    "FROM " + skus + " LEFT JOIN pms_product_category c ON p.product_category_id=c.id WHERE " + productKey,
  "SELECT JSON_OBJECT('kind','member','id',m.id,'customer',m.username,'status',m.status," +
    "'created_at',CAST(m.create_time AS CHAR)) FROM ums_member m WHERE " + memberKey,
  "SELECT JSON_OBJECT('kind','cart','id',x.id,'quantity',x.quantity,'price',CAST(x.price AS CHAR)," +
    "'deletion_status',x.delete_status,'member_id',x.member_id,'sku_id',x.product_sku_id) " +
    "FROM oms_cart_item x JOIN pms_sku_stock s ON s.id=x.product_sku_id " +
    "JOIN pms_product p ON p.id=s.product_id AND p.id=x.product_id " +
    "JOIN ums_member m ON m.id=x.member_id WHERE " + productKey + " AND " + memberKey + " ORDER BY x.id",
];
if (phase === "cart") {
  selects.push(
    "SELECT JSON_OBJECT('kind','address','id',a.id,'member_id',a.member_id,'city',a.city,'region',a.region," +
    "'complete',(a.name<>'' AND a.phone_number<>'' AND a.province<>'' AND a.city<>'' " +
    "AND a.region<>'' AND a.detail_address<>'')) FROM ums_member_receive_address a " +
    "JOIN ums_member m ON m.id=a.member_id WHERE " + memberKey +
    (args["address-detail"] ? " AND BINARY a.detail_address=BINARY " + sql(args["address-detail"]) : ""),
  );
} else {
  selects.push(
    "SELECT JSON_OBJECT('kind','order','id',o.id,'order_sn',o.order_sn,'member_id',o.member_id," +
    "'customer',o.member_username,'status',o.status,'confirm_status',o.confirm_status,'delete_status',o.delete_status," +
    "'pay_type',o.pay_type,'total',CAST(o.total_amount AS CHAR),'pay_amount',CAST(o.pay_amount AS CHAR)," +
    "'company',o.delivery_company,'tracking',o.delivery_sn,'created_at',CAST(o.create_time AS CHAR)," +
    "'paid_at',CAST(o.payment_time AS CHAR),'shipped_at',CAST(o.delivery_time AS CHAR)," +
    "'received_at',CAST(o.receive_time AS CHAR),'created_epoch',UNIX_TIMESTAMP(o.create_time)," +
    "'city',o.receiver_city,'region',o.receiver_region,'address_count'," +
    "(SELECT COUNT(*) FROM ums_member_receive_address a WHERE a.member_id=o.member_id " +
    "AND BINARY a.name=BINARY o.receiver_name AND BINARY a.phone_number=BINARY o.receiver_phone " +
    "AND BINARY a.province=BINARY o.receiver_province AND BINARY a.city=BINARY o.receiver_city " +
    "AND BINARY a.region=BINARY o.receiver_region AND BINARY a.detail_address=BINARY o.receiver_detail_address)" +
    (args["address-detail"] ? ",'expected_detail_match', BINARY o.receiver_detail_address=BINARY " +
      sql(args["address-detail"]) : "") + ") FROM " + orderSource +
    " WHERE " + orderKey + " AND " + memberKey,
    "SELECT JSON_OBJECT('kind','line','id',i.id,'order_id',i.order_id,'order_sn',i.order_sn," +
    "'product_id',i.product_id,'product_sn',i.product_sn,'sku_id',i.product_sku_id,'sku',i.product_sku_code," +
    "'quantity',i.product_quantity,'price',CAST(i.product_price AS CHAR),'real_amount',CAST(i.real_amount AS CHAR)," +
    "'category_id',i.product_category_id) FROM oms_order_item i JOIN oms_order o ON o.id=i.order_id " +
    "JOIN ums_member m ON m.id=o.member_id WHERE " + orderKey + " AND " + memberKey + " ORDER BY i.id",
    "SELECT JSON_OBJECT('kind','history','id',h.id,'order_id',h.order_id,'status',h.order_status," +
    "'at',CAST(h.create_time AS CHAR),'operator_recorded',h.operate_man IS NOT NULL AND h.operate_man<>'') " +
    "FROM oms_order_operate_history h JOIN oms_order o ON o.id=h.order_id " +
    "JOIN ums_member m ON m.id=o.member_id WHERE " + orderKey + " AND " + memberKey + " ORDER BY h.create_time,h.id",
  );
  if (reliability) {
    selects.push(
      "SELECT JSON_OBJECT('kind','duplicate_probe','order_count',COUNT(*)) FROM " +
      orderSource + " WHERE " + memberKey,
    );
  }
}

const started = Date.now();
const snapshot = mysql("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY;\n" +
  selects.join(";\n") + ";\nROLLBACK;").map((line) => JSON.parse(line));
const capturedAt = new Date().toISOString();
const groups = Object.groupBy(snapshot, (row) => row.kind);
const checks = [];
const notes = [];
let timestampPolicy;
function check(field, passed) {
  checks.push({ field, passed: Boolean(passed) });
}
function exactlyOne(kind) {
  const rows = groups[kind] ?? [];
  check(kind + "_row_unique", rows.length === 1);
  return rows.length === 1 ? rows[0] : {};
}
function isAmount(value, expected) {
  return typeof value === "string" && /^\d{1,8}(?:\.\d{1,2})?$/u.test(value) && minor(value) === expected;
}
const product = exactlyOne("product");
const member = exactlyOne("member");
check("product_is_published", product.publish_status === 1 && product.delete_status === 0);
check("product_review_state", product.verify_status === review);
check("product_prices", isAmount(product.price, unit) && isAmount(product.sku_price, unit));
check("product_sku", product.sku === sku && (!args["product-sn"] || product.product_sn === args["product-sn"]));
check("product_category", Boolean(product.category_id && product.category) &&
  (!args.category || product.category === args.category));
check("enabled_synthetic_customer", member.customer === customer && member.status === 1 && member.created_at);
check("sku_inventory_and_locks", product.stock === initialStock - (phase === "final" ? quantity : 0) &&
  product.lock_stock === (phase === "unpaid" ? quantity : 0));
if (review === 1 && product.verify_status === 1 && !product.verified_rows) {
  notes.push("The approved product status is persisted. No corresponding approval-history row was observed.");
}
if (review === 0) notes.push("The expected review state is unchecked.");
const cart = groups.cart ?? [];
if (phase === "cart") {
  const match = cart.filter((row) => row.deletion_status === 0);
  check("active_cart_line", match.length === 1 && match[0].quantity === quantity && isAmount(match[0].price, unit));
  check("saved_address", (groups.address ?? []).some((row) => (row.complete === true || row.complete === 1) && row.member_id === member.id));
} else if (recovery) {
  const order = exactlyOne("order");
  const line = exactlyOne("line");
  const history = groups.history ?? [];
  const absent = value => value === null || value === "";
  check("customer_identity", order.customer === customer && order.member_id === member.id);
  check("one_order_for_synthetic_customer", groups.duplicate_probe?.[0]?.order_count === 1);
  check("unpaid_or_closed_status", order.status === (phase === "unpaid" ? 0 : 4) &&
    order.confirm_status === 0 && order.delete_status === 0);
  check("no_payment", order.pay_type === 0 && absent(order.paid_at));
  check("no_shipment_or_receipt", [order.company, order.tracking, order.shipped_at, order.received_at].every(absent));
  check("no_payment_shipment_or_receipt_history", history.every(row => row.order_id === order.id &&
    (row.status === 0 || (phase === "closed" && row.status === 4))));
  check("order_totals", isAmount(order.total, unit * quantity) && isAmount(order.pay_amount, pay));
  check("order_address_matches_saved", order.address_count === 1 &&
    (!args["address-detail"] || (order.expected_detail_match === true || order.expected_detail_match === 1)));
  check("order_line_references", Boolean(order.id && product.id && product.sku_id && product.category_id) &&
    line.order_id === order.id && line.order_sn === orderSn && line.product_id === product.id &&
    line.sku_id === product.sku_id && line.product_sn === product.product_sn &&
    line.sku === sku && line.category_id === product.category_id);
  check("line_quantity_and_price", line.quantity === quantity &&
    isAmount(line.price, unit) && isAmount(line.real_amount, unit));
  check("checkout_cleared_active_cart", !cart.some(row => row.deletion_status === 0));
  check("dedicated_database_time_zone", identity.time_zone === "+08:00");
  notes.push("Recovery readback did not execute payment, cancellation, shipment or stock writes.");
} else {
  const order = exactlyOne("order");
  const line = exactlyOne("line");
  const history = groups.history ?? [];
  const orderedDates = [order.created_at, order.paid_at, order.shipped_at, order.received_at];
  check("customer_identity", order.customer === customer && order.member_id === member.id);
  check("order_received", order.status === 3 && order.confirm_status === 1 && order.delete_status === 0);
  check("payment_recorded", [1, 2].includes(order.pay_type) && (!payType || order.pay_type === payType) && order.paid_at);
  check("order_totals", isAmount(order.total, unit * quantity) && isAmount(order.pay_amount, pay));
  check("shipment_details", order.company === carrier && order.tracking === tracking);
  check("order_address_matches_saved", order.address_count > 0 && (!args["address-detail"] || (order.expected_detail_match === true || order.expected_detail_match === 1)));
  const rawChronology = orderedDates.every((date, i) => typeof date === "string" &&
    (i === 0 || date >= orderedDates[i - 1]));
  if (reliability) {
    const toSeconds = value => typeof value === "string" && /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/u.test(value)
      ? Date.parse(value.replace(" ", "T") + "+08:00") / 1000 : NaN;
    const [created, paid, dispatch, received] = orderedDates.map(toSeconds);
    const shipmentEvents = history.filter(row => row.status === 2);
    const event = shipmentEvents.length === 1 ? toSeconds(shipmentEvents[0].at) : NaN;
    const delta = dispatch - event;
    timestampPolicy = {
      precisionSeconds: 1, rawLifecycleNondecreasing: rawChronology,
      verifiedShipmentEvent: shipmentEvents[0]?.at ?? null, dispatchMinusEventSeconds: Number.isFinite(delta) ? delta : null,
    };
    check("lifecycle_chronological", [created, paid, event, dispatch, received].every(Number.isFinite) &&
      created <= paid && paid <= event && event <= received && Math.abs(delta) <= 1);
  } else {
    check("lifecycle_chronological", rawChronology);
  }
  check("order_line_references", Boolean(order.id && product.id && product.sku_id && product.category_id) &&
    line.order_id === order.id && line.order_sn === orderSn &&
    line.product_id === product.id && line.sku_id === product.sku_id &&
    line.product_sn === product.product_sn && line.sku === sku && line.category_id === product.category_id);
  check("line_quantity_and_price", line.quantity === quantity && isAmount(line.price, unit));
  check("shipment_in_history", history.some((row) =>
    row.order_id === order.id && row.status === 2 && Boolean(row.operator_recorded) &&
    row.at >= order.paid_at && row.at <= order.received_at));
  check("history_is_coherent", history.every((row, i) =>
    [0, 1, 2, 3].includes(row.status) && row.at >= order.created_at && row.at <= order.received_at &&
    (i === 0 || row.status >= history[i - 1].status)));
  check("checkout_cleared_active_cart", !cart.some((row) => row.deletion_status === 0));
  if (reliability) {
    check("one_order_for_synthetic_customer", groups.duplicate_probe?.[0]?.order_count === 1);
    check("exactly_one_shipment_event", history.filter((row) => row.status === 2).length === 1);
    check("dedicated_database_time_zone", identity.time_zone === "+08:00");
    notes.push("The unique shipment event anchors the observed lifecycle. The dispatch SQL timestamp can be one tick from the shipment event. Raw timestamps and their delta remain in the receipt.");
    notes.push("Equal seconds establish nondecreasing time only. Adapter receipts separately record phase ordering.");
  }
  if (cart.length) {
    check("historical_cart_line", cart.some((row) => row.deletion_status === 1 &&
      row.quantity === quantity && isAmount(row.price, unit)));
  }
  if (args["cart-receipt"]) {
    const previous = JSON.parse(readFileSync(args["cart-receipt"], "utf8"));
    const before = previous.rows?.cart?.filter((row) => row.deletion_status === 0) ?? [];
    check("pre_checkout_snapshot_matches", previous.ok === true && previous.phase === "cart" &&
      previous.run_id === run && previous.account?.account === principal && previous.isolation?.container === container &&
      before.length === 1 && before[0].member_id === member.id && before[0].sku_id === product.sku_id &&
      before[0].quantity === quantity && isAmount(before[0].price, unit) &&
      Date.parse(previous.captured_at) / 1000 <= Number(order.created_epoch) + 1);
  } else if (!cart.length) {
    notes.push("The final snapshot contains no cart row. A separate pre-checkout cart capture was unavailable.");
  }
  const recorded = new Set(history.map((row) => row.status));
  const missing = [0, 1, 3].filter((state) => !recorded.has(state));
  if (missing.length) {
    notes.push("No order-history rows for states: " + missing.join(", ") + ". Order lifecycle fields were checked independently.");
  }
  notes.push("The database stores paid state and payment type. The locally simulated nature of payment is evidenced by the app configuration and captured requests.");
}
const result = {
  ok: checks.every((item) => item.passed),
  run_id: run,
  phase,
  captured_at: capturedAt,
  db_read_ms: Date.now() - started,
  account: { ...identity, privileges: ["USAGE on *.*", "SELECT on mall.*"] },
  isolation: { distro, project, socket, container, container_name: containerName },
  expected: { customer, sku, order_sn: orderSn, delivery_sn: tracking, company: carrier,
    quantity, initial_stock: initialStock, unit_price: yuan(unit), pay_amount: yuan(pay), review_status: review },
  rows: groups,
  checks,
  notes,
  ...(timestampPolicy ? { timestamp_policy: timestampPolicy } : {}),
};
writeFileSync(out, JSON.stringify(result, null, 2) + "\n", { flag: "wx" });
console.log(JSON.stringify({ ok: result.ok, run_id: run, order_sn: orderSn,
  checked: checks.length, failed: checks.filter((item) => !item.passed).map((item) => item.field), out }));
if (!result.ok) process.exitCode = 1;
