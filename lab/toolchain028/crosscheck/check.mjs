import {readFileSync,writeFileSync,mkdirSync,readdirSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import assert from 'node:assert/strict';

process.chdir(fileURLToPath(new URL('.',import.meta.url)));
const init=process.argv.includes('--freeze');
const replay=process.argv.includes('--replay');
assert(!(init&&replay),'Replaying existing receipts must never regenerate them');
const root=path.join(process.env.LOCALAPPDATA,'AgentOS-Discovery-Lab','integration-028');
const duck=process.env.AGENTOS_DUCKDB || path.join(root,'platform','duckdb.exe');
const adapter=path.join(root,'bin','agentos-kanboard.exe');
const generator=process.env.AGENTOS_ACP_GENERATOR || path.join(process.env.USERPROFILE,'Downloads','AgentOS-MCP-Console-0.2.7','agentos-acp-generator.exe');
const bytes=p=>readFileSync(p);
const read=p=>JSON.parse(bytes(p));
const sha=data=>createHash('sha256').update(data).digest('hex');
const hash=p=>sha(bytes(p));
const encode=o=>JSON.stringify(o,null,2)+'\n';
function frozen(p,data){
  if(init)writeFileSync(p,data,{flag:'wx'});
  else assert.equal(bytes(p).toString().replaceAll('\r\n','\n'),data.toString().replaceAll('\r\n','\n'),p);
}
function run(exe,args,input=''){
  const out=spawnSync(exe,args,{input,encoding:'utf8',timeout:20000,windowsHide:true});
  assert.equal(out.status,0,out.stderr||out.error?.message);
  return out.stdout.trim();
}
const sources=[
  ['../evidence/kb-028.jsonl','9b4a1541067fb08186840be5c1fe2f1f84c75e8ce27401f13b46c1613a0a6366'],
  ['../browser/evidence/board.json','227f7fd09873d9b5618b44a39c87b62ad85679f7436e9aac65067a32d20b0621'],
  ['../browser/evidence/inspector-rust.json','2934b11db89f6d1761fcb1b7c406143a90b1b8127eba1934442506d15908a1aa']
];
if(init) mkdirSync('freeze');
const index=[];
for(const [p,h] of sources){
  const value=bytes(replay?'freeze/'+path.basename(p):p).toString().replaceAll('\r\n','\n');
  assert.equal(sha(value),h,'Reviewed source changed: '+p);
  const name=path.basename(p);
  frozen('freeze/'+name,value);
  index.push(h+'  '+name);
}
const inspector=read('freeze/inspector-rust.json');
if(!replay)assert.equal(hash(adapter),inspector.binarySha256,'Unexpected adapter build');
assert.equal(hash(duck),'b2b1e558a07c2a5978d01b52b1738b1573019b79b701e497a1a11631324cd924');
const generatorDigest='3d4d2c4efe1f25fa1a4aa2a2c6b2f0e50dc64ec04142bcf8c54702f32c8ce9df';
if(!replay)assert.equal(hash(generator),generatorDigest);
let sql=bytes('crosscheck.sql').toString();
if(replay) for(const [p] of sources)sql=sql.replaceAll(p,'freeze/'+path.basename(p));
const result=JSON.parse(run(duck,['-no-agent','-no-init','-batch','-json',':memory:','-c',sql]));
assert.equal(result.length,10);
assert.deepEqual(result.filter(x=>x.verified).map(x=>x.scenario),['observed']);
const row=id=>result.find(x=>x.scenario===id);
assert.equal(+row('retry_after_unknown').nonreads_after_unknown,1);
assert.equal(+row('missing_lookup').reads_after_unknown,0);
assert.equal(row('swapped_operation').matched_rows,0);
assert.equal(row('changed_duplicate').duplicate_pairs,0);
assert.equal(row('repeated_card').bridge_cards,3);
assert.equal(row('wrong_title').matched_operations,1);
assert.equal(row('wrong_task_id').matched_operations,1);
assert.equal(row('missing_aria').aria_links,1);
assert.notEqual(row('repeated_request').requests,row('repeated_request').unique_requests);
frozen('freeze/duckdb.json',encode(result));
index.push(hash('freeze/duckdb.json')+'  duckdb.json');

// tools/list only. No tools/call, adapter startup does not need a business identity.
const list=replay?read('freeze/tools-list.json'):JSON.parse(run(adapter,['mcp'],JSON.stringify({jsonrpc:'2.0',id:7,method:'tools/list',params:{}})+'\n'));
assert.equal(list.id,7);
const actual=list.result.tools;
assert.deepEqual(actual.map(t=>t.name),inspector.names);
assert.deepEqual(actual.map(t=>t.annotations.readOnlyHint),[true,true,true,false]);
frozen('freeze/tools-list.json',encode(list));
index.push(hash('freeze/tools-list.json')+'  tools-list.json');
frozen('freeze/SHA256SUMS.txt',index.join('\n')+'\n');

const legacy=[{
 id:'kanboard-028',version:'0.2.8',instance_id:'kanboard-synthetic-028',erp_version:'1.2.58',enabled:false,
 license:'Internal local experiment, unsigned and inactive. Adapter dependencies recorded in Cargo.lock.',
 permissions:['project_member'],capabilities:inspector.names
}];
if(!replay)assert.deepEqual(Object.keys(legacy[0]).sort(),Object.keys(read('../../../pilot/lab/acp.json')[0]).sort());
frozen('acp.json',encode(legacy));
const firstPreview=JSON.parse(bytes('freeze/kb-028.jsonl').toString().split('\n')[2]).reply;
const args={operationId:firstPreview.plan.operationId,title:firstPreview.plan.title};
const definitions=[
 ['getProjectById',['unconfirmed','synthetic-project-confirmed'],'Read project 1. Require identifier AGENTOS028 and synthetic name.','Repeatable identity read.','Check project scope and status against the Inspector record.',{}],
 ['getTaskByReference',['operation-known','verified-or-unresolved'],'Project read permission plus local read-only SQLite verification.','Repeatable lookup only. After UNKNOWN never reissue task_create.','One matching project, reference, task ID and exact title across API and SQLite. Cross-check the visible ID and title.',{operationId:args.operationId}],
 [null,['proposed','previewed'],'Local validation. project_member is required to execute the change.','Read only. A changed plan requires a new preview.','Check willWrite=false, project 1, title, operationId and preview digest.',args],
 ['createTask',['previewed','verified-or-unknown'],'Synthetic project 1 only. Require project_member and a matching previewId.','Reserve operationId with a plan digest before writing. Same payload returns DUPLICATE, changed payload CONFLICT. UNKNOWN permits lookup only.','Single task insert. Match API, read-only SQLite and board task ID and title. Do not retry an uncertain write.',{...args,previewId:firstPreview.previewId}]
];
const operations=actual.map(({name,description,inputSchema,annotations},i)=>{
 const [method,transitions,permissions,idempotency,verification,example]=definitions[i];
 return {
   id:name,status:'TESTED',tool:{name,description,mutating:!annotations.readOnlyHint,inputSchema},
   candidateInterface:method?{method:'POST',path:'/jsonrpc.php',sourceReview:'adapters/kanboard-028/src/main.rs, JSON-RPC '+method}:null,
   observations:i===1||i===3?['events','inspector','board','reconciliation','mcp-catalog']:['events','mcp-catalog'],
   transitions,permissions,idempotency,verification,example
 };
});
const spec={
 schemaVersion:1,id:legacy[0].id,version:'0.2.8',
 target:{
  product:'Kanboard',productVersionRange:'=1.2.58',
  testedBuilds:[{component:'kanboard',revision:'1.2.58'},{component:'agentos-kanboard',revision:inspector.binarySha256}],
  requiredModules:['Local synthetic project AGENTOS028','JSON-RPC','SQLite read-only verifier'],
  knownLimitations:['Local synthetic experiment only. Unsigned and inactive. No gateway activation.',
    'Page exposes ID and title only. API reference binds the operation ID. Inspector reads the same Rust adapter.',
    'Controlled reply discard is a lab mode outside the public MCP tool set. Concurrency and production permissions are untested.'],
  migrationNotes:['Refresh evidence and revalidate schema, project identity and read-back behavior for any new version.']
 },
 freeze:{manifest:'SHA256SUMS.txt',manifestSha256:hash('freeze/SHA256SUMS.txt'),redactionReviewed:true,observations:[
  ['events','networkMetadata','kb-028.jsonl','Synthetic adapter request and row-count receipts. No wire capture.'],
  ['inspector','networkMetadata','inspector-rust.json','Inspector tool results for two synthetic references.'],
  ['board','browserReport','board.json','Browser Bridge and Playwright read back visible card IDs and titles.'],
  ['reconciliation','independentReceipt','duckdb.json','Offline recomputation across existing receipts, including nine SQL controls.'],
  ['mcp-catalog','networkMetadata','tools-list.json','Stdio tools/list from the exact inspected executable.']
 ].map(([id,kind,path,observation])=>({id,kind,path,observation}))},
 entities:[{id:'task',meaning:'Project-scoped synthetic Kanboard task',identityFields:['projectId','reference','id']}],
 workflows:[{id:'create-once',description:'Check project, look up reference, preview, write once, then reconcile.',steps:['board_status','task_lookup','task_preview','task_create','task_lookup']},
 {id:'recover-unknown',description:'Only look up the original reference after an uncertain write.',steps:['task_lookup']}],
 operations,
 independentVerifier:{oracle:'Read-only SQLite counts in the business log and board snapshots.',trustBoundary:'The adapter and Inspector share a backend. DuckDB checks captured records and cannot independently establish writes outside this log.',checks:['Project 1 and matching reference','One matching task ID and title','No later write after UNKNOWN in the observed log']},
 licenses:[{component:'agentos-kanboard',identifier:'NOASSERTION',source:'adapters/kanboard-028/Cargo.toml and Cargo.lock'},{component:'Kanboard',identifier:'NOASSERTION',source:'Local Kanboard 1.2.58 test target, not redistributed here.'}]
};
frozen('kanboard.system.json',encode(spec));
const validation=replay?read('report.json').validation:run(generator,['acp.discovery.validate','kanboard.system.json','freeze']);
if(init){
  run(generator,['acp.discovery.import','kanboard.system.json','freeze','intake']);
  run(generator,['acp.draft.generate','intake','draft']);
}
const manifest=read('draft/manifest.yaml');
assert.equal(manifest.enabled,false);
assert.equal(manifest.lifecycle,'DRAFT');
assert.equal(manifest.verification.status,'PENDING');
assert.equal(manifest.provenance.freezeSha256,spec.freeze.manifestSha256);
assert.equal(manifest.mcp.apiSchemaSha256,hash('draft/tools.json'));
assert.deepEqual(read('draft/tools.json'),operations.map(o=>o.tool));
for(const filename of ['intake','draft']){
  assert.deepEqual(read(filename+'/system.json'),spec);
  const names=['SHA256SUMS'];
  for(const line of bytes(filename+'/SHA256SUMS').toString().trimEnd().split(/\r?\n/)){
   const [sum,file]=line.split('  ');
   assert.match(file,/^[a-zA-Z0-9._/-]+$/);
   assert(!file.includes('..')&&!path.isAbsolute(file));
   assert.equal(hash(filename+'/'+file),sum,file);
   names.push(file);
  }
  assert.deepEqual(readdirSync(filename,{recursive:true,withFileTypes:true})
   .filter(x=>!x.isDirectory()).map(x=>path.relative(filename,path.join(x.parentPath,x.name)).replaceAll('\\','/')).sort(),names.sort());
}
const summary={
 scope:'LOCAL_SYNTHETIC_EXPERIMENT',enabled:false,signed:false,publication:'NOT_ACTIVATED',gatewayChanged:false,
 referenceAdapter:'adapters/kanboard-028',adapterSha256:inspector.binarySha256,generatorSha256:generatorDigest,
 validation,generatedImplementation:manifest.runtime.implementation,
 tools:inspector.names,duckdbVersion:run(duck,['-no-agent','-no-init','--version']),observed:row('observed'),
 rejectedControls:result.filter(x=>!x.verified).map(x=>x.scenario)
};
frozen('report.json',encode(summary));
console.log(encode({checkMode:replay?'FROZEN_REPLAY_ONLY':'DUCKDB_TOOLS_LIST_AND_DISCOVERY_VALIDATE',
 ...summary,validation:replay?'Frozen ACP hashes only. Generator and MCP were not invoked.':validation}));
