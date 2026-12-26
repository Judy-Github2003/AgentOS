import {test} from 'node:test';
import assert from 'node:assert/strict';
import {login,firstAction,creation,explore} from './explore.mjs';
const landing={tree:'- navigation:\n  - button "New directory"\n  - button "New file"\n  - textbox "Search..."'};
const modal={tree:landing.tree+'\n- heading "New directory"\n- textbox\n- button "Create"'};
test('login field names and login action inferred from semantic hints',()=>{
 const v={hints:[{type:'email',labels:['Email']},{type:'password'}],tree:'- button "Sign in"'};
 const actions=login(v);
 assert.equal(actions[0].target.label,'Email');
 assert.equal(actions[1].target.type,'password');
 assert.equal(actions[2].target.name,'Sign in');
 assert.throws(()=>login({...v,hints:v.hints.concat({type:'password'})}),/LOGIN_FORM/);
});
test('unambiguous intent label required, unrelated actions cannot be selected',()=>{
 assert.equal(firstAction(landing,'folder').name,'New directory');
 assert.throws(()=>firstAction({tree:landing.tree+'\n- button "新建目录"'},'folder'),/AMBIGUOUS_NEW/);
 assert.throws(()=>firstAction({tree:'- button "Delete folder"'},'folder'),/NO_NEW/);
 assert.throws(()=>firstAction(landing,'delete'),/UNSUPPORTED/);
});
test('empty name targets are explicit and distinct from search fields',()=>{
 const r=creation(landing,modal);
 assert.deepEqual(r.field,{role:'textbox',name:''});
 assert.equal(r.target.name,'Create');
 assert.throws(()=>creation(landing,{tree:modal.tree+'\n- textbox'}),/AMBIGUOUS_NEW_FIELD/);
 assert.throws(()=>creation(landing,{tree:modal.tree,hints:[{type:'password'}]}),/DIALOG_AUTH/);
 assert.throws(()=>creation(landing,{tree:modal.tree.replace('Create','Delete')}),/NO_CONFIRM/);
});
test('loopback roots only, no traversal in requested labels',async()=>{
 await assert.rejects(explore({url:'https://example.org'}),/LOOPBACK/);
 await assert.rejects(explore({url:'http://127.0.0.1:5000/',name:'../escape'}),/SYNTHETIC_LABEL/);
});