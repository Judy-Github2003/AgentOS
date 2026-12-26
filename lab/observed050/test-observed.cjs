'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs'),os=require('node:os'),path=require('node:path');
const {compile,validate,prepare,claim,network,originOf,call}=require('./observed.cjs');
const origin='http://127.0.0.1:38420';
const steps=[
 {op:'home'},
 {op:'fill',credential:'user',target:{label:'User'}},
 {op:'fill',credential:'password',target:{type:'password'}},
 {op:'activate',target:{role:'button',name:'Login'}},
 {op:'fill',value:'Seed',target:{label:'Name'}},
 {op:'activate',target:{role:'button',name:'Save'}},
 {op:'read',target:{role:'heading',name:'Seed'}}
];
function base(){
 const trace={schema:'agentos.observation.v1',origin,actions:steps.map((step,index)=>({step:structuredClone(step),phase:index<4?'login':'business',index,ok:true,network:[]}))};
 trace.actions[3].network.push({method:'POST',path:'/sign-in',phase:'login',status:200});
 trace.actions[5].network.push({method:'PUT',path:'/records/:id',phase:'business',status:200,fields:['title','quantity']});
 const recipe={title:'Local',login:[0,1,2,3],tools:[{name:'item.rename',description:'Rename',write:true,indices:[4,5,6],bindings:{label:{examples:['Seed'],description:'Name'}}}]};
 return {trace,recipe}
}
const build=({trace,recipe}=base())=>compile(trace,recipe,'1'.repeat(64));
test('network keeps sanitized metadata only',()=>{
 const v=network({url:()=>origin+'/items/1423?q=red&token=red',method:()=>'POST',postDataJSON:()=>({title:'red',apiKey:'red'}),resourceType:()=>'fetch'},201,origin,'business');
 assert.deepEqual(v,{method:'POST',status:201,path:'/items/:n',query:['q'],fields:['title'],types:{title:'string'},phase:'business'});
});
test('foreign origin and noncanonical URL refused',()=>{
 for(const s of ['http://localhost:8022','http://127.0.0.1:8011/a','http://u@127.0.0.1:4070/','http://127.0.0.1:80/'])assert.throws(()=>originOf(s));
});
test('one example binds input and fresh readback with no evaluation',()=>{
 const p=build(),v=prepare(p.tools[0],{label:'Another',_operation:'k'});
 assert.equal(v[0].value,'Another');assert.equal(v[2].target.name,'Another');
 assert(!JSON.stringify(p).includes('Seed'));
});
test('login is not replayed with static credentials',()=>{
 const b=base();b.trace.actions[2].step.value='forbidden';assert.throws(()=>build(b),/CREDENTIAL_SCOPE/);
 const p=build();p.login[1].target.label='{{label}}';assert.throws(()=>validate(p),/DYNAMIC_LOGIN/);
});
test('failed and unobserved steps cannot be selected',()=>{
 const b=base();b.trace.actions[4].ok=false;assert.throws(()=>build(b),/UNOBSERVED_STEP/);
 const c=base();c.recipe.tools[0].indices.push(50);assert.throws(()=>build(c),/UNOBSERVED_STEP/);
});
test('mislabeled writes and writes without readback rejected',()=>{
 const b=base();b.recipe.tools[0].write=false;assert.throws(()=>build(b),/WRITE_CLASSIFICATION/);
 const c=base();c.recipe.tools[0].indices.pop();assert.throws(()=>build(c),/READBACK_REQUIRED/);
});
test('rejects raw actions, hidden keys, extra arguments and invalid side effects',()=>{
 const p=build(),t=p.tools[0];assert.throws(()=>prepare(t,{label:'ok',_operation:'k',extra:true}),/UNEXPECTED/);
 assert.throws(()=>prepare(t,{label:'ok',_operation:'abs/path'}),/OPERATION_ID/);
 t.steps[0].target.script='no';assert.throws(()=>validate(p),/BAD_SELECTOR/);
 const q=build();q.tools[0].effects[0].method='DELETE';assert.throws(()=>validate(q),/EFFECT/);
});
test('preview sends nothing, even without a web account',async()=>{
 const p=build(),t=p.tools[0];const v=await call(p,t,{label:'New',_operation:'k'},'');
 assert.equal(v.status,'PREVIEW');assert.equal(v.sent,false);assert(v.warning.includes('整表单'));
});
test('interrupted claim remains unknown after restart and rejects input conflicts',()=>{
 const p=build(),t=p.tools[0],a={label:'New',_operation:'job1'},d=fs.mkdtempSync(path.join(os.tmpdir(),'aos-claim-'));
 try{
 const state=claim(p,t,a,prepare(t,a),d);assert(!state.duplicate);
 const retry=claim(p,t,a,prepare(t,a),d);assert.equal(retry.status,'UNKNOWN');assert.equal(retry.sent,false);
 assert.equal(claim(p,t,a,prepare(t,{...a,label:'Different'}),d).status,'CONFLICT');
 }finally{fs.rmSync(d,{recursive:true,force:true})}
});
