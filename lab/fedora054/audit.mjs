// Offline receipt check. Does not run SSH or read an application's live data.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
const root = process.argv[2];
assert(root, 'node audit.mjs <Fedora evidence directory>');
const bytes = name => readFileSync(join(root, name));
const read = name => JSON.parse(bytes(name).toString('utf8'));
const sha = b => createHash('sha256').update(b).digest('hex');
const journal = bytes('events.jsonl').toString('utf8').trim().split(/\r?\n/).map(s => JSON.parse(s));
const formal = read('caldav.json'), repeat = read('repeat.json');
assert.notEqual(formal.uid, repeat.uid);
assert.notEqual(formal.operation, repeat.operation);
assert.notEqual(formal.request, repeat.request);
assert.equal(journal.length, 5);
assert.deepEqual(journal.map(e => [e.source,e.kind]),
  [['api','intent'],['api','effect'],['kernel','signal'],['api','readback'],['ledger','verify']]);
for (const e of journal) {
  assert.equal(e.operation, formal.operation);
  assert.equal(e.request, formal.request);
  assert.equal(e.entity, formal.uid);
  assert.equal(e.value, e.kind === 'signal' ? 'IN_MOVED_TO' : formal.ledger.title+' '+formal.ledger.day);
}
for (const [rec, title, link] of [[formal,'ledger.ics.txt','ssh-check.json'],[repeat,'repeat.ics.txt','ssh-repeat.json']]) {
  assert.equal(rec.status,'PASS');
  assert.equal(rec.stopped,true);
  assert.equal(rec.calendarCreated,201);
  assert.deepEqual(rec.tools,['calendar_schedule','calendar_read']);
  assert.deepEqual(rec.calls.map(s=>s.reply.status),
    ['ABSENT','PREVIEW','ACK','ACK','ACK','CONFLICT','REJECTED','UNKNOWN','ACK']);
  assert.deepEqual(rec.calls.filter(s=>s.reply.code).map(s=>s.reply.code),[404,201,200,412,200]);
  for (const i of [1,4,5,7]) assert.equal(rec.calls[i].reply.sent, false);
  for (const [i,c] of rec.calls.entries()) {
    assert.equal(c.arguments.key,rec.uid);
    if (i!==2) assert.equal(c.inotify.length,0);
  }
  assert.equal(rec.calls[2].arguments.operation,rec.operation);
  assert.equal(rec.calls[2].inotify.length,1);
  assert.equal(rec.calls[2].inotify[0].name,rec.ledger.filename);
  assert.deepEqual(rec.calls[2].inotify[0].flags,['IN_MOVED_TO']);
  const blob = bytes(title), lines = blob.toString('utf8').split(/\r?\n/);
  assert.equal(sha(blob), rec.ledger.sha256);
  assert.deepEqual(rec.ledger,rec.afterRestart);
  assert.equal(rec.ledger.records,1);
  assert.equal(rec.ledger.uid,rec.uid);
  for (const line of ['UID:'+rec.uid, 'SUMMARY:'+rec.ledger.title, 'DTSTART;VALUE=DATE:'+rec.ledger.day])
    assert.equal(lines.filter(s=>s===line).length, 1);
  const ssh=read(link);
  assert.deepEqual(ssh.tools,['calendar_read']);
  assert.equal(ssh.sha256,rec.ledger.sha256);
  assert(ssh.originalUnchanged && ssh.stopped);
  for (const r of [ssh, rec.calls[3].reply, rec.calls[8].reply]) {
    assert.equal(r.key,rec.uid);
    assert.equal(r.code,200);
    assert.equal(r.title,rec.ledger.title);
    assert.equal(r.day,rec.ledger.day);
  }
}
assert.equal(read('initial-mcp-failure.json').status,'INCOMPLETE');
assert.match(read('preflight.json').negativeDigest,/refusing replay/);
console.log(JSON.stringify({status:'PASS',kind:'offline',rounds:2,localMcpCalls:18,sshReadbacks:2,
  kernelFileMoves:2,bpf:false,recorder:formal.os,priorFailureRetained:true},null,2));
