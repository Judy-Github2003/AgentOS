// Evaluate an already persisted prediction in a separate process. No generator or judge code is imported.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { isDeepStrictEqual as same } from 'node:util';
import assert from 'node:assert/strict';
const here=import.meta.dirname;
const bytes=name=>readFileSync(resolve(here,name));
const parse=file=>JSON.parse(file.toString('utf8').replace(/^\uFEFF/,''));
const digest=file=>createHash('sha256').update(file).digest('hex');
const raw=bytes(process.argv[2] ?? 'judgment.json');
const observed=parse(raw);
const frozen=parse(bytes('discovery.json'));
assert.deepEqual(observed.rounds[0],frozen.rounds[0]);
assert.equal(observed.rounds.length,2);
const cases=Array.from({length:8},(_,i)=>'P0'+(i+1));
const samples=[];
const truth=[1,2].map(n=>parse(bytes('truth-'+n+'.json')));
assert.notEqual(truth[0].session,truth[1].session);
assert.notEqual(truth[0].pid,truth[1].pid);
assert.notDeepEqual(truth[0].allocationOrder,truth[1].allocationOrder);
for(const [i,a] of observed.rounds.entries()){
    const t=truth[i];
    assert.equal(a.round,t.round);assert.equal(a.session,t.session);
    assert.equal(t.monotonicNs.length,39);
    assert(t.monotonicNs.every((v,j,all)=>j===0||v>=all[j-1]));
    for(const code of cases){
        const result=a[code].result;
        const expected=t.expect[code];
        const checks=[same(result,expected)];
        if(code==='P04'){
            const lanes=a[code].lanes;
            const prefix=lane=>lane.records.slice(0,2).map(({x,y})=>[x,y]);
            checks.push(lanes.every(lane=>lane.prefixValuesOnly==='UNKNOWN'),same(prefix(lanes[0]),prefix(lanes[1])));
        }
        if(code==='P05') checks.push(a[code].incorrectBySlot===4,a[code].missedByKey===1,
            a[code].evidence.filter(x=>x.verdict==='UNKNOWN').length===1);
        if(code==='P06') checks.push(a[code].changes.some(x=>x.fromLayout===1&&x.toLayout===2),
            a[code].changes.some(x=>x.path==='coupon'&&x.after===null));
        if(code==='P07') checks.push(a[code].visited.every(x=>x.length<=a[code].visitBound));
        samples.push({round:i+1,code,result,expected,checks:checks.length,pass:checks.every(Boolean)});
    }
}
const cross=observed.heldOut;
const heldOut={P03:cross.P03.retained===1&&cross.P03.oldSlotWouldMisattribute&&cross.P03.orderPathSameKey&&
    cross.P03.quantityOnly==='ambiguous'&&cross.P03.instanceTrackingAcrossRuns===false,
    P08:cross.P08.reusableDescription&&cross.P08.previousInstanceExpired&&Number(cross.P08.freshValue)===truth[1].expect.P08.value};
const failed=samples.filter(x=>!x.pass);
const output={mode:'fixture',scope:'Two self-owned sessions. One case means a complete scenario in one session.',
    predictionSha256:digest(raw),sessions:truth.map(t=>({pid:t.pid,session:t.session,order:t.allocationOrder})),
    scenarios:samples.length,matched:samples.length-failed.length,disagreements:failed.length,
    deliberateUnknown:{P04_prefix_only:4,P05_missing_evidence:2,P06_unknown_layout:2,P07_missing_observation:2},
    heldOut,failed,samples,ok:failed.length===0&&Object.values(heldOut).every(Boolean)};
process.stdout.write(JSON.stringify(output,null,2)+'\n'); if(!output.ok) process.exitCode=1;
