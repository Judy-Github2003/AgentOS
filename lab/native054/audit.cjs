'use strict';
// Portable archive check. No windows, processes, network or ETW session are opened.
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto');
const base=process.argv[2];
assert(base,'usage: node audit.cjs <windows-native>');
const read=n=>fs.readFileSync(path.join(base,n),'utf8');
const json=n=>JSON.parse(read(n));
const lines=n=>read(n).trim().split(/\r?\n/).map(s=>JSON.parse(s));
const sha=s=>crypto.createHash('sha256').update(s).digest('hex');

function load(){
  return {manifest:json('provenance.json'),events:lines('events.jsonl'),runs:['native-01','native-02'].map(id=>({
    report:json(id+'-reconcile.json'),mcp:lines(id+'-mcp.jsonl'),
    trace:json(id+'-user-etw.json'),raw:lines(id+'-raw-etw.jsonl')
  }))};
}

function check({manifest,events,runs}){
  assert.equal(events.length,10);
  const refs=[];
  let unknown=0;
  for(const [n,{report:r,mcp,trace,raw}] of runs.entries()){
    const op='native-0'+(n+1),req='native-r'+(n+1);
    assert.equal(r.operation,op);
    assert.equal(r.request,req);
    assert.equal(r.entity,'shipment-'+(n+1)+'/dispatch.csv');
    const ui=mcp.filter(m=>m.name==='desktop_click');
    assert.equal(ui.length,1);
    assert(ui[0].data.steps[0].dispatched&&!ui[0].data.replayed);
    assert.equal(ui[0].data.operation,op);
    assert.equal(ui[0].data.status,r.uiStatus);
    assert(['verified','UNKNOWN'].includes(r.uiStatus));
    if(r.uiStatus==='UNKNOWN')unknown++;
    assert(mcp.some(m=>m.name==='desktop_batch'&&m.data?.status==='verified'&&m.data.replayed));
    assert(mcp.some(m=>m.error==='operation_conflict'));
    assert(!mcp.some(m=>m.name==='desktop_capture'));
    const view=mcp.filter(m=>m.name==='desktop_inspect').at(-1).data;
    const ref=view.controls.find(c=>c.action==='fill'&&c.label==='Extract to:').ref;
    refs.push(ref);
    if(n===0){
      assert(mcp.some(m=>m.error==='read_only'));
      assert(mcp.some(m=>m.name==='desktop_learn'&&m.data?.inputs===1));
    }else{
      assert(mcp.some(m=>m.error==='stale_ref'));
      assert(mcp.some(m=>m.name==='desktop_resolve'&&m.data?.steps[0].ref===ref));
      assert.notEqual(refs[0],refs[1]);
    }
    assert.equal(r.recipeRebound,n===1);
    assert.equal(r.retryCount,0);assert.equal(r.submitCount,1);assert.equal(r.processExit,0);
    assert.equal(r.expected,manifest.csv);
    const rows=r.evidence.rows;
    assert.equal(rows.length,3);
    const csv=rows.map(row=>row.join(',')+'\r\n').join('');
    assert.equal(sha(csv),manifest.csv);
    assert.equal(r.evidence.bytes,Buffer.byteLength(csv));
    assert.equal(r.evidence.digest,r.expected);
    assert.equal(r.evidence.secondDigest.toLowerCase(),r.expected);
    assert.equal(r.evidence.total,18);
    assert.equal(trace.loss.eventsLost,0);assert.equal(trace.loss.logBuffersLost,0);
    assert(trace.logged.some(line=>line.includes('ownRecords=0 negative=true')));
    assert.equal(trace.events.length,4);assert.equal(raw.length,4);
    assert.deepEqual(trace.events.map(e=>e.event.stage),['bound','path_verified','invoke_requested','app_exited']);
    const provider=raw[0].provider,pid=trace.events[0].event.pid;
    assert(trace.logged.some(line=>line.includes('provider='+provider+' pid='+raw[0].pid+' ownRecords=4 negative=false')));
    for(const [i,t] of trace.events.entries()){
      assert.equal(raw[i].provider,provider);
      assert.equal(raw[i].pid,t.pid);assert.equal(raw[i].tid,t.tid);assert.equal(raw[i].filetime,t.time);
      const decoded=Buffer.from(raw[i].payloadHex,'hex').toString('utf16le');
      assert(decoded.endsWith('\0'));assert.deepEqual(JSON.parse(decoded.slice(0,-1)),t.event);
      assert.equal(t.seq,i+1);
      assert.equal(t.event.operation,op);
      assert.equal(t.event.request,req);assert.equal(t.event.pid,pid);
    }
    assert.deepEqual(events.filter(e=>e.operation===op),[
      ['desktop','intent',r.expected],
      ['desktop',r.uiStatus==='UNKNOWN'?'unknown':'effect',r.expected],
      ['app','signal','exit-0'],['etw','signal','private-observer-4'],
      ['ledger','verify',r.expected]
    ].map(([source,kind,value])=>({operation:op,request:req,entity:r.entity,source,kind,value})));
  }
  return {status:'PASS',mode:'offline',operations:runs.length,uiUnknown:unknown,independentFiles:runs.length,userEtw:8,kernelEvents:0};
}

const input=load(),result=check(input);
const broken=[
  o=>o.events.pop(),
  o=>o.events[1].kind='effect-and-not-unknown',
  o=>o.events[4].request='wrong',
  o=>o.events.push(o.events[0]),
  o=>o.runs[1].trace.events[0].event.request='wrong',
  o=>o.runs[0].raw[2].payloadHex='0000',
  o=>o.runs[0].report.evidence.rows[1][2]='30',
  o=>o.runs[0].report.retryCount=1
];
for(const change of broken){
  const copy=structuredClone(input);
  change(copy);assert.throws(()=>check(copy));
}
console.log(JSON.stringify({...result,offlineNegativeControls:broken.length},null,2));
