"""Fixed local instrumentation and Odoo verification runs. No attach-PID or target option."""
from pathlib import Path
import datetime, hashlib, json, os, queue, re, signal, statistics, subprocess as sp
import threading, time, uuid, sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASE = Path.home()/'.local/share/agentos-discovery-lab'
WORK = BASE/'p1-correlation'
P0 = BASE/'rust-fixture-gps3Pvzr'
FIX = WORK/'p1-owned-client'
OUT = ROOT/'docs/discovery/P1/evidence'
BOOT = Path('/proc/sys/kernel/random/boot_id').read_text().strip()
HOST = hashlib.sha256(Path('/etc/machine-id').read_bytes()).hexdigest()[:16]
N = 100

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def proc_meta(pid):
    root = Path('/proc')/str(pid)
    status = (root/'status').read_text()
    stat = (root/'stat').read_text().rsplit(')',1)[1].split()
    return dict(pid=pid, pid_namespace=(root/'ns/pid').stat().st_ino,
                nspid=list(map(int,re.search(r'^NSpid:\s*(.*)$',status,re.M)[1].split())),
                process_start_time=int(stat[19]), executable=str((root/'exe').readlink()),
                cgroup=(root/'cgroup').read_text().strip(), boot=BOOT,host=HOST)

def usage(r):
    return dict(cpu_user_s=r.ru_utime,cpu_system_s=r.ru_stime,peak_rss_kib=r.ru_maxrss)

def target_sample(pid):
    base=Path('/proc')/str(pid)
    high=int(re.search(r'^VmHWM:\s*(\d+) kB',(base/'status').read_text(),re.M)[1])
    return int((base/'schedstat').read_text().split()[0]),high

def finish(proc):
    _,status,r=os.wait4(proc.pid,0)
    proc.returncode=os.waitstatus_to_exitcode(status)
    return proc.returncode,usage(r)

def command(argv):
    return sp.check_output(argv,text=True).strip()

class Browser:
    def __init__(self):
        path=command(['wslpath','-w',str(HERE/'browser.cjs')])
        self.proc=sp.Popen(['/mnt/c/Program Files/nodejs/node.exe',path],stdin=sp.PIPE,stdout=sp.PIPE,text=True,bufsize=1)
        self.ident=json.loads(self.proc.stdout.readline())
        assert self.ident['ready']
    def read(self,key):
        self.proc.stdin.write(key+'\n')
        self.proc.stdin.flush()
        row=json.loads(self.proc.stdout.readline())
        assert row['op']==key
        return row
    def close(self):
        self.proc.stdin.close()
        assert self.proc.wait(timeout=20)==0

def fixture(ld):
    env=dict(os.environ)
    if ld: env['LD_PRELOAD']=str(WORK/'libp1_count.so')
    p=sp.Popen([FIX],env=env,stdin=sp.PIPE,stdout=sp.PIPE,text=True,bufsize=1)
    assert p.stdout.readline().strip()==f'READY {p.pid}'
    return p

def step(p,i):
    p.stdin.write(f'{i}\n')
    p.stdin.flush()
    events=[]
    for line in p.stdout:
        received=time.monotonic_ns()
        parts=line.split()
        if parts[0]=='LD':
            events.append(dict(kind='ld',seq=int(parts[1]),ts=int(parts[2]),recv=received))
            events[-1]['processed']=time.monotonic_ns()
        elif parts[0]=='DONE':
            seq,begin,end,lat,value=map(int,parts[1:])
            assert seq==i and value==i+7
            return dict(seq=i,begin=begin,end=end,elapsed_ns=lat,value=value,ld=events)
        else: raise RuntimeError('unexpected fixed client result')
    raise RuntimeError('fixture exited early')

