// Use the locally verified distribution to regenerate, join, and challenge local records.
// Does not log in or issue a web request. Pass a NEW output directory each run.
import {readFileSync as read,writeFileSync as write,existsSync,mkdirSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {resolve,join} from 'node:path';
import assert from 'node:assert/strict';
import {connect,hash} from './business-rpc.mjs';
const [dist,archive,output,duck]=process.argv.slice(2).map(s=>resolve(s));
const biz=join(dist,'AgentOS-Business.exe'),app=join(dist,'AgentOS-Studio.exe');
mkdirSync(output);
const file=f=>join(output,f),source=f=>join(archive,f);
const save=(f,x)=>write(file(f),typeof x==='string'?x:JSON.stringify(x,null,2)+'\n',{flag:'wx'});
const readJSON=f=>JSON.parse(read(f,'utf8').replace(/^\uFEFF/,''));
function exec(cmd,args,input){
 const run=spawnSync(cmd,args,{input,encoding:'utf8',windowsHide:true,cwd:output,timeout:60000,maxBuffer:8*1024*1024});
 if(run.status!==0)throw Error('command failed: '+cmd+': '+(run.stderr||run.stdout||run.error).toString().slice(0,600));
 return run.stdout;
}
function api(action,path){
 return JSON.parse(exec(app,['--api',action,'--stdin'],JSON.stringify({path}))).result;
}
const facts={};
for(const line of read(source('web/final/components.sha256'),'utf8').trim().split(/\r?\n/)){
 const [sha,f]=line.split('  ');if(f==='AgentOS-Business.exe'||/\.(cjs|mjs)$/.test(f)){
   assert.equal(hash(read(f.endsWith('exe')?biz:join(dist,'labs/observed',f))),sha);facts[f]=sha;
 }
}
assert.equal(hash(read(app)),readJSON(source('windows-final/distribution-match.json')).releaseSha256);
const web='web/final/';
exec(biz,['discover','--trace',source(web+'trace.json'),'--views',source(web+'views.json'),'--out',file('graph.json'),'--recipe',file('recipe.json')]);
exec(biz,['compile','--trace',source(web+'trace.json'),'--recipe',file('recipe.json'),'--out',file('workflow.mcp.json')]);
exec(biz,['promote','--trace',source('adapter/trace.json'),'--select',source('adapter/select.json'),'--out',file('api.mcp.json')]);
for(const f of ['graph.json','recipe.json','workflow.mcp.json','api.mcp.json']){
 assert.equal(hash(read(file(f))),hash(read(source((f==='api.mcp.json'?'adapter/':web)+f))));
}
const graph=api('business.review',file('graph.json'));assert.equal(graph.nodes,4);assert.equal(graph.observed,3);
for(const f of ['workflow.mcp.json','api.mcp.json']){
 const preview=api('business.preview',file(f));assert.equal(preview.pack.tools.length,2);assert(preview.config);
}
const groups=[web+'events.jsonl','adapter/final/events.jsonl','windows-final/events.jsonl','fedora/events.jsonl'];
if(existsSync(source('wsl/events.jsonl')))groups.push('wsl/events.jsonl');
const events=groups.flatMap(f=>read(source(f),'utf8').trim().split(/\r?\n/).map(x=>JSON.parse(x)));
const eventsFile=es=>es.map(e=>JSON.stringify(e)).join('\n')+'\n';
save('events.jsonl',eventsFile(events));
exec(biz,['reconcile','--events',file('events.jsonl'),'--out',file('evidence.json')]);
const evidence=readJSON(file('evidence.json'));
const studio=api('business.review',file('evidence.json'));assert(studio.config);
assert.equal(studio.digest,hash(read(file('evidence.json'))));
assert.deepEqual(studio.rows,evidence.review.rows);assert(studio.rows.length>=5);
assert.equal(studio.counts.RECONCILED,2);
assert(studio.rows.every(r=>!r.autoRetry&&r.status===(r.operation.startsWith('native-')?'RECONCILED':'VERIFIED')));
const log=[];
const m=await connect(biz,file('evidence.json'),file('unused'),'',
  (req,res)=>log.push({req,res}));
try{
 assert.deepEqual(m.tools.map(t=>t.name),['evidence.review']);
 const report=await m.call('evidence.review',{});
 assert.deepEqual(report,evidence.review);
 for(const row of studio.rows)assert.deepEqual((await m.call('evidence.review',{operation:row.operation})).row,row);
}finally{await m.close()}
save('review-mcp.jsonl',eventsFile(log));
const sql=`SELECT operation, count(*) AS n, count(distinct request) AS requests,
 count(distinct entity) AS entities,
 count(distinct value) FILTER (kind in ('intent','readback','verify','effect')) AS business_values,
 count(*) FILTER (kind='verify' and source='ledger') AS verified_rows,
 count(*) FILTER (kind='readback') AS readbacks, count(*) FILTER(kind='signal') AS signals,
 count(*) FILTER (kind='unknown') AS dispatch_unknown
 FROM read_json_auto('events.jsonl',format='newline_delimited',columns={operation:'VARCHAR',request:'VARCHAR',source:'VARCHAR',kind:'VARCHAR',entity:'VARCHAR',value:'VARCHAR'})
 GROUP BY operation ORDER BY operation`;
save('crosscheck.sql',sql+';\n');
const independent=JSON.parse(exec(duck,['-no-agent','-json',':memory:',sql]));
assert.equal(independent.length,studio.rows.length);
for(const r of independent){
 const row=studio.rows.find(x=>x.operation===r.operation);
 assert.deepEqual([r.entities,r.requests,r.business_values,r.verified_rows,r.signals],[1,1,1,1,row.signals]);
 assert.equal(+row.originalUnknown,r.dispatch_unknown);
 if(!row.originalUnknown)assert.equal(r.readbacks,1);
}
save('duckdb.json',independent);
const primary=events.filter(e=>e.operation===events[0].operation);
const v=primary.find(e=>e.kind==='verify');const minus=primary.filter(x=>x!==v);
const cases=[
 ['no-ledger',minus,'PARTIAL'],['only-kernel',[primary[0],{...v,kind:'signal',source:'kernel'}],'UNKNOWN'],
 ['request',[...minus,{...v,request:'other'}],'CONFLICT'],['duplicate',[...primary,v],'CONFLICT'],
 ['changed',[...minus,{...v,value:'other'}],'CONFLICT'],['wrong-target',[...minus,{...v,entity:'other'}],'CONFLICT'],
 ['refusal',[primary[0],{...primary[0],kind:'reject'}],'REJECTED'],
 ['pending',[primary[0],{...primary[0],kind:'unknown'}],'UNKNOWN']
];
const challenges=[];
for(const [tag,events,status] of cases){
 const sample={schema:'agentos.evidence.v1',events,review:{counts:{VERIFIED:999}}};
 save(tag+'.json',sample);
 const r=api('business.review',file(tag+'.json'));assert.equal(r.rows[0].status,status);
 assert.equal(r.rows[0].autoRetry,false);
 challenges.push({tag,status,actual:r.rows[0].status});
}
save('challenges.json',challenges);
const summary={ok:true,groups,components:facts,duckdb:independent.length,events:events.length,
  counts:studio.counts,graph:{nodes:graph.nodes,edges:graph.edges,candidates:graph.candidates,observed:graph.observed},
  exactRebuild:['graph.json','recipe.json','workflow.mcp.json','api.mcp.json'],
  reviewMcpCalls:log.filter(e=>e.req.method==='tools/call').length,challenges:challenges.length};
save('summary.json',summary);console.log(JSON.stringify(summary));
