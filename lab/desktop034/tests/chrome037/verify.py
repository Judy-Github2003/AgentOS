"""Read-only audit of the Windows Chrome MCP acceptance run. Needs only Python's standard library."""
from pathlib import Path
import hashlib, json, statistics, sys
def check(value,msg):
    if not value:
        raise ValueError(msg)
def read(file):
    return json.loads(file.read_text(encoding='utf-8-sig'))
directory=Path(sys.argv[1]).resolve()
manifest=directory.parent/'SHA256SUMS.txt'
if manifest.is_file():
    for row in manifest.read_text(encoding='utf-8-sig').splitlines():
        digest,relative=row.split('  ',1)
        f=(directory.parent/relative).resolve()
        check(f.is_relative_to(directory.parent) and hashlib.sha256(f.read_bytes()).hexdigest()==digest,'hash mismatch')
traces=[json.loads(line) for line in (directory/'trace.jsonl').read_text(encoding='utf-8').splitlines()]
summary=read(directory/'summary.json')
runner=read(directory/'runner.json')
check(runner['desktop']==traces[0]['desktop']==summary['desktop'] and runner['status']==0, 'runner failed')
check(traces[0]['interactive'] is False and traces[0]['desktop'].startswith('AgentOS-Test-'),'not isolated')
check(not summary['blocked'] and not summary['error'] and summary['server_exit']==0, 'run error')
check(traces[-1]['kind']=='cleanup' and not traces[-1]['remaining'] and not summary['job_remaining'], 'leaked process')
check(all(a['exited'] for a in summary['cleanup']), 'application did not close')
ready=next(x for x in traces if x['kind']=='ready')
server=next(x for x in traces if x['kind']=='server')
check(server['command'].endswith(' --desktop-agent-mcp') and server['pid']!=ready['pid'], 'wrong MCP server')
requests={}
results={}
cases={}
trials=[]
for t in traces:
    if t['kind']=='request':
        m=t['request']
        check(m['id']==len(requests)+1 and len(requests)==len(results),'request mismatch')
        requests[m['id']]=m
    if t['kind']=='response':
        check(t['response']['id']==len(results)+1 and t['end_ns']>=t['start_ns'], 'reply mismatch')
        results[t['response']['id']]=t
    if t['kind']=='trial':
        trials.append(t)
    if t['kind']=='check':
        check(t['case'] not in cases,'duplicate case')
        cases[t['case']]=t
check(len(results)==len(requests),'missing response')
tools=results[2]['response']['result']['tools']
check(summary['tools']==sorted(t['name'] for t in tools) and len(summary['tools'])==len(set(summary['tools'])), 'tools/list mismatch')
check(set(cases)==set(summary['checks'])=={'discover','read_only','stale_session','observe','inspect','find','duplicate','missing','partial','unchanged','verify_title','stale_window_key','watch','watch_timeout','replay','conflict','maximize','restore','stop'}, 'missing case')
check(len(trials)==summary['trials']==6, 'missing switches')
check(len({row['operation'] for row in trials})==6 and len({row['target'] for row in trials})==2,'round or target mismatch')
def view(v,title,zoom):
    sel=[t for t in v['tabs'] if t['selected']]
    check(len(v['tabs'])==4 and len(sel)==1 and sel[0]['owner']==ready['pid'], 'missing or ambiguous selected tab')
    check(title in v['title'] and title in sel[0]['name'], 'Win32 title and selected UIA tab differ')
    check(v['state']['zoomed']==zoom, 'wrong Win32 zoom')
durations=[]
for trial in trials:
    rid=trial['request_id']
    params=requests[rid]['params']
    result=results[rid]['response']['result']
    a=params['arguments']
    check(params['name']=='desktop_window' and a['operation']==trial['operation'] and a['title']==trial['target'], 'action mismatch')
    check(params['arguments']['session']==next(r['response']['result']['structuredContent']['session'] for r in results.values() if r['response']['result'].get('structuredContent',{}).get('allowActions') is True),'wrong session')
    check(trial['target']!=trial['before'] and not result['isError'], 'no switch')
    body=result['structuredContent']
    check(body.get('businessVerified') is False and body['status']=='verified' and not body.get('replayed') and body.get('dispatched') is True, 'unverified receipt')
    view(trial['view'],trial['target'],False)
    duration=(results[rid]['end_ns']-results[rid]['start_ns'])/1e6
    check(duration==trial['request_to_receipt_ms'],'timing mismatch')
    durations.append(duration)
