import assert, { AssertionError } from 'node:assert/strict';

const identifier = value => typeof value === 'string' &&
  /^[A-Za-z0-9_.:-]+$/u.test(value) && value !== '.' && value !== '..';
const positive = value => Number.isSafeInteger(value) && value > 0;
const off = value => value === 0 || value === false;
const pairedFields = ['op', 'request', 'method', 'path', 'title', 'body'];

// A fresh repository makes a two-way check possible. Every creation must have
// a row and every row must be claimed by exactly one successful response.
export function verifyPairs(events, snapshot) {
  assert(Array.isArray(events) && events.length > 0, 'missing proxy events');
  assert(snapshot?.readOnly === true, 'snapshot must be read-only');
  const { owner, repo, repoId, issues } = snapshot;
  assert(identifier(owner) && identifier(repo) && positive(repoId), 'invalid repository identity');
  assert(Array.isArray(issues), 'missing issue rows');
  const path = `/api/v1/repos/${owner}/${repo}/issues`;
  const unclaimed = new Map();
  const numbers = new Set();
  for (const row of issues) {
    assert(positive(row?.id) && positive(row.index), 'invalid issue identity');
    assert(!unclaimed.has(row.id) && !numbers.has(row.index), 'duplicate issue id or number');
    assert(row.repoId === repoId && row.poster === owner, 'wrong repository or poster');
    assert(off(row.closed) && off(row.isPull), 'expected an open issue');
    unclaimed.set(row.id, row);
    numbers.add(row.index);
  }

  const operations = new Set();
  const pending = new Map();
  const completed = new Set();
  let created = 0, forbidden = 0, undelivered = 0;
  for (const event of events) {
    assert(event?.kind === 'send' || event?.kind === 'response', 'invalid proxy event kind');
    const { op, request, method, title, body } = event;
    assert(identifier(op) && identifier(request), 'invalid operation or request id');
    assert(method === 'POST' && event.path === path, 'unexpected method or path');
    assert(typeof title === 'string' && title.trim().length > 0, 'empty issue title');
    assert(body === `op=${op} request=${request}`, 'body does not bind operation and request');
    if (event.kind === 'send') {
      assert(!('status' in event || 'delivered' in event || 'receipt' in event), 'send has response fields');
      assert(!pending.has(request) && !completed.has(request), 'reused request');
      assert(!operations.has(op), 'reused operation');
      operations.add(op);
      pending.set(request, event);
      continue;
    }

    const send = pending.get(request);
    assert(send, 'response without a pending send');
    for (const key of pairedFields) assert(event[key] === send[key], `mismatched ${key}`);
    const { status, delivered, receipt } = event;
    assert(typeof delivered === 'boolean', 'invalid delivery flag');
    assert(status === 201 || status === 403, 'unexpected response status');
    if (!delivered) undelivered++;
    if (status === 403) {
      assert(receipt === null, 'forbidden response has a receipt');
      forbidden++;
    } else {
      // Delivery to the caller can fail after the server has committed.
      assert(positive(receipt?.id) && positive(receipt.number), 'invalid receipt identity');
      assert(receipt.poster === owner && receipt.state === 'open', 'wrong receipt poster or state');
      assert(receipt.title === title && receipt.body === body, 'receipt content mismatch');
      const row = unclaimed.get(receipt.id);
      assert(row && row.index === receipt.number, 'receipt has no unique matching issue');
      assert(row.title === title && row.body === body, 'stored content mismatch');
      unclaimed.delete(receipt.id);
      created++;
    }
    pending.delete(request);
    completed.add(request);
  }
  assert(pending.size === 0, 'send missing response');
  assert(unclaimed.size === 0, 'unclaimed issue in fresh repository');
  return { ok: true, count: completed.size, created, forbidden, undelivered };
}

export function negativeControls(events, snapshot) {
  const baseline = verifyPairs(events, snapshot);
  assert(baseline.created >= 2 && baseline.forbidden >= 1, 'controls need two creations and one denial');
  const first = events.findIndex(e => e.status === 201 && !e.delivered);
  const a = first < 0 ? events.findIndex(e => e.status === 201) : first;
  const b = events.findIndex((e, i) => i !== a && e.status === 201);
  const denied = events.findIndex(e => e.status === 403);
  const sent = events.findIndex(e => e.kind === 'send' && e.request === events[a].request);
  const row = snapshot.issues.findIndex(r => r.id === events[a].receipt.id);
  const cases = [];
  function check(name, mutate) {
    const copy = structuredClone(events);
    const db = structuredClone(snapshot);
    mutate(copy, db);
    try {
      verifyPairs(copy, db);
    } catch (error) {
      if (!(error instanceof AssertionError)) throw error;
      cases.push({ name, rejected: true, reason: error.message });
      return;
    }
    assert.fail(`negative control was accepted: ${name}`);
  }

  check('missing-send', e => e.splice(sent, 1));
  check('missing-response', e => e.splice(a, 1));
  check('duplicate-send', e => e.push(e[sent]));
  check('duplicate-response', e => e.push(e[a]));
  check('response-before-send', e => { [e[sent], e[a]] = [e[a], e[sent]]; });
  check('mixed-requests', e => { e[a].request = e[b].request; });
  check('reused-operation', e => {
    for (const item of e) {
      if (item.request !== e[denied].request) continue;
      item.op = e[a].op;
      item.body = `op=${item.op} request=${item.request}`;
    }
  });
  check('changed-response-title', e => { e[a].title += '!'; });
  check('wrong-route', e => { e[sent].path += '/other'; });
  check('invalid-delivery-flag', e => { e[a].delivered = 'false'; });
  check('swapped-receipts', e => { [e[a].receipt, e[b].receipt] = [e[b].receipt, e[a].receipt]; });
  check('wrong-receipt-number', e => { e[a].receipt.number = e[b].receipt.number; });
  check('receipt-on-denial', e => { e[denied].receipt = e[a].receipt; });
  check('committed-but-denied', e => { e[a].status = 403; e[a].receipt = null; });
  check('missing-creation-row', (_, db) => db.issues.splice(row, 1));
  check('duplicate-creation-row', (_, db) => db.issues.push(db.issues[row]));
  check('changed-stored-body', (_, db) => { db.issues[row].body += '!'; });
  check('wrong-row-repository', (_, db) => { db.issues[row].repoId++; });
  check('wrong-row-poster', (_, db) => { db.issues[row].poster += '!'; });
  check('writable-snapshot', (_, db) => { db.readOnly = false; });
  return { total: cases.length, rejected: cases.filter(c => c.rejected).length, cases };
}