class Probe:
    def __init__(self,child,kinds):
        # Only the live, direct child launched from our fixed fixture path is eligible.
        if child.args!=[FIX] or child.poll() is not None:
            raise ValueError('expected the live fixture launched by this collector')
        pid=child.pid
        owner=Path(f'/proc/{pid}')
        parent=int(re.search(r'^PPid:\s*(\d+)',(owner/'status').read_text(),re.M)[1])
        if parent!=os.getpid() or (owner/'exe').resolve()!=FIX:
            raise ValueError('unexpected fixture ownership or executable')
        self.events=[]; self.counts={}; self.errors=[]; self.ready=threading.Event()
        sections=['BEGIN { printf("READY\\n"); }']
        probes={'file':'tracepoint:syscalls:sys_enter_openat','net':'tracepoint:syscalls:sys_enter_connect',
                'entry':f'uprobe:{FIX}:p1_owned_step','exit':f'uretprobe:{FIX}:p1_owned_step'}
        for name in kinds:
            val='arg0' if name=='entry' else 'retval' if name=='exit' else '0'
            sections.append(f'{probes[name]} /comm == "p1-owned-client" && pid == {pid}/ {{ @n_{name}++; printf("E {name} %llu %llu %llu %llu %llu\\n", @n_{name}, nsecs(monotonic), pid, cgroup, {val}); }}')
        sections.append('END { '+' '.join(f'printf("C {k} %llu\\n", @n_{k}); clear(@n_{k});' for k in kinds)+' }')
        self.proc=sp.Popen(['sudo','-n',str(P0/'bpftrace'),'-q','-B','line','-e','\n'.join(sections)],stdout=sp.PIPE,stderr=sp.STDOUT,text=True,bufsize=1,start_new_session=True)
        self.thread=threading.Thread(target=self._read,daemon=True);self.thread.start()
        if not self.ready.wait(12):
            self.close()
            raise RuntimeError('probe startup failure '+str(self.errors))
    def _read(self):
        for line in self.proc.stdout:
            now=time.monotonic_ns(); parts=line.split()
            if not parts: continue
            if parts[0]=='READY': self.ready.set()
            elif parts[0]=='E':
                seq,ts,pid,cgroup,value=map(int,parts[2:])
                self.events.append(dict(kind=parts[1],seq=seq,ts=ts,recv=now,pid=pid,cgroup=cgroup,value=value))
                self.events[-1]['processed']=time.monotonic_ns()
            elif parts[0]=='C': self.counts[parts[1]]=int(parts[2])
            else: self.errors.append(line.strip()[:400])
    def close(self):
        if self.proc.poll() is not None: return {}
        # Signal only the observer launched here, through its own sudo process tree.
        children=[self.proc.pid]; found=[]
        for pid in children:
            node=Path(f'/proc/{pid}/task/{pid}/children')
            if node.exists(): children.extend(int(x) for x in node.read_text().split() if int(x) not in children)
            if Path(f'/proc/{pid}/comm').read_text().strip()=='bpftrace': found.append(pid)
        for pid in found: sp.run(['sudo','-n','kill','-INT',str(pid)],check=True)
        if not found: sp.run(['sudo','-n','kill','-TERM',str(self.proc.pid)],check=False)
        self.thread.join(8)
        if self.thread.is_alive(): raise RuntimeError('observer shutdown timeout')
        code,resources=finish(self.proc)
        if code not in (0,130): raise RuntimeError(f'observer exit {code} {self.errors}')
        return resources

def docker(*args):
    env=dict(os.environ,DOCKER_HOST='unix://'+str(BASE/'run/docker.sock'),DOCKER_CONFIG=str(BASE/'config/client'),LD_LIBRARY_PATH=str(BASE/'tools/usr/lib64'))
    return sp.check_output([BASE/'tools/usr/bin/docker',*args],env=env,text=True,stderr=sp.STDOUT).strip()

def container_data():
    cid=docker('ps','--filter','label=com.docker.compose.project=agentos-p1-odoo','--filter','label=com.docker.compose.service=odoo','--format','{{.ID}}')
    full,pid=docker('inspect','--format','{{.Id}} {{.State.Pid}}',cid).split()
    # The service is fixed. Map namespaces using solely this process's metadata.
    status=docker('exec',cid,'cat','/proc/1/status')
    inside=int(re.search(r'^Pid:\s*(\d+)',status,re.M)[1])
    ns=docker('exec',cid,'readlink','/proc/1/ns/pid')
    meta=json.loads(command(['sudo','-n','python3',str(HERE/'identity.py')]))
    assert meta['nspid'][-1]==inside and str(meta['pid_namespace']) in ns
    return dict(id=full,engine_pid=int(pid),inside_pid=inside,inside_namespace=ns,process=meta)

def log_receipts(cid,prefix,start):
    lines=docker('logs','--since',start,cid).splitlines()
    pattern=re.compile(r'\s(\d+) INFO agentos_p1 werkzeug:.*"POST /web/dataset/call_kw/purchase.order/read\?agentos_p1=('+re.escape(prefix)+r'-\d{3})(?:#purchase\.order\.read)? HTTP/[\d.]+" (\d+)')
    receipts=[]
    for line in lines:
        match=pattern.search(line)
        if match: receipts.append(dict(container_pid=int(match[1]),operation=match[2],http_status=int(match[3]),wall_text=line[:23]))
    return receipts

