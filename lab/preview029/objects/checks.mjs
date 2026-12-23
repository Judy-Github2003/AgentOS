// Tamper only with explicitly named test copies. Persist originals unchanged.
import { readFileSync, writeFileSync, mkdtempSync } from 'node:fs';
import { join, basename } from 'node:path';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
const here=import.meta.dirname;
const file=name=>join(here,name);
const before=[1,2].map(i=>readFileSync(file('round-'+i+'.txt'),'utf8'));
const hash=value=>createHash('sha256').update(value).digest('hex');
const runs=[];
const folder=mkdtempSync(file('replay-'));
function exercise(test,text,expected){
    const path=join(folder,test+'.txt');
    writeFileSync(path,text,{flag:'wx'});
    const reply=spawnSync(file('judge.exe'),[file('round-1.txt'),path],{encoding:'utf8',windowsHide:true});
    assert(!reply.error);
    if(expected==='reject') assert.notEqual(reply.status,0,test);
    else {
        assert.equal(reply.status,0,test);
        const value=JSON.parse(reply.stdout);
        if(expected==='pass') assert.deepEqual(value,JSON.parse(readFileSync(file('judgment.json'),'utf8')));
        if(expected==='unknown') assert(value.rounds[1].P04.result.includes('UNKNOWN'));
    }
    runs.push({test,expected,exitCode:reply.status,verified:true,copySha256:hash(text)});
}
const base=before[1].trimEnd().split('\n');
exercise('original',before[1],'pass');
exercise('dropped',base.slice(0,-1).join('\n'),'reject');
exercise('duplicated',[...base,base.at(-1)].join('\n'),'reject');
const swapped=[...base]; [swapped[1],swapped[2]]=[swapped[2],swapped[1]];
exercise('reordered',swapped.join('\n'),'reject');
const stale=base.slice();stale[0]=stale[0].replace(/session=.*/,before[0].split('\n')[0].split('|').at(-1));
exercise('old-session',stale.join('\n'),'reject');
exercise('bad-pair',before[1].replace(/P03\|root=[^|]+/,'P03|root=0'),'reject');
exercise('missing-gen',before[1].replace(/P01[^\n]+/,s=>s.replace(/\|gen=\d+/,'')),'reject');
const conflict=base.map(s=>s.startsWith('P04|')&&s.includes('|t=2|')?s.replace(/\|y=\d+/,'|y=0'):s);
exercise('contradiction',conflict.join('\n'),'unknown');
for(const [i,data] of before.entries())assert.equal(hash(data),hash(readFileSync(file('round-'+(i+1)+'.txt'))));
console.log(JSON.stringify({source:'replay',folder:basename(folder),runs,originalsUnchanged:true},null,2));
