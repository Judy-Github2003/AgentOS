"""Protocol integration test. Private scratch configuration, ephemeral thread, no model turns."""
import json, os, queue, subprocess, sys, threading, time
from pathlib import Path
exe,cli,root=map(Path,sys.argv[1:4])
root.mkdir(parents=True,exist_ok=False)
home=root/'home'
home.mkdir()
(home/'config.toml').write_text(
    '[mcp_servers.agentos-desktop]\ncommand='+json.dumps(str(exe))+
    '\nargs=["--desktop-agent-mcp"]\nstartup_timeout_sec=15\n',encoding='utf-8')
env={k:v for k,v in os.environ.items() if k.upper() in {'SYSTEMROOT','SYSTEMDRIVE','WINDIR','PATH','PATHEXT','COMSPEC','PROGRAMFILES','PROCESSOR_ARCHITECTURE','TEMP','TMP','AGENTOS_TEST_DESKTOP'}}
env.update(CODEX_HOME=str(home),LOCALAPPDATA=str(root),USERPROFILE=str(root),APPDATA=str(root))
p=subprocess.Popen([str(cli),'app-server'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,cwd=root,env=env,creationflags=subprocess.CREATE_NO_WINDOW)
q=queue.Queue()
def reader():
    for line in p.stdout:
        try:q.put(json.loads(line))
        except ValueError:continue
threading.Thread(target=reader,daemon=True).start()
seq=0
def send(msg):
    p.stdin.write(json.dumps(msg).encode()+b'\n')
    p.stdin.flush()
def call(method,params):
    global seq
    seq+=1
    send(dict(method=method,id=seq,params=params))
    until=time.monotonic()+35
    while True:
        r=q.get(timeout=max(.01,until-time.monotonic()))
        if 'method' in r and 'id' in r:
            send(dict(id=r['id'],error={'code':-32601,'message':'unsupported'}))
        if r.get('id')!=seq or 'method' in r:continue
        if r.get('error'):raise RuntimeError((method,str(r['error'])[:280]))
        return r['result']
try:
    call('initialize',dict(clientInfo={'name':'agentos_check','title':'AgentOS Desktop Test','version':'0.3.7'},capabilities={'experimentalApi':True}))
    send(dict(method='initialized'))
    print('Initialized',flush=True)
    reply=call('mcpServerStatus/list',dict(limit=100,detail='full'))
    machines=[r for r in reply['data'] if r['name']=='agentos-desktop']
    assert len(machines)==1, 'MCP not found'
    names=sorted(machines[0]['tools'])
    print(json.dumps({'count':len(names),'tools':names}),flush=True)
    assert len(names)==23
    thread=call('thread/start',dict(cwd=str(root),ephemeral=True))
    print('Ephemeral thread ready',flush=True)
    result=call('mcpServer/tool/call',dict(server='agentos-desktop',threadId=thread['thread']['id'],tool='desktop_status',arguments={}))
    print(json.dumps(result)[:400],flush=True)
    assert result.get('isError')!=True and (result.get('structuredContent') or json.loads(result['content'][0]['text']))['bound']==False
    print('PASS: local Codex -> MCP -> status. No model request, no existing user session.',flush=True)
finally:
    p.stdin.close()
    try:p.wait(timeout=3)
    except subprocess.TimeoutExpired:p.kill();p.wait()