def run_group(mode,n,browser=None,prefix=None):
    kinds={'baseline':[],'ebpf':['file','net'],'uprobe':['entry','exit'],'ld':[],'multi':['file','net','entry','exit']}[mode]
    p=fixture(mode in ('ld','multi')); neg=fixture(False)
    identity=proc_meta(p.pid); neg_identity=proc_meta(neg.pid)
    probe=None; rows=[]; browser_rows=[]
    try:
        if kinds: probe=Probe(p,kinds)
        cpu_before,_=target_sample(p.pid)
        for idx in range(1,n+1):
            started=time.monotonic_ns()
            row=step(p,idx); rows.append(row)
            if idx<=5: step(neg,idx)
            if browser: browser_rows.append(browser.read(f'{prefix}-{idx:03d}'))
            row.update(coordinator_start=started,coordinator_end=time.monotonic_ns())
        cpu_after,rss=target_sample(p.pid)
        p.stdin.close();neg.stdin.close()
        code,target_usage=finish(p); negative_code,_=finish(neg)
        target_usage.update(target_work_cpu_ns=cpu_after-cpu_before,target_hwm_kib=rss)
        assert code==negative_code==0
    finally:
        if p.returncode is None: p.kill();p.wait()
        if neg.returncode is None: neg.kill();neg.wait()
        observer_usage=probe.close() if probe else None
    return dict(mode=mode,n=n,identity=identity,negative_identity=neg_identity,negative_operations=5,target_usage=target_usage,
                observer_usage=observer_usage,kernel_events=probe.events if probe else [],kernel_counts=probe.counts if probe else {},
                diagnostics=probe.errors if probe else [],rows=rows,browser=browser_rows)

def main():
    sp.run(['bash',str(HERE/'build.sh')],check=True)
    notes=sp.check_output([P0/'fedora/usr/bin/readelf','-n',str(FIX)],env=dict(os.environ,LD_LIBRARY_PATH=str(P0/'fedora/usr/lib64')),text=True)
    build_id=re.search(r'Build ID: ([0-9a-f]+)',notes)[1]
    OUT.mkdir(parents=True,exist_ok=True)
    prefix='p1c-'+uuid.uuid4().hex[:10]
    # Joint run kept out of the five timing groups, so browser idle does not bias the comparison.
    start=datetime.datetime.now(datetime.timezone.utc).isoformat()
    refresh=sys.argv[1:] in (['--refresh-benchmark'],['--refresh-repeat-benchmark'])
    repeat=sys.argv[1:]==['--repeat']
    container=None if refresh else container_data()
    if sys.argv[1:]==['--reuse-benchmark']:
        previous=json.loads((OUT/'correlation-raw.json').read_text())
        assert previous['boot']==BOOT and previous['fixture_sha256']==digest(FIX)
        groups=previous['benchmark']
        assert len(groups)==10 and all(g['n']==N for g in groups)
    else:
        assert not sys.argv[1:] or refresh or repeat
        groups=[]
        for modes in [('baseline','ebpf','uprobe','ld','multi'),('multi','ld','uprobe','ebpf','baseline')]:
            for mode in modes:
                print('probe benchmark',mode,flush=True)
                groups.append(run_group(mode,N))
    if refresh:
        saved=OUT/('correlation-repeat-raw.json' if sys.argv[1:]==['--refresh-repeat-benchmark'] else 'correlation-raw.json')
        previous=json.loads(saved.read_text())
        assert previous['boot']==BOOT and previous['fixture_sha256']==digest(FIX)
        previous['benchmark']=groups
        previous['benchmark_start']=start
        saved.write_text(json.dumps(previous,separators=(',',':'))+'\n')
        return
    browser=Browser()
    try: joint=run_group('multi',N,browser,prefix)
    finally: browser.close()
    receipts=log_receipts(container['id'],prefix,start)
    out=dict(version=1,prefix=prefix,start=start,boot=BOOT,host=HOST,fixture_sha256=digest(FIX),
        fixture_build_id=build_id,
        container=container,browser_identity=browser.ident,benchmark=groups,joint=joint,server_receipts=receipts)
    file='correlation-repeat-raw.json' if repeat else 'correlation-raw.json'
    (OUT/file).write_text(json.dumps(out,separators=(',',':'))+'\n')
    print('finished',len(receipts),'server receipts',flush=True)
if __name__=='__main__': main()
