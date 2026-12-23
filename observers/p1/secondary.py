"""Normalize independently sourced observations without joining them to the Odoo operation batch."""
import datetime, hashlib, json, os, re, subprocess as sp,sys,time
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]; OUT=ROOT/'docs/discovery/P1/evidence'
NA='unavailable'
def bus():
    # This subprocess is launched on its own fresh session bus, never the desktop's shared bus.
    assert os.environ.get('P1_PRIVATE_BUS')=='1'
    monitor=sp.Popen(['stdbuf','-oL','dbus-monitor','--session',"type='signal',interface='org.agentos.P1',member='Observed'"],stdout=sp.PIPE,stderr=sp.DEVNULL,text=True)
    try:
        for line in monitor.stdout:
            if 'member=NameAcquired' in line:break
        sp.run(['dbus-send','--session','--type=signal','/org/agentos/P1','org.agentos.P1.Observed'],check=True)
        for line in monitor.stdout:
            if 'interface=org.agentos.P1; member=Observed' in line:
                m=re.search(r'time=([\d.]+).*sender=([^ ]+).*serial=(\d+)',line)
                assert m;return {'time':m[1],'sender':m[2],'serial':int(m[3])}
        raise RuntimeError('fixed bus signal missing')
    finally:
        monitor.terminate();monitor.wait(timeout=3)
def main():
    if sys.argv[1:]==['--private-receiver']: print(json.dumps(bus()));return
    got=json.loads(sp.check_output(['dbus-run-session','--',sys.executable,str(Path(__file__).resolve()),'--private-receiver'],env=dict(os.environ,P1_PRIVATE_BUS='1'),text=True,timeout=8))
    entries=[]
    def emit(source,event,ts,domain,meta,ref,**ident):
        keys='operation_id correlation_id host_id vm_id kernel_boot_id container_id cgroup_id pid_namespace pid process_start_time executable build_id browser_context_id page_id request_id window_id element_id'.split()
        row={k:NA for k in keys};row.update(ident)
        row.update(event_id=f'separate-{len(entries)+1}',source=source,event_type=event,timestamp=ts,clock_domain=domain,payload_metadata=meta,evidence_ref=ref)
        entries.append(row)
    emit('D-Bus','private.signal',got['time'],'private-dbus-monitor-realtime-seconds',{'interface':'org.agentos.P1','member':'Observed','sender':got['sender'],'serial':got['serial']},'fresh private dbus-run-session')
    p=ROOT/'docs/evidence/wsl-p0/events.jsonl'
    for i,line in enumerate(p.read_text().splitlines()):
        v=json.loads(line)
        if v.get('source')=='at-spi':
            emit('AT-SPI (P0 historical)',v['type'],v['timestamp'],'wall-UTC',{'name':v['detail']['atspi_event']},f'docs/evidence/wsl-p0/events.jsonl:{i+1}',window_id=v['window_id'],element_id=v['element_id'])
    p=ROOT/'docs/discovery/evidence/frida-gum-embedded.json'
    v=json.loads(p.read_text())
    emit('Frida Gum (P0 historical)','self_fixture.summary',v['sampled_utc'],'wall-UTC',{'rounds':len(v['samples']),'entries':[r['entries'] for r in v['samples']]},'docs/discovery/evidence/frida-gum-embedded.json')
    p=ROOT/'docs/discovery/P1/blind/observations.json'
    for i,row in enumerate(json.loads(p.read_bytes())):
        emit('Dolibarr/Playwright (P1 blind)','business.screen',row['time'],'wall-UTC',{'step':row['label'],'title':row['title'],'route':row['path']},f'blind/observations.json#/{i}')
    (OUT/'correlation-secondary.json').write_text(json.dumps(dict(events=entries,coverage='Each source is independent of the Odoo operation group; no shared authenticated operation key'),ensure_ascii=False,indent=2)+'\n')
    print(len(entries),'secondary events')
if __name__=='__main__': main()
