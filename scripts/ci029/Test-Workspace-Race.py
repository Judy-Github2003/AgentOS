"""Fedora: run on an idle test installation. No remote IO and no desktop data."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
import json
import sys
import subprocess
import threading

def check(cond, message):
    if not cond:
        raise RuntimeError(message)

def run(binary, rounds=5):
    def status():
        return json.loads(subprocess.check_output([binary, '--status'], timeout=10))
    check(status()['active']==0, 'requires an idle installation')
    outputs=[]
    for n in range(rounds):
        with ExitStack() as stack, ThreadPoolExecutor(max_workers=8) as pool:
            gate=threading.Barrier(8,timeout=15)
            processes=[]
            def close(p):
                p.stdin.close()
                try:
                    check(p.wait(timeout=15)==0, 'unexpected child exit')
                finally:
                    if p.poll() is None:
                        p.kill()
                        p.wait()
                    p.stdout.close()
            for _ in range(8):
                p=subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
                stack.callback(close,p)
                processes.append(p)
            def rpc(p, number, op, **args):
                request={'jsonrpc':'2.0','id':number,'method':'tools/call',
                         'params':{'name':'workspace.'+op,'arguments':args}}
                if op=='hello':
                    request.update(method='initialize',params={'protocolVersion':'2025-06-18',
                        'clientInfo':{'name':'agentos-race','version':'0.4.1'},'capabilities':{}})
                p.stdin.write((json.dumps(request)+'\n').encode())
                p.stdin.flush()
                frame=json.loads(p.stdout.readline(1048576))
                check(frame['id']==number and frame['jsonrpc']=='2.0','response mismatch')
                return frame['result']
            def enter(p):
                check(rpc(p,1,'hello')['serverInfo']['name']=='agentos-spaces','not workspaces')
                p.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
                p.stdin.flush()
                gate.wait()
                return rpc(p,2,'open',profile='openapi',request_id='same-connection-local-id')
            results=list(pool.map(enter,processes))
            owners=[]
            codes=[]
            for p,reply in zip(processes,results):
                if reply['isError']:
                    codes.append(reply['content'][0]['text'])
                    check(rpc(p,3,'list')['structuredContent']['workspaces']==[],'unexpected admission')
                else:
                    owners.append((p,reply['structuredContent']['workspace_id']))
            check(len(owners)==4 and len({w for _,w in owners})==4 and codes==['CAPACITY_FULL']*4,'admission race')
            peak=status()
            check(peak['active']==4 and peak['available']==0,'wrong load')
            p,wid=owners[0]
            closed=rpc(p,4,'close',workspace_id=wid)
            check(closed['structuredContent']['cleanup']=='verified','no close receipt')
            stale=rpc(p,5,'open',profile='openapi',request_id='same-connection-local-id')
            check(stale['isError'] and stale['content'][0]['text']=='WORKSPACE_CLOSED','stale open')
            check(status()['active']==3, 'accidental reopen')
        end=status()
        check(end['active']==0 and end['available']==4,'lease leak on EOF')
        data={'round':n+1,'peak':peak,'admitted':[w for _,w in owners],'denied':codes,
              'staleOpenRejected':True,'afterEOF':end}
        print(json.dumps(data),flush=True)
        outputs.append(data)
    print(json.dumps({'result':'PASS','rounds':len(outputs),'admitted':4*rounds,'rejected':4*rounds}))

if __name__=='__main__':
    run(str(Path(sys.argv[1]).resolve(strict=True)))
