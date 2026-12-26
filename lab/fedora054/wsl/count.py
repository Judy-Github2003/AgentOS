"""Fixed self-owned file-count experiment. No target or symbol arguments accepted."""
import hashlib, json, os, platform, re, secrets, select, signal, subprocess, sys, tempfile
from pathlib import Path

CHECKSUM = "c8d570302725bd1a3ed2f23bfa8d83dd78bde95daa98856279343052db5799c9"
TOOL = Path("/home/agentos/.local/share/agentos-discovery-lab/rust-fixture-gps3Pvzr/bpftrace")
CHILD = """
import ctypes, os, sys
append=ctypes.CDLL('../append.so').aos_append
append.argtypes=[ctypes.c_int]
append.restype=ctypes.c_int
assert os.getuid()==1000 and os.geteuid()==1000
def batch(name,count):
    with open(name,'xb') as f:
        for i in range(count):
            if append(f.fileno()) != 1: raise IOError('append failed')
        os.fsync(f.fileno())
        print(name,count,os.fstat(f.fileno()).st_size,flush=True)
batch('before',2)
assert input()=='run'
batch('primary',7)
assert input()=='stop'
batch('after',3)
"""

def expect(p, line):
    if not select.select([p.stdout],[],[],24)[0] or p.stdout.readline().strip() != line:
        raise RuntimeError('missing '+line)


def main(base):
    operation='wsl-'+secrets.token_hex(6)
    request='wsl-r'+secrets.token_hex(5)
    if len(sys.argv)!=1 or os.getuid()!=0 or 'microsoft' not in platform.release().lower():
        raise RuntimeError('dedicated WSL only')
    tool=base/'bpftrace'
    tool.write_bytes(TOOL.read_bytes())
    if hashlib.file_digest(tool.open('rb'),'sha256').hexdigest()!=CHECKSUM:
        raise RuntimeError('P0 tool hash mismatch')
    tool.chmod(0o700)
    binary=base/'append.so'
    binary.write_bytes(Path('append.so').read_bytes())
    binary.chmod(0o555)
    data=base/'work'
    data.mkdir()
    data.chmod(0o700)
    os.chown(data,1000,1000)
    base.chmod(0o711)
    program=f'''BEGIN {{ printf("ARMED\\n"); }}
uprobe:{binary}:aos_append {{ @enters = count(); }}
uretprobe:{binary}:aos_append {{ @returns = count(); }}'''
    worker=subprocess.Popen([sys.executable,'-I','-S','-c',CHILD],user=1000,group=1000,extra_groups=[],
                            cwd=data,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
    tracer=None
    try:
        expect(worker,'before 2 16')
        tracer=subprocess.Popen([str(tool),'-q','-B','line','-p',str(worker.pid),'-e',program],
                                cwd=base,stdout=subprocess.PIPE,text=True,env={"PATH":"/usr/sbin:/usr/bin","HOME":str(base),"TMPDIR":str(base)})
        expect(tracer,'ARMED')
        worker.stdin.write('run\n')
        worker.stdin.flush()
        summary=worker.stdout.readline().strip().split()
        if summary!=['primary','7','56']: raise RuntimeError('wrong child result')
        tracer.send_signal(signal.SIGINT)
        trace=tracer.communicate(timeout=12)[0].strip()
        worker.stdin.write('stop\n')
        worker.stdin.flush()
        expect(worker,'after 3 24')
        if worker.wait(timeout=4) or tracer.returncode: raise RuntimeError('child failure')
        sizes={k:(data/k).stat().st_size for k in ['before','primary','after']}
        counts={k:int(v) for k,v in re.findall(r'@(enters|returns):\s*(\d+)',trace)}
        if sizes != {'before':16,'primary':56,'after':24} or counts!={'enters':7,'returns':7}:
            raise ValueError((sizes,trace))
        return dict(status="PASS",platform=platform.release(),distro=platform.freedesktop_os_release()["PRETTY_NAME"],
                    collector="bpftrace 0.27.1",collectorSha256=CHECKSUM,probe="private file uprobe + uretprobe",
                    workerUid=1000,workerPid=worker.pid,elfSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                    counters=counts,tracerText=trace,fileBytes=sizes,rowSize=8,workerBytes=int(summary[2]),affectedRecords=int(summary[1]),
                    operation=operation,request=request)
    finally:
        for p in (tracer,worker):
            if p and p.poll() is None:
                p.kill()
                p.wait()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='aos054_') as folder:
        info=main(Path(folder))
    info["temporaryRootRemoved"]=not Path(folder).exists()
    print(json.dumps(info))
