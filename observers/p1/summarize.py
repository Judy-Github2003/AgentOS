"""Recompute performance and delivery counts independently from raw rows. Nearest-rank quantiles."""
import collections,hashlib,json,math,statistics,sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
OUT=ROOT/'docs/discovery/P1/evidence'
def quant(vals,q):
    return sorted(vals)[math.ceil(len(vals)*q)-1] if vals else None
def pair(vals):
    return {'p50':quant(vals,.50),'p95':quant(vals,.95)}
def main():
    assert sys.argv[1:] in ([],['--repeat'])
    prefix='correlation-repeat' if sys.argv[1:] else 'correlation'
    source=OUT/(prefix+'-raw.json')
    d=json.loads(source.read_bytes())
    modes={'baseline':[], 'ebpf':['file','net'],'uprobe':['entry','exit'],'ld':['ld'],'multi':['file','net','entry','exit','ld']}
    summary={}
    for mode,kinds in modes.items():
        gs=[g for g in d['benchmark'] if g['mode']==mode]
        assert len(gs)==2 and all(g['identity']['boot']==d['boot'] for g in gs)
        lat=[];delivery=[];processing=[];full_delay=[];expected=missing=duplicate=extra=wrong_pid=0
        kernel_counts=collections.Counter();measured_counts=collections.Counter()
        for g in gs:
            negative=g['negative_identity']
            assert negative['pid']!=g['identity']['pid'] and g['negative_operations']==5
            events=g['kernel_events']+[e for r in g['rows'] for e in r['ld']]
            counts=collections.Counter((e['kind'],e['seq']) for e in events)
            want={(k,i) for k in kinds for i in range(1,g['n']+1)}
            expected+=len(want);missing+=sum(k not in counts for k in want)
            duplicate+=sum(max(0,n-1) for n in counts.values())
            extra+=sum(n for k,n in counts.items() if k not in want)
            kernel_counts.update(g['kernel_counts']);measured_counts.update(e['kind'] for e in events if e['kind']!='ld')
            for e in events:
                wrong_pid+=int(e.get('pid',g['identity']['pid'])!=g['identity']['pid'])
                delta=e['recv']-e['ts']
                assert delta>=0
                delivery.append(delta/1000)
                if 'processed' in e:
                    assert e['processed']>=e['recv']
                    processing.append((e['processed']-e['recv'])/1000)
                    full_delay.append((e['processed']-e['ts'])/1000)
            lat.extend(r['elapsed_ns']/1000 for r in g['rows'])
        assert kernel_counts==measured_counts and missing==duplicate==extra==wrong_pid==0
        observer=[g['observer_usage'] for g in gs if g['observer_usage']]
        summary[mode]=dict(n=len(lat),target_us=pair(lat),event_delivery_us=pair(delivery),handler_us=pair(processing),producer_to_store_us=pair(full_delay),expected=expected,
            received=len(delivery),missing=missing,duplicates=duplicate,unexpected=extra,wrong_process=wrong_pid,
            target_cpu_us_per_op=sum(g['target_usage']['target_work_cpu_ns'] for g in gs)/1000/len(lat),
            target_peak_rss_kib=max(g['target_usage']['target_hwm_kib'] for g in gs),
            observer_mean_cpu_seconds_per_session=statistics.mean(v['cpu_user_s']+v['cpu_system_s'] for v in observer) if observer else None,
            observer_peak_rss_kib=max((v['peak_rss_kib'] for v in observer),default=None),
            kernel_counters=dict(kernel_counts),negative_operations=sum(g['negative_operations'] for g in gs))
    joint=d['joint']; lat=[(r['coordinator_end']-r['coordinator_start'])/1e6 for r in joint['rows']]
    odoo=[(r['response']['t']-r['request']['t'])*1000 for r in joint['browser']]
    result=dict(sha256_raw=hashlib.sha256(source.read_bytes()).hexdigest(),case='P00001 read',modes=summary,
        joint_total_ms=pair(lat),cdp_http_ms=pair(odoo),server_receipts=len(d['server_receipts']),
        kernel_diagnostics=sorted(set(line for g in d['benchmark'] for line in g['diagnostics'] if 'WARNING:' in line)))
    (OUT/(prefix+'-performance.json')).write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps(result,indent=2))
if __name__=='__main__':main()
