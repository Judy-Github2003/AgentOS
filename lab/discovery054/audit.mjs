// Verify the detached, redacted evidence and regenerate the workflow offline.
import fs from 'node:fs';
import {join} from 'node:path';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {discover,generateRecipe} from './graph.cjs';
import {compile} from '../observed050/observed.cjs';
const root=process.argv[2];
assert(root,'node lab/discovery054/audit.mjs <web evidence>');
const raw=p=>fs.readFileSync(join(root,p));
const read=p=>JSON.parse(raw(p));
const hash=b=>createHash('sha256').update(b).digest('hex');
const last=f=>JSON.parse(raw(f+'.jsonl').toString().trim().split(/\r?\n/).at(-1));
const original=read('trace.json');
assert.equal(discover(read('ambiguous-trace.json')).proposal.reason,'FAILED_STEP');
assert.equal(discover(read('extra-post-trace.json')).proposal.reason,'MULTIPLE_EFFECTS');
const runs=[['','','web'],['release/','','web'],['auto/','auto/','workflow'],['final/','final/','workflow']];
const operations=new Set();
for(const [prefix,src,base] of runs){
 const trace=read(src+'trace.json'),views=read(src+'views.json'),bytes=raw(src+'trace.json');
 const built=discover(trace,views,bytes),recipe=generateRecipe(trace);
 assert.equal(built.counts.observedControls,3);
 assert.equal(built.counts.businessEffects,1);
 assert.deepEqual(JSON.parse(JSON.stringify(built)),read(prefix+'graph.json'));
 assert.deepEqual(recipe,read(prefix+'recipe.json'));
 const pack=compile(trace,recipe,hash(bytes));
 assert.deepEqual(JSON.parse(JSON.stringify(pack)),read(prefix+base+'.mcp.json'));
 const fsproof=read(prefix+'filesystem.json'), target=fsproof.created;
 for(const doc of [trace,views,recipe,pack])assert(!JSON.stringify(doc).includes(target));
 const check=(name,status,sent)=>{
   const {req,res}=last(prefix+name);
   assert.equal(req.method,'tools/call');assert.equal(req.id,res.id);
   assert.equal(req.params.arguments.field1,target);
   const r=res.result.structuredContent;
   assert.equal(r.status,status);
   assert.equal(r.sent,sent);
   return r;
 };
 check('01-preview','PREVIEW',false);
 const write=check('02-submit','ACK',true);
 assert.equal(write.observed[0].status,200);
 assert.equal(write.reads.at(-1).value,target);
 assert.equal(check('03-verify','ACK',false).reads.at(-1).value,target);
 assert(check('04-repeat','ACK',false).duplicate);
 assert.equal(check('05-guard','REJECTED',false).reason,'EXISTS');
 assert.deepEqual(fsproof.after,[...fsproof.before,target].sort());
 assert(!fsproof.before.includes(target));
 const records=raw(prefix+'events.jsonl').toString().trim().split(/\r?\n/).map(s=>JSON.parse(s));
 assert.deepEqual(records.map(e=>e.kind),['intent','effect','readback','verify']);
 for(const e of records){
   assert.equal(e.entity,target);
   assert.equal(e.operation,write.operation);
   assert.equal(e.request,fsproof.request);
   assert.equal(e.value,'directory-present');
 }
 operations.add(write.operation);
 if(src){
   const initial=read(prefix+'auto-filesystem.json');
   assert.deepEqual(initial.after.toSorted(),[...initial.prior,initial.created].sort());
   assert.equal(read(prefix+'summary.json').status,'MATCH');
 }
}
assert.equal(operations.size,runs.length);
const preview=read('final/preview/summary.json');
assert.equal(preview.status,'PREVIEW');
assert.equal(preview.submitted,false);
assert(read('final/auto-filesystem.json').previewUnchanged);
const final=read('final/filesystem.json');
assert.deepEqual(final.after.toSorted(),read('stopped.json').entries.toSorted());
assert.equal(read('stopped.json').portReleased,true);
console.log(JSON.stringify({status:'PASS',mode:'offline',distinctHeldOut:runs.length,
  sourceActions:original.actions.length,finalOperation:final.operation,finalEntity:final.created,
  previewUnchanged:true,stopped:true},null,2));