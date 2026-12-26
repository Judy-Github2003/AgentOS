'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createHash}=require('node:crypto');
const {mkdtempSync,readFileSync,writeFileSync}=require('node:fs');
const {join}=require('node:path');
const {tmpdir}=require('node:os');
const {discover,generateRecipe,run}=require('./graph.cjs');
const {compile}=require('../observed050/observed.cjs');
const sha=v=>createHash('sha256').update(v).digest('hex');
function record(){
  const tree='- heading "Documents"\n- button "Create"\n- textbox\n- link "Options"\n- button "Delete"';
  const sample='work054',target={text:sample},input={role:'textbox',name:''};
  const rows=[
    {op:'home'},{op:'fill',target:{label:'Username'},credential:'user'},
    {op:'fill',target:{type:'password'},credential:'password'},
    {op:'activate',target:{role:'button',name:'Login'}},
    {op:'expect',target,absent:true},{op:'fill',target:input,value:sample},
    {op:'activate',target:{role:'button',name:'Create'}},{op:'read',target}
  ];
  const actions=rows.map((step,index)=>{
    const phase=index<4?'login':'business',path=index===3?'/auth':index===6?'/create':'';
    return {index,phase,step,ok:true,pageHash:sha(tree),network:path?[{method:'POST',path,status:200,phase}]:[]};
  });
  const views=rows.map((_,index)=>({index,view:{tree}}));
  return {trace:{origin:'http://127.0.0.1:53219',schema:'agentos.observation.v1',actions},views};
}
test('UI semantics, contexts, observed activations and action candidates are different counts',()=>{
  const {trace,views}=record(),g=discover(trace,views);
  assert.equal(g.nodes.length,1);
  assert.equal(g.edges.length,8);
  assert.equal(g.nodes[0].controls[0].name,'Documents');
  assert.equal(g.counts.observedControls,1);
  assert.equal(g.candidates.find(c=>c.name==='Options').status,'unverified');
  assert.equal(g.candidates.find(c=>c.name==='Delete').review,true);
  assert.equal(g.fields.find(f=>f.role==='textbox').name,'');
  assert.equal(g.counts.businessEffects,1);
});
test('automatic write and fresh lookup recipes compile with the existing engine',()=>{
  const {trace}=record(),recipe=generateRecipe(trace);
  const pack=compile(trace,recipe,sha(JSON.stringify(trace)));
  assert.deepEqual(pack.tools.map(t=>t.name),['workflow.submit','workflow.verify']);
  assert.equal(pack.tools[0].steps[1].value,'{{field1}}');
  assert.equal(pack.tools[1].steps[0].target.text,'{{field1}}');
  assert.deepEqual(pack.tools[1].readChecks,{0:'field1'});
  assert(!JSON.stringify(pack).includes('work054'));
});
test('missing views never imply a visible control, wrong hashes and repeated frames stop',()=>{
  const {trace,views}=record();
  assert.equal(discover(trace).counts.candidates,0);
  assert.throws(()=>discover(trace,views.concat(views[0])),/VIEW_MISMATCH/);
  views[0].view.tree+=' ';
  assert.throws(()=>discover(trace,views),/VIEW_MISMATCH/);
});
test('reordered and foreign actions fail, failed steps still yield a graph without a recipe',()=>{
  const {trace}=record();
  trace.actions[2]={index:2,ok:false,error:'AMBIGUOUS'};
  assert.equal(discover(trace).proposal.reason,'FAILED_STEP');
  trace.actions[0].index=1;
  assert.throws(()=>discover(trace),/ACTION_INDEX/);
  trace.origin='https://example.org';
  assert.throws(()=>discover(trace),/TRACE_ORIGIN/);
});
test('multiple writes, denied writes, absent guard and missing readback block inference',()=>{
  let {trace}=record();
  const a=trace.actions[6];
  a.network.push({...a.network[0],path:'/renew'});
  assert.equal(discover(trace).proposal.reason,'MULTIPLE_EFFECTS');
  a.network.pop();
  a.network[0].status=403;
  assert.throws(()=>generateRecipe(trace),/EFFECT_RESPONSE/);
  a.network[0].status=200;
  trace.actions[4].step.absent=false;
  assert.throws(()=>generateRecipe(trace),/NO_ABSENCE_CHECK/);
  trace.actions.pop();
  assert.throws(()=>generateRecipe(trace),/READBACK_REQUIRED/);
});
test('unverified login effects and destructive labels require review',()=>{
  const {trace}=record();
  trace.actions[3].network[0].path='/other';
  assert.throws(()=>generateRecipe(trace),/REVIEW_LOGIN_EFFECT/);
  trace.actions[3].network[0].path='/auth';
  trace.actions[6].step.target.name='Delete';
  assert.throws(()=>generateRecipe(trace),/REVIEW_ACTION/);
});
test('unexpected secret input is refused and network header data excluded',()=>{
  const {trace}=record();
  trace.actions[5].step.target={label:'API key'};
  trace.actions[6].network[0].headers={authorization:'MY_PRIVATE_VALUE'};
  assert.throws(()=>generateRecipe(trace),/FIELD_REVIEW/);
  assert(!JSON.stringify(discover(trace)).includes('MY_PRIVATE_VALUE'));
});
test('CLI digests original bytes and never overwrites existing outputs',()=>{
  const path=mkdtempSync(join(tmpdir(),'agentos-graph-'));
  const raw=JSON.stringify(record().trace,null,2)+'\n';
  writeFileSync(join(path,'trace'),raw);
  const argv=['--trace',join(path,'trace'),'--out',join(path,'graph'),'--recipe',join(path,'recipe')];
  run(['discover',...argv]);
  assert.equal(JSON.parse(readFileSync(join(path,'graph'))).traceSha256,sha(raw));
  assert.throws(()=>run(argv),/NEW_OUTPUT_REQUIRED/);
});