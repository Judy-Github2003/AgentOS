"""Isolated desktop acceptance. Never use the user's interactive desktop, apps or profile."""
from __future__ import annotations
import ctypes as C, ctypes.wintypes as W, json, os, re, queue, socket, statistics, threading, subprocess, sys, time, traceback
from datetime import datetime, timezone
from pathlib import Path
studio,chrome,run,node=map(Path,sys.argv[1:])
desktop=os.environ['AGENTOS_TEST_DESKTOP']
clock=time.perf_counter_ns
def require(ok,msg):
    if not ok: raise RuntimeError(msg)
def event(kind,**data):
    with (run/'trace.jsonl').open('a',encoding='utf-8') as log:
        print(json.dumps(dict(kind=kind,at_utc=datetime.now(timezone.utc).isoformat(),qpc_ns=clock(),**data),ensure_ascii=False),file=log)
require(run.resolve()==Path.cwd().resolve() and re.fullmatch(r'run-[a-f0-9]{32}',run.name),'Wrong cwd')
for k in ('AGENTOS_LIVE_HOME','APPDATA','LOCALAPPDATA','USERPROFILE','TEMP','TMP'):
    require(Path(os.environ[k]).resolve()==(run/k).resolve(),'Isolated directories required')
require(re.fullmatch(r'AgentOS-Test-[a-f0-9]{32}',desktop),'Launcher required')
dll=os.add_dll_directory(str(Path(sys.executable).parent/'Lib'/'site-packages'/'pywin32_system32'))
import win32process as proc,win32gui as gui,win32api as api,win32con as con,win32event as evt,win32job as jobs
u=C.WinDLL('user32',use_last_error=True)
k=C.WinDLL('kernel32',use_last_error=True)
def bind(lib,name,result,*args):
    f=getattr(lib,name);f.argtypes=args;f.restype=result;return f
thread_desktop=bind(u,'GetThreadDesktop',W.HANDLE,W.DWORD)
input_desktop=bind(u,'OpenInputDesktop',W.HANDLE,W.DWORD,W.BOOL,W.DWORD)
desktop_name=bind(u,'GetUserObjectInformationW',W.BOOL,W.HANDLE,C.c_int,C.c_void_p,W.DWORD,C.POINTER(W.DWORD))
close_desktop=bind(u,'CloseDesktop',W.BOOL,W.HANDLE)
is_zoomed=bind(u,'IsZoomed',W.BOOL,W.HWND)
query=bind(k,'QueryFullProcessImageNameW',W.BOOL,W.HANDLE,W.DWORD,W.LPWSTR,C.POINTER(W.DWORD))
def desk(handle):
    b=C.create_unicode_buffer(512);n=W.DWORD()
    require(handle and desktop_name(handle,2,b,C.sizeof(b),C.byref(n)),'Desktop name unavailable')
    return b.value
def guard(tid=None):
    require(desk(thread_desktop(tid or api.GetCurrentThreadId()))==desktop,'Wrong desktop')
    d=input_desktop(0,False,1)
    try: require(desk(d)!=desktop,'Interactive desktop denied')
    finally:
        if d:close_desktop(d)
def image(h):
    b=C.create_unicode_buffer(32768);n=W.DWORD(len(b))
    require(query(int(h),0,b,C.byref(n)),'Image identity unavailable')
    return Path(b.value).resolve()
def parent_guard():
    require(os.getppid()==int(os.environ['AGENTOS_TEST_PARENT']),'Lost parent')
    for pid,path in ((os.getppid(),node),(int(os.environ['AGENTOS_TEST_RUNNER']),None)):
        handle=api.OpenProcess(0x101000,False,pid)
        try:
            require(evt.WaitForSingleObject(handle,0)==258,'Parent exited')
            exe=image(handle)
            require(exe==path.resolve() if path else exe.name.lower()=='isolated.exe','Unknown parent')
        finally:handle.Close()
guard();parent_guard()
event('isolation',desktop=desktop,interactive=False,ppid=os.getppid(),pid=os.getpid(),clock=time.get_clock_info('perf_counter').implementation)
blocked=[]
def deny(label):
    def stop(*args,**kwargs):
        blocked.append(label);raise RuntimeError('Blocked '+label)
    return stop
