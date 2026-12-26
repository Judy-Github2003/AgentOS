// Cross-check archived receipts without touching a service or credentials.
import assert from 'node:assert/strict';
import {readFileSync as read} from 'node:fs';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
const root=process.argv[2],file=k=>read(join(root,k)),get=k=>JSON.parse(file(k)),sum=k=>createHash('sha256').update(file(k)).digest('hex');
const rows=k=>file(k).toString().trim().split(/\r?\n/).map(r=>JSON.parse(r));
const db=get('fedora/stopped-audit.json');
assert.deepEqual(db,get('fedora/final-audit.json'));assert.equal(db.mode,'ro');assert.equal(db.quick_check,'ok');
const stats={};
for(const d of ['flow01','flow02','holdout','repair']){
 const frames=rows(d+'/mcp.jsonl');
 for(const f of frames)assert.equal(f.req.id,f.res.id);
 const calls=frames.filter(f=>f.req.method==='tools/call');
 const payload=calls.map(f=>f.res.result.structuredContent);
 const writes=calls.filter(f=>f.req.params.arguments?._execute===true&&f.res.result.structuredContent.sent);
 const dup=payload.filter(r=>r.duplicate&&!r.sent);
 stats[d]={mcpCalls:calls.length,previews:payload.filter(r=>r.status==='PREVIEW').length,submitted:writes.length,blockedDuplicates:dup.length,denied:payload.filter(r=>r.status==='REJECTED').length,unknownDispatched:writes.filter(f=>f.res.result.structuredContent.status==='UNKNOWN').length};
 if(d.startsWith('flow')){
  const v=get(d+'/results.json');
  assert.equal(v.pack,sum('vikunja.pack.json'));assert.equal(v.result,'MCP_VERIFIED');
  assert.equal(writes.length,8);assert.equal(v.rejected1,403);assert.equal(v.rejected2,403);
  assert.equal(dup.length,2);assert.equal(v.tasks.length,3);
  for(const {req,res} of writes){
    const ack=res.result.structuredContent;
    assert.equal(ack.operation,req.params.arguments._operation);
    assert.equal(ack.retries,0);
    if(ack.status!=='REJECTED')assert(payload.some(p=>p.status==='PREVIEW'&&!p.sent&&p.fingerprint===ack.fingerprint&&p.operation===ack.operation));
  }
  assert.equal(db.projects.filter(p=>p[0]===v.project.id&&p[1]===v.project.title).length,1);
  for(const t of v.tasks){
   const found=db.tasks.filter(x=>x[0]===t.id&&x[1]===t.name&&x[2]===v.project.id&&x[3]===0);
   assert.equal(found.length,1);assert.equal(Date.parse(found[0][4].replace(' ','T')+'Z'),Date.parse(t.due));
  }
  assert(db.assigned.some(a=>a[0]===v.tasks[1].id&&a[1]===v.member.username));
  assert(db.members.some(a=>a[0]===v.project.id&&a[2]===0&&a[1]===v.member.username));
 }else if(d==='holdout'){
  const h=get(d+'/summary.json');assert.equal(h.sha256,file('freeze-before-holdout.sha256').toString().split(' ')[0].toLowerCase());
  assert.equal(h.result.sha256,sum('holdout/holdout.pack.json'));assert.equal(writes.length,1);assert.equal(dup.length,1);
  assert.equal(h.readback.appid,1);assert.equal(h.readback.priority,3);
  assert.equal(h.readback.message,'模拟批次 HV46-271 已复核');
 }else{
  const x=get(d+'/results.json');assert.equal(x.unknown.status,'UNKNOWN');assert(!x.repeat.sent);
  assert.equal(x.trace.filter(t=>t.suppressed&&t.http===201).length,1);
  assert.equal(x.projectId,db.uncertain_project);assert.equal(x.refusals.length,4);
 }
}
const b='fedora/webqa/',counts={};
for(const k of ['blind02','baseline46','ambiguous46','recovered46']){
 const f=rows(b+k+'/browser.jsonl').filter(x=>x.req.method==='tools/call');
 assert(f.every(x=>!x.r.result.isError));
 counts[k]=f.map(x=>x.req.params.name);
}
assert.equal(get(b+'ambiguous46/match.json').match.status,'ambiguous');
assert(!counts.ambiguous46.includes('browser.invoke'));
assert.equal(get(b+'recovered46/match.json').match.status,'recovered');
assert.equal(counts.recovered46.filter(x=>x==='browser.invoke').length,1);
assert.equal(rows(b+'responses.jsonl').filter(x=>x.method==='POST'&&x.status===201).length,2);
assert.equal(db.tasks.length,8);
for(const [device,receipt] of [['local','fedora/regression/local-run'],['windows','windows-browser']]){
 const result=get('fedora/regression/'+device+'-audit.json'),report=get(receipt+'/summary.json');
 assert.equal(result.outcome,'PASS');assert.equal(result.run,report.run);assert.equal(result.orders.length,2);
 assert.equal(result.lostAcknowledgement.client,'UNKNOWN');assert.equal(result.lostAcknowledgement.retries,0);
 assert.equal(report.final.active,0);
}
const n=get('final-node.json');assert.equal(n.workspaces.available,4);assert.equal(n.workspaces.browser.configuredOrigins,0);
assert(n.checks.length===4&&n.checks.every(c=>c.status==='PASS'));
assert.equal(get('package-preview.json').filter(p=>p.wrongDigestRejected&&p.digest===sum(p.item)).length,3);
console.log(JSON.stringify({outcome:'PASS',stats,counts},null,2));
