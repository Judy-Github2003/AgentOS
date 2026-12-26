// Offline consistency checks over the redacted 0.5.0 acceptance archive.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';

const root=process.argv[2];
assert(root,'Usage: node Audit-050.mjs <evidence directory>');
const raw=f=>readFileSync(join(root,f));
const read=f=>JSON.parse(raw(f).toString().replace(/^\uFEFF/,''));
const sha=f=>createHash('sha256').update(raw(f)).digest('hex');
const call=f=>{
  const a=raw(f+'.jsonl').toString().trim().split(/\r?\n/).map(s=>JSON.parse(s));
  const {req,res}=a.at(-1);
  assert.equal(req.method,'tools/call');
  assert.equal(req.id,res.id);
  return {args:req.params.arguments,name:req.params.name,...res.result.structuredContent};
};
const pack=read('inventory.mcp.json'), trace=read('trace.json');
const checks=read('packaged/checks.json'), db=read('independent/result.json');
const control=read('independent/05-preserve.json'), stopped=read('independent/stopped.json');
assert.equal(checks.status,'PASS');
assert.equal(checks.engine.version,'0.5.0');
assert.equal(checks.wrongDigestRefused,true);
assert.match(checks.bulkFieldWarning,/整表单/);
assert.equal(sha('trace.json'),checks.compiled.evidence);
assert.equal(sha('inventory.mcp.json'),checks.compiled.digest);
assert.deepEqual(raw('inventory.mcp.json'),raw('packaged/regenerated.json'));
assert.deepEqual(pack.tools.map(t=>t.name),['inventory.find','inventory.inspect','inventory.register','inventory.recount']);
assert.equal(trace.actions.length,47);
const validation=read('required-location.json');
assert.equal(validation.text,'Please select a location.');
assert.deepEqual(trace.actions[validation.action].network,[]);
const item=db.before.name;
assert(item);
for(const f of ['trace.json','recipe.json','inventory.mcp.json'])
  assert(!raw(f).toString().includes(item),f+' contains the held-out item');
const cases=[
 ['01-lookup','REJECTED'],['02-lookup','ACK'],['03-preview','PREVIEW'],
 ['04-register','ACK',true],['05-duplicate','ACK'],['06-conflict','CONFLICT'],
 ['07-wrong-previous','REJECTED'],['08-preflight','PREVIEW'],['09-recount','ACK',true],
 ['10-inspect','ACK'],['11-repeated-edit','ACK'],['12-already-exists','REJECTED'],
 ['13-bad-input','INVALID'],['14-preserve-preview','PREVIEW'],['15-preserve-write','ACK',true]
];
const c=[null,...cases.map(([f,status,sent=false],i)=>{
  const r=call(f);
  assert.equal(r.args.item,i<13?item:control.before.name,f);
  assert.equal(r.status,status,f);
  assert.equal(r.sent,sent,f);
  assert.equal(r.observed?.length||0,sent?1:0,f);
  return r;
})];
assert.equal(c[1].reason,'UNOBSERVED_MUTATION');
assert.equal(c[2].reads[0].value.count,0);
for(const [i,j] of [[5,4],[6,4],[11,9]]){
  assert.equal(c[i].duplicate,true);
  assert.equal(c[i].args._operation,c[j].args._operation);
}
assert.equal(c[7].args.previous,'4');
assert.equal(c[7].failedStep,5);
assert.equal(c[12].reason,'EXISTS');
assert.equal(c[13].reason,'QUANTITY');
for(const [i,method,status,quantity] of [[4,'POST',201,'3'],[9,'PUT',200,'5'],[15,'PUT',200,'13']]){
  const event=c[i].observed[0];
  assert.equal(event.method,method);
  assert.equal(event.status,status);
  assert.equal(c[i].reads.at(-1).value,quantity);
}
for(const r of [c[10],call('packaged/restart'),call('packaged/launcher')]){
  assert.equal(r.name,'inventory.inspect');
  assert.equal(r.status,'ACK');
  assert.equal(r.sent,false);
  assert.deepEqual(r.reads[0].value,{count:1,items:[item]});
  assert.equal(r.reads.at(-1).value,'5');
}
for(const [result,a,b] of [[db,3,5],[control,11,13]]){
  assert.equal(result.passed,true);
  assert.equal(result.before.id,result.after.id);
  assert.equal(result.before.count,1);
  assert.equal(result.after.count,1);
  assert.equal(result.before.quantity,a);
  assert.equal(result.after.quantity,b);
}
assert.equal(db.otherRecordsChanged,0);
assert.equal(db.fieldsCompared,29);
assert.equal(db.emptyValueChanges.length,6);
assert(db.emptyValueChanges.every(v=>v.from===null&&v.to===''));
assert.equal(control.preservedAll,true);
assert.equal(control.preservedCount,5);
assert.deepEqual(control.changedFields.toSorted(),['quantity','updated_at']);
assert(stopped.passed&&stopped.listenerClosed&&stopped.quickCheck==='ok');
assert.equal(stopped.formal.id,db.after.id);
assert.equal(stopped.formal.quantity,5);
console.log(JSON.stringify({status:'PASS',mode:'offline receipt audit',tools:checks.compiled.tools,
  cases:cases.length,initialFailureRetained:true,formalItemAbsentDuringLearning:true,
  readback:db.after.quantity,normalizedEmptyFields:db.emptyValueChanges.map(s=>s.field),
  preservedNonEmptyFields:control.preservedCount,restartChecks:2,digest:checks.compiled.digest},null,2));
