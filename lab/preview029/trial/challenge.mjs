import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
import {root,sha} from './instance.mjs';
import assert from 'node:assert/strict';

export function challenge(dir){
 const raw=readFileSync(join(dir,'swagger.json'));
 const original=JSON.parse(raw),choice=JSON.parse(readFileSync(join(dir,'choice.json')));
 const tool=join(root,'bin','agentos-discover.exe');
 const cases=[];
 function query(label,input,intent,expect){
  const bytes=Buffer.isBuffer(input)?input:Buffer.from(JSON.stringify(input));
  const r=spawnSync(tool,[intent],{encoding:'utf8',windowsHide:true,input:bytes,timeout:5000});
  assert(!r.error && r.status!==null);
  const row={label,intent,spec:sha(bytes)};
  if(typeof expect==='string'){
    assert.notEqual(r.status,0);assert.ok(r.stderr.includes(expect),r.stderr);
    row.denied=expect;
  }else{
    assert.equal(r.status,0);const data=JSON.parse(r.stdout);
    assert.equal(data.specSha256,row.spec);
    for(const [key,val] of Object.entries(expect))assert.deepEqual(data[key],val);
    row.selected=data.operationId;row.path=data.path;
  }
  cases.push(row);
 }
 query('same input',raw,choice.intent,choice);
 const temp=structuredClone(original);
 const moved='/unit/{owner}/boards/{repo}/issues';
 temp.paths[moved]={post:temp.paths[choice.path].post};delete temp.paths[choice.path].post;
 query('moved endpoint',temp,choice.intent,{path:moved,operationId:choice.operationId});
 const duplicate=structuredClone(temp);
 duplicate.paths[choice.path].post=structuredClone(temp.paths[moved].post);
 duplicate.paths[choice.path].post.operationId='issueAddIssue';
 query('equal candidates',duplicate,choice.intent,'ambiguous');
 const missing=structuredClone(original);
 delete missing.paths[choice.path].post;
 query('removed endpoint',missing,choice.intent,'no matching');
 const other=structuredClone(missing);
 const clone=structuredClone(original.paths[choice.path].post);
 clone.operationId='createParcel';clone.summary='Create a parcel';clone.tags=['parcel'];
 other.paths['/units/{owner}/sites/{repo}/parcels']={post:clone};
 query('new resource and intent',other,'create parcel',{operationId:'createParcel',path:'/units/{owner}/sites/{repo}/parcels'});
 query('two intents',raw,'create issue and parcel','single unambiguous');
 query('no create',raw,'delete issue','single unambiguous');
 return {scope:'Offline copies only. No execution.',passed:cases.length,cases};
}