socket.socket.connect=deny('connect')
socket.socket.connect_ex=deny('connect_ex')
socket.create_connection=deny('create_connection')
import win32pipe, win32file, win32security
import comtypes.client
comtypes.client.gen_dir=None
U=comtypes.client.GetModule('UIAutomationCore.dll')
auto=comtypes.client.CreateObject(U.CUIAutomation,interface=U.IUIAutomation)
job=jobs.CreateJobObject(None,desktop+'-windows')
info=jobs.QueryInformationJobObject(job,jobs.JobObjectExtendedLimitInformation)
info['BasicLimitInformation']['LimitFlags'] |= jobs.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
jobs.SetInformationJobObject(job,jobs.JobObjectExtendedLimitInformation,info)
apps=[];rows=[];cleanup=[];cases=[]
def start(name,path,args,tag):
    si=proc.STARTUPINFO();si.lpDesktop=desktop
    C.windll.kernel32.SetDllDirectoryW(None)
    hp,ht,pid,tid=proc.CreateProcess(str(path),subprocess.list2cmdline([str(path),*map(str,args)]),None,None,False,con.CREATE_SUSPENDED,None,str(run),si)
    try:
        jobs.AssignProcessToJobObject(job,hp)
        require(image(hp)==path.resolve() and jobs.IsProcessInJob(hp,job),'Wrong executable or job')
        a=dict(name=name,path=path,hp=hp,pid=pid,tag=tag);apps.append(a)
        require(proc.ResumeThread(ht)==1,'Resume failed')
    except Exception:
        api.TerminateProcess(hp,6);raise
    finally:ht.Close()
    event('started',app=name,pid=pid,tag=tag)
    deadline=clock()+16_000_000_000
    while clock()<deadline:
        require(evt.WaitForSingleObject(hp,0)==258,'Application exited during startup')
        matches=[]
        def match(h,_):
            if proc.GetWindowThreadProcessId(h)[1]==pid and gui.IsWindowVisible(h) and tag in gui.GetWindowText(h):matches.append(h)
            return True
        cb=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
        u.EnumWindows(cb(match),0)
        if len(matches)==1:
            a['h']=matches[0]
            check(a)
            event('ready',app=name,pid=pid,hwnd=a['h'],title=gui.GetWindowText(a['h']),state=state(a))
            return a
        time.sleep(.04)
    raise RuntimeError(name+' window unavailable')
def check(a):
    guard();parent_guard()
    tid,pid=proc.GetWindowThreadProcessId(a['h'])
    require(pid==a['pid'] and gui.IsWindowVisible(a['h']) and a['tag'] in gui.GetWindowText(a['h']),'Window changed')
    guard(tid)
    require(evt.WaitForSingleObject(a['hp'],0)==258 and jobs.IsProcessInJob(a['hp'],job) and image(a['hp'])==a['path'].resolve(),'Application identity changed')
def state(a):
    h=a['h']
    return dict(zoomed=bool(is_zoomed(h)),iconic=bool(gui.IsIconic(h)),rect=list(gui.GetWindowRect(h)))

def snapshot(a):
    """Independent Windows UIA query. Does not reuse Studio's reader, process or references."""
    check(a)
    root = auto.ElementFromHandle(a['h'])
    tabs = root.FindAll(4,auto.CreatePropertyCondition(30003,50019))
    data=[]
    for i in range(tabs.Length):
        tab=tabs.GetElement(i)
        selected=tab.GetCurrentPattern(10010).QueryInterface(U.IUIAutomationSelectionItemPattern)
        require(tab.CurrentProcessId == a['pid'], 'UIA owner changed')
        data.append(dict(name=tab.CurrentName,owner=tab.CurrentProcessId,selected=bool(selected.CurrentIsSelected)))
    return dict(title=gui.GetWindowText(a['h']), tabs=data, state=state(a))

def verify_effect(a,title,zoom=None):
    view=snapshot(a)
    sel=[t['name'] for t in view['tabs'] if t['selected']]
    require(len(view['tabs'])==4 and len(sel)==1 and title in sel[0] and title in view['title'], 'Unconfirmed title or selected tab')
    if zoom is not None:
        require(view['state']['zoomed']==zoom, 'Unexpected zoom state')
    return view

def read_pipe(handle, inbox):
    pending=b''
    try:
        while True:
            _,data=win32file.ReadFile(handle,65536)
            if not data:
                break
            pending+=data
            if len(pending)>2**23:
                raise ValueError('Output too large')
            while b'\n' in pending:
                line,pending=pending.split(b'\n',1)
                inbox.put(json.loads(line.decode("utf-8")))
    except Exception:
        pass
    finally:
        inbox.put(None)

