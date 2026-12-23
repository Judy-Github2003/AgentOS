"""Inspect P1 evidence in the working tree and Git index. Never emit secret values or OCR text."""
import base64, datetime, hashlib, json, os, re, shutil, subprocess as sp, urllib.parse
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
P1=ROOT/'docs/discovery/P1'
OUT=P1/'evidence/correlation-audit.json'
LAB=Path.home()/'.local/share/agentos-discovery-lab'
BLIND_SHA='cc41191d9b2699fe8b7204cc7035b4ad03aae092efb5376da00628db14f1b054'
GIT=shutil.which('git') or '/mnt/c/Program Files/Git/cmd/git.exe'
TZ=datetime.timezone.utc
def git(*args):
    return sp.check_output([GIT,*args],cwd=ROOT)
def sha(data):
    return hashlib.sha256(data).hexdigest()
def main():
    secret={}; logins=set()
    def fields(obj):
        if not isinstance(obj,dict):return
        for key,value in obj.items():
            if isinstance(value,dict):fields(value)
            elif isinstance(value,str) and len(value)>=6:
                if key in ('password','key'):secret[value]=key
                elif key in ('login','username'):logins.add(value)
    for path in (LAB/'p1-odoo/private').glob('*.json'):fields(json.loads(path.read_text()))
    fields(json.loads((LAB/'p1-dolibarr/private/roles.json').read_text()))
    fields(json.loads((Path.home()/'agentos-dolibarr-blind-input/login.json').read_text()))
    for name in ('p1-odoo/private/odoo-db','p1-odoo/private/pg-bootstrap','p1-dolibarr/private/db','p1-dolibarr/private/dbroot','p1-dolibarr/private/admin','p1-dolibarr/private/reader.key','p1-dolibarr/private/buyer.key','p1-dolibarr/private/approver.key'):
        value=(LAB/name).read_text().strip()
        assert len(value)>=8;secret[value]='private credential'
    forms=[]
    for value,kind in secret.items():
        forms.extend((x,kind) for x in {value,urllib.parse.quote(value,safe=''),base64.b64encode(value.encode()).decode()})
    findings=[]; images=[];login_matches=[];indexed=0
    patterns={'cookie/session assignment':r'(?i)(?:PHPSESSID|session_id|sessionid|Set-Cookie|Cookie)\s*[=:]\s*["\x27]?([a-z0-9][a-z0-9._%-]{12,})',
              'query token':r'(?i)[?&](?:token|csrf|access_token|api_key|apikey)=([A-Za-z0-9%._-]{8,})',
              'authorization bearer':r'(?i)\bBearer\s+([A-Za-z0-9._~+/-]{12,})','private key block':r'-----BEGIN [A-Z ]*PRIVATE KEY-----'}
    ocr=Path(os.environ.get('AGENTOS_P1_BROWSER',str(Path.home()/'agentos-p0-browser.XsMhit')))/'ocr/root/usr'
    def examine(path,b,scope):
        suffix=Path(path).suffix.lower(); data=b.decode('utf-8',errors='ignore')
        if suffix in ('.jpg','.jpeg','.png','.webp'):
            t=sp.run([ocr/'bin/tesseract','stdin','stdout','--psm','11'],input=b,capture_output=True,env=dict(os.environ,LD_LIBRARY_PATH=str(ocr/'lib64'),TESSDATA_PREFIX=str(ocr/'share/tesseract/tessdata'),OMP_THREAD_LIMIT='1'),timeout=30)
            assert t.returncode==0,'OCR failed'
            data=t.stdout.decode(errors='ignore')
            recognized=bool(re.search(r'PO2612[-\s]*0001|juniper[-\s]*receipt|P1[-\s]*ALDER',data,re.I))
            images.append({'path':path,'scope':scope,'business_screen_recognized':recognized})
            if not recognized or re.search(r'(?i)forgot (?:your )?password|sign in|forgot password',data):
                findings.append({'path':path,'scope':scope,'field':'possible sign-in screen'})
        for value,kind in forms:
            if value in data: findings.append({'path':path,'scope':scope,'field':kind})
        for user in logins:
            if user.lower() in data.lower():login_matches.append({'path':path,'scope':scope,'field':'synthetic login identifier'})
        for kind,pattern in patterns.items():
            if re.search(pattern,data):findings.append({'path':path,'scope':scope,'field':kind})
        if suffix=='.json':
            def walk(obj):
                if isinstance(obj,list):
                    for x in obj:walk(x)
                elif isinstance(obj,dict):
                    for k,x in obj.items():
                        if k.lower() in ('password','passwd','api_key','apikey','access_token','refresh_token','cookie','session_id') and isinstance(x,str) and len(x)>7 and x.lower() not in ('unavailable','[redacted]','redacted'):
                            findings.append({'path':path,'scope':scope,'field':k})
                        walk(x)
            walk(json.loads(b))
    args=['--','docs/discovery/P1']
    indexed_rows=git('ls-files','--stage','-z',*args).decode().strip('\0').split('\0')
    index={line.split('\t',1)[1]:line.split()[1] for line in indexed_rows if line}
    listed=git('ls-files','--cached','--others','--exclude-standard','-z',*args).decode().strip('\0').split('\0')
    names=[s for s in listed if s and (ROOT/s)!=OUT]
    for name in names:
        path=ROOT/name; data=path.read_bytes() if path.is_file() else None
        if data is not None:examine(name,data,'worktree')
        if name in index:
            indexed+=1;staged=git('cat-file','blob',index[name])
            if staged!=data:examine(name,staged,'index')
    blind=P1/'blind'; manifest=blind/'SHA256SUMS.txt'
    assert sha(manifest.read_bytes())==BLIND_SHA
    verified=[]
    for entry in manifest.read_text().splitlines():
        expected,name=entry.split('  ',1)
        assert sha((blind/name).read_bytes())==expected
        verified.append(name)
    assert len(verified)==5
    unique=lambda a: [dict(items) for items in sorted({tuple(sorted(x.items())) for x in a})]
    result=dict(sampled_utc=datetime.datetime.now(TZ).isoformat(),scope='Git-index plus nonignored candidate files in docs/discovery/P1, excluding this output',
        working_or_indexed_files=len(names),indexed_files=indexed,known_secret_values_tested=len(secret),password_key_cookie_flags=unique(findings),
        synthetic_login_identifier_flags=unique(login_matches),screenshots_checked=images,blind_manifest_sha256=BLIND_SHA,blind_verified=verified)
    OUT.write_text(json.dumps(result,indent=2)+'\n');print(json.dumps(result))
    if findings:raise SystemExit(1)
if __name__=='__main__':main()
