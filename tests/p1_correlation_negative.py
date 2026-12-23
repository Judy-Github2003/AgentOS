"""Replay measured operations, then inject a single specified attribution fault into 100 isolated copies."""
import collections, copy, json, os, subprocess, tempfile
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'docs/discovery/P1/evidence'
BINARY=Path.home()/'.local/share/agentos-discovery-lab/p1-build/correlation/debug/agentos-p1-correlation'
STATE=Path.home()/'.local/share/agentos-discovery-lab/p1-state'

def run():
    raw=json.loads((OUT/'correlation-raw.json').read_text())
    raw.pop('benchmark')
    def execute(path,export=False):
        return subprocess.run([BINARY,path]+(['--export'] if export else []),env=dict(os.environ,AGENTOS_P1_STATE=str(STATE)),capture_output=True,text=True,timeout=8)
    with tempfile.TemporaryDirectory() as temp:
        file=Path(temp)/'replay.json'
        file.write_text(json.dumps(raw))
        p=execute(file,True)
        assert p.returncode==0,p.stderr
        verified=json.loads(p.stdout)
        (OUT/'correlation-example.json').write_text(json.dumps(verified['example'],indent=2,ensure_ascii=False)+'\n')
        assert execute(file,True).returncode==0, 'same evidence must replay idempotently'
        cases=[]
        for n in range(100):
            d=copy.deepcopy(raw);j=d['joint'];i=n%100;seq=i+1
            e=next(e for e in j['kernel_events'] if e['seq']==seq and e['kind']=='entry')
            b=j['browser'][i]; r=j['rows'][i]
            srv=next(s for s in d['server_receipts'] if s['operation']==b['op'])
            key=n%10
            if key==0: name='missing kernel';j['kernel_events'].remove(e)
            elif key==1: name='duplicate with same total';other=next(v for v in j['kernel_events'] if v['kind']=='entry' and v['seq']!=seq);e['seq']=other['seq']
            elif key==2: name='wrong PID';e['pid']=j['negative_identity']['pid']
            elif key==3: name='PID reuse';e['scope']=dict(j['identity'],process_start_time=j['identity']['process_start_time']+1)
            elif key==4: name='foreign kernel clock';e['clock_domain']='linux-monotonic-ns:foreign-boot'
            elif key==5: name='wrong CDP pair';b['response']['id']='foreign-request'
            elif key==6: name='wrong namespace';d['container']['inside_namespace']='pid:[1]'
            elif key==7: name='wrong operation';srv['operation']=d['prefix']+'-998'
            elif key==8: name='wrong business record';b['row']['id']=99999
            else: name='bad causal bracket';e['ts']=r['begin']-1
            file.write_text(json.dumps(d,separators=(',',':')))
            result=execute(file)
            cases.append(dict(case=name,seq=seq,correctly_rejected=result.returncode!=0,error=result.stderr.strip()))
    assert all(c['correctly_rejected'] for c in cases)
    report=dict(valid_passed=verified['verified'],negative_cases=len(cases),false_positives=sum(not c['correctly_rejected'] for c in cases),cases=cases)
    (OUT/'correlation-controls.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps({k:v for k,v in report.items() if k!='cases'}))
if __name__=='__main__':run()