class MCP:
    def __init__(self):
        guard();parent_guard()
        inherit=win32security.SECURITY_ATTRIBUTES();inherit.bInheritHandle=1
        ci,self.tx=win32pipe.CreatePipe(inherit,0)
        self.rx,co=win32pipe.CreatePipe(inherit,0)
        for h in (self.tx,self.rx):
            api.SetHandleInformation(h,1,0)
        si=proc.STARTUPINFO()
        si.lpDesktop=desktop
        si.dwFlags=con.STARTF_USESTDHANDLES
        si.hStdInput,si.hStdOutput=ci,co
        si.hStdError=win32file.CreateFile(str(run/'server.stderr'),con.GENERIC_WRITE,1,inherit,con.CREATE_NEW,con.FILE_ATTRIBUTE_NORMAL,None)
        args=[str(studio),'--desktop-agent-mcp']
        self.hp,ht,self.pid,tid=proc.CreateProcess(str(studio),subprocess.list2cmdline(args),None,None,True,
                con.CREATE_SUSPENDED|0x08000000,None,str(run),si)
        try:
            jobs.AssignProcessToJobObject(job,self.hp)
            require(image(self.hp)==studio.resolve() and jobs.IsProcessInJob(self.hp,job),'Wrong MCP process or job')
            require(proc.ResumeThread(ht)==1,'MCP resume failed')
        except Exception:
            api.TerminateProcess(self.hp,6)
            raise
        finally:
            ht.Close();ci.Close();co.Close();si.hStdError.Close()
        self.tid=tid
        self.inbox=queue.Queue()
        self.seq=0
        self.reader=threading.Thread(target=read_pipe,args=(self.rx,self.inbox),daemon=True)
        self.reader.start()
        event("server",pid=self.pid,tid=self.tid,command=studio.name+' --desktop-agent-mcp')

    def rpc(self,method,params):
        guard();parent_guard()
        require(evt.WaitForSingleObject(self.hp,0)==258 and jobs.IsProcessInJob(self.hp,job),'MCP not running')
        self.seq+=1
        request={'jsonrpc':'2.0','id':self.seq,'method':method,'params':params}
        event('request',request=request)
        encoded=(json.dumps(request,ensure_ascii=False)+'\n').encode()
        start=clock()
        win32file.WriteFile(self.tx,encoded)
        reply=self.inbox.get(timeout=20)
        end=clock()
        require(isinstance(reply,dict) and reply.get('id')==self.seq and reply.get('jsonrpc')=='2.0', 'Missing/mismatched JSON-RPC response')
        if params.get('name')=='desktop_windows':
            for item in reply.get('result',{}).get('structuredContent',{}).get('windows',[]):
                guard(proc.GetWindowThreadProcessId(item['id'])[0])
        event('response',response=reply,start_ns=start,end_ns=end)
        self.last_ms=(end-start)/1e6
        require('result' in reply, 'RPC failed '+str(reply.get('error')))
        return reply['result']

    def initialize(self):
        hello=self.rpc('initialize',dict(protocolVersion='2025-06-18',clientInfo=dict(name='AgentOSWindowsCheck',version='0.3.7'),capabilities={}))
        require(hello.get('capabilities',{}).get('tools') is not None,'MCP tools required')
        guard(self.tid)
        win32file.WriteFile(self.tx,b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
        tools=self.rpc('tools/list',{})['tools']
        names={t['name'] for t in tools}
        require({'desktop_'+n for n in ['windows','connect','observe','inspect','find','verify','window','watch','stop','status']}<=names, 'Incomplete MCP tools')
        require(len(names)==len(tools),'Duplicate MCP tools')
        self.names=sorted(names)

    def call(self,tool,args,expected_error=None):
        result=self.rpc('tools/call',dict(name='desktop_'+tool,arguments=args))
        if expected_error:
            require(result.get('isError') is True,'Expected tool rejection')
            reason=result['content'][0]['text']
            require('UNKNOWN' not in reason,'Unknown operation outcome, never replay')
            if expected_error!='*':
                require(expected_error in reason, 'Unexpected rejection '+reason)
            return reason
        require(not result.get('isError'), 'Unexpected tool failure '+str(result.get('content'))[:180])
        return result['structuredContent']

    def close(self):
        self.tx.Close()
        self.reader.join(3)
        self.rx.Close()
        evt.WaitForSingleObject(self.hp,3000)
        code=proc.GetExitCodeProcess(self.hp)
        self.hp.Close()
        event('server_exit',pid=self.pid,exit_code=code)
        return code

def passed(case,**info):
    cases.append(case)
    event('check',case=case,**info)

def exercise(a,server):
    server.initialize()
    require(not server.call('status',{})['bound'],'New MCP already bound')
    items=server.call('windows',{})['windows']
    targets=[w for w in items if w['id']==a['h'] and w['app'].lower()=='chrome.exe' and tag in w['title']]
    require(len(targets)==1,'Exactly one matching window required')
    w=targets[0]
    filtered=server.call('windows',dict(app='Chrome',query=tag))
    require(filtered['windows']==[w] and not filtered['truncated'], 'Window filter mismatch')
    passed('discover',id=w['id'])
    args=dict(id=w['id'],key=w['key'])
    ro=server.call('connect',args)
    require(not ro['allowActions'],'Expected read-only')
    current=next(x for x in labels[:2] if x in gui.GetWindowText(a['h']))
    verify_effect(a,current,False)
    destination=next(x for x in labels[:2] if x!=current)
    server.call('window',dict(session=ro['session'],action='tab',operation='readonly-001',title=destination),'read_only')
    passed('read_only',view=verify_effect(a,current,False))
    rw=server.call('connect',dict(**args,allowActions=True))
    session=rw['session']
    require(rw['allowActions'] and ro['session']!=session,'Session rotation required')
    server.call('observe',dict(session=ro['session']),'session_changed')
    passed('stale_session')
    for action in ['observe','inspect','find']:
        query=dict(session=session)
        if action=='find':
            query.update(query=tag)
        resp=server.call(action,query)
        controls=resp['controls']
        require(isinstance(controls,list),'Missing controls')
        require(all(set(('label','ref','role','action','enabled'))<=c.keys() for c in controls),'Control contract incomplete')
        if action=='find':
            require(resp['count']==len(controls) and all(tag in c['label'] for c in controls),'Unexpected search match')
        passed(action,controls=len(controls),matches=sum(tag in c['label'] for c in controls),truncated=resp.get('truncated'))
    def chrome_label(label):
        # Chrome may decorate a TabItem with the transient process memory usage,
        # including while selected on a non-interactive desktop.
        return re.sub(r' - (?:内存用量|Memory usage) - [0-9.,]+ [KMGT]?B$','',label)
    # A read-only verification can lose the UIA reference while Chrome rebuilds
    # its accessibility tree. Rediscover once and validate the selected tab from
    # Windows first. Never send a retry for a mutating call.
    decisions=[]
    for desired in (True,False):
        for attempt in range(2):
            active=[row for row in controls if chrome_label(row['label'])==current and row['role']=='选项卡' and row['action']=='select' and row['value'] is True and not row['ambiguous']]
            require(len(active)==1 and not resp.get('truncated'),'Missing or ambiguous selected tab')
            verification=dict(session=session,ref=active[0]['ref'],desired=desired)
            result=server.rpc('tools/call',dict(name='desktop_verify',arguments=verification))
            if not result.get('isError'):
                require(result['structuredContent']['matched'] is desired,'Wrong selected control verification')
                decisions.append(result['structuredContent'])
                break
            require(attempt==0 and result['content'][0]['text']=='stale_ref','Verification failure '+str(result['content']))
            previous=active[0]['ref']
            event('stale_ref',request_id=server.seq,prior=previous,view=verify_effect(a,current,False))
            resp=server.call('find',dict(session=session,query=current,exact=False))
            controls=resp['controls']
            event('rediscovery',request_id=server.seq,prior=previous,found=[t['ref'] for t in controls])
    event('verify_ref',ran=True,positive=decisions[0],negative=decisions[1])
    for kind,title in [('duplicate',labels[-1]),('missing','无此记录 '+tag),('partial',destination[:3])]:
        reason=server.call('window',dict(session=session,action='tab',operation='invalid-'+kind,title=title),'ambiguous' if kind=='duplicate' else 'not_found')
        passed(kind,reason=reason,view=verify_effect(a,current,False))
    noop=server.call('window',dict(session=session,action='tab',operation='already-selected',title=current))
    require(noop.get('status')=='verified' and noop.get('dispatched') is False and noop.get('result')=='unchanged', 'No-op dispatched')
    passed('unchanged',view=verify_effect(a,current,False))
    first=None
    for i in range(6):
        destination=next(x for x in labels[:2] if x!=current)
        op=dict(session=session,operation='switch-%02d'%i,action='tab',title=destination)
        resp=server.call('window',op)
        elapsed=server.last_ms
        require(resp.get('status')=='verified' and resp.get('dispatched') is True and not resp.get('replayed'),'Action not verified')
        view=verify_effect(a,destination,False)
        row=dict(request_id=server.seq,round=i+1,operation=op['operation'],target=destination,before=current,view=view,request_to_receipt_ms=elapsed)
        event('trial',**row)
        rows.append(row)
        current=destination
        if i==0:
            first=op
            verdict=server.call('verify',dict(session=session,titleContains=current))
            require(verdict.get('matched') is True,'Title verification failed')
            passed('verify_title')
            server.call('connect',args,'window_changed')
            require(server.call('status',{})['session']==session,'Old discovery key changed active session')
            passed('stale_window_key')
            now=server.call('watch',dict(session=session,titleContains=current,timeoutMs=600))
            require(now.get('matched') is True and now.get('status')=='verified','Watch did not see selected title')
            passed('watch')
            later=server.call('watch',dict(session=session,titleContains='无此记录 '+tag,timeoutMs=180))
            require(later.get('matched') is False and later.get('status')=='timeout' and later['checks']>=2,'Missing title reported as selected')
            passed('watch_timeout',checks=later['checks'])
        if i==1:
            require(first['title']!=current,'Bad replay setup')
            again=server.call('window',first)
            require(again.get('replayed') and again['status']=='verified','Receipt not replayed')
            passed('replay',original=first['title'],view=verify_effect(a,current,False))
            server.call('window',dict(session=session,operation=first['operation'],action='maximize'),'operation_conflict')
            passed('conflict',view=verify_effect(a,current,False))
    for action in ('maximize','restore'):
        resp=server.call('window',dict(session=session,operation='size-'+action,action=action))
        require(resp.get('status')=='verified','Window state not confirmed')
        passed(action,view=verify_effect(a,current,action=='maximize'))
    stopped=server.call('stop',dict(session=session))
    require(stopped.get('bound') is False and not server.call('status',{})['bound'],'Not disconnected')
    server.call('inspect',dict(session=session),'*')
    passed('stop',view=verify_effect(a,current,False))

error=None
server=None
exit_code=None
try:
    tag='AOS-'+run.name[4:12]
    labels=['应收账单 '+tag,'库存盘点 '+tag,'重复记录 '+tag,'重复记录 '+tag]
    urls=[]
    for idx,name in enumerate(labels):
        file=run/('tab-'+str(idx)+'.html')
        file.write_text('<!doctype html><html lang="zh"><meta charset="utf-8"><title>'+name+'</title><h1>'+name+'</h1><button type="button">明细浏览</button><p>本地空白数据</p></html>',encoding='utf-8')
        urls.append(file.as_uri())
    a=start('Chrome',chrome,['--user-data-dir='+str(run/'profile'),'--no-first-run','--no-default-browser-check','--disable-background-networking','--disable-component-update','--disable-sync','--disable-extensions','--disable-gpu','--disable-default-apps','--disable-breakpad','--disable-background-mode','--disable-crash-reporter','--host-resolver-rules=MAP * ~NOTFOUND','--proxy-server=http://127.0.0.1:1','--window-size=1030,680','--new-window',*urls],tag)
    time.sleep(.55)
    server=MCP()
    exercise(a,server)
except Exception:
    error=traceback.format_exc();event("failure",error=error)
finally:
    if server:
        try:
            exit_code=server.close()
        except Exception:
            event('server_close_error',error=traceback.format_exc())
    for a in apps:
        if 'h' in a:
            try:
                check(a);gui.PostMessage(a['h'],con.WM_CLOSE,0,0)
            except Exception as e:event('close_notice',app=a['name'],message=str(e))
    for a in apps:evt.WaitForSingleObject(a['hp'],2500)
    remained=jobs.QueryInformationJobObject(job,jobs.JobObjectBasicAccountingInformation)['ActiveProcesses']
    if remained:jobs.TerminateJobObject(job,9)
    for a in apps:
        exited=evt.WaitForSingleObject(a['hp'],2000)==0
        cleanup.append(dict(app=a['name'],pid=a['pid'],exited=exited,exit_code=proc.GetExitCodeProcess(a['hp'])))
        a['hp'].Close()
    still=jobs.QueryInformationJobObject(job,jobs.JobObjectBasicAccountingInformation)['ActiveProcesses']
    job.Close()
    event('cleanup',jobs_forced=remained,remaining=still,apps=cleanup)
def stats(s):
    return {"n":len(s),"median_ms":statistics.median(s),"min_ms":min(s),"max_ms":max(s)} if s else {"n":0}
summary=dict(desktop=desktop,tools=getattr(server,'names',[]),checks=cases,trials=len(rows),
             receipt_ms=stats([r['request_to_receipt_ms'] for r in rows]),server_exit=exit_code,cleanup=cleanup,
             job_remaining=still,blocked=blocked,error=error)
(run/'summary.json').write_text(json.dumps(summary,indent=2,ensure_ascii=False),encoding='utf-8')
sys.exit(0 if error is None and exit_code==0 and not blocked and not still and len(rows)==6 else 1)