for name in ('read_only','duplicate','missing','partial','unchanged'):
    view(cases[name]['view'],trials[0]['before'],False)
for name in ('replay','conflict'):
    view(cases[name]['view'],trials[1]['target'],False)
for name in ('maximize','restore','stop'):
    view(cases[name]['view'],trials[-1]['target'],name=='maximize')
def invoke(name):
    return [(r['params']['arguments'],results[i]['response']['result']) for i,r in requests.items() if r.get('params',{}).get('name')=='desktop_'+name]
same_tab=next(r for a,r in invoke('window') if a['operation']=='already-selected')
check(same_tab['structuredContent']['dispatched'] is False and same_tab['structuredContent']['result']=='unchanged','no-op dispatched')
for name,reason in (('duplicate','ambiguous'),('missing','not_found'),('partial','not_found')):
    rejected=next(r for a,r in invoke('window') if a['operation']=='invalid-'+name)
    check(rejected['isError'] is True and reason in str(rejected), 'wrong matching result')
same=[(a,r) for a,r in invoke('window') if a['operation']==trials[0]['operation']]
check(len(same)==3 and same[0][0]==same[1][0] and same[1][1]['structuredContent']['replayed'] is True,'receipt not replayed')
check(same[2][0]['action']=='maximize' and same[2][1]['isError'] and 'operation_conflict' in str(same[2][1]),'conflict missed')
check('read_only' in str(invoke('window')[0][1]), 'read-only write accepted')
connect=invoke('connect')
check(len(connect)==3 and not connect[0][1]['structuredContent']['allowActions'] and connect[1][1]['structuredContent']['allowActions'], 'connection modes')
check(connect[0][1]['structuredContent']['session']!=connect[1][1]['structuredContent']['session'], 'session not rotated')
check('session_changed' in str(invoke('observe')[0][1]), 'stale control session accepted')
check(invoke('connect')[2][1].get('isError') and 'window_changed' in str(invoke('connect')[2][1]), 'stale key accepted')
check(invoke('watch')[0][1]['structuredContent']['matched'] is True,'matched title ignored')
check(invoke('watch')[1][1]['structuredContent']['status']=='timeout' and cases['watch_timeout']['checks']>=2,'timeout missed')
check(invoke('verify')[-1][1]['structuredContent']['matched'] is True, 'verification failed')
verify_ref=next(t for t in traces if t['kind']=='verify_ref')
check(verify_ref['ran'] and [r['structuredContent']['matched'] for a,r in invoke('verify') if 'ref' in a and not r.get('isError')]==[True,False],'wrong control verification')
stale=[t for t in traces if t['kind']=='stale_ref']
for t in stale:
    rid=t['request_id']
    check(requests[rid]['params']['name']=='desktop_verify' and 'stale_ref' in str(results[rid]['response']['result']),'invalid stale event')
    check(requests[rid+1]['params']['name']=='desktop_find' and requests[rid+2]['params']['name']=='desktop_verify','illegal write or missing read discovery')
    view(t['view'],trials[0]['before'],False)
check(len(stale)==sum(1 for a,r in invoke('verify') if r.get('isError')),'unreported verify error')
check(invoke('inspect')[-1][1]['isError'] and not invoke('status')[-1][1]['structuredContent']['bound'], 'stale session survived')
for name in ['observe','inspect','find']:
    controls=next(r['structuredContent']['controls'] for _,r in invoke(name) if not r.get('isError'))
    check(len(controls)==cases[name]['controls'], 'control count disagrees')
for name in ['maximize','restore']:
    receipt=next(r['structuredContent'] for a,r in invoke('window') if a['operation']=='size-'+name)
    check(receipt['status']=='verified' and receipt['dispatched'] and not receipt.get('replayed'), 'window receipt not verified')
check(not any(r.get('params',{}).get('name')=='desktop_capture' for r in requests.values()), 'unexpected capture')
check(statistics.median(durations)==summary['receipt_ms']['median_ms'],'median mismatch')
print(json.dumps(dict(verified=True,pairs=len(requests),checks=len(cases),switches=len(trials),desktop=runner['desktop'],methods=sorted({results[t['request_id']]['response']['result']['structuredContent']['result'] for t in trials}),controls=cases['inspect']['controls'],found=cases['find']['controls'],control_verify=verify_ref['ran'],stale_read_recoveries=len(stale),median_ms=statistics.median(durations))))
