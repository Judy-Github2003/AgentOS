"""Resolve Debian packages inside the pinned base; fetch signed indices on the connected host."""
import concurrent.futures, gzip, hashlib, lzma, re, subprocess, sys, tempfile
from pathlib import Path

BASE=Path(__file__).resolve().parents[1]
LOCK=dict(line.split("=",1) for line in (BASE/"base.lock").read_text().splitlines() if line)
IMAGE=LOCK["DEBIAN_IMAGE"]
CACHE=Path(sys.argv[1]).resolve()
CACHE.mkdir(parents=True,exist_ok=True)
POOL=CACHE/"pool"
POOL.mkdir(exist_ok=True)
def cmd(*args,**kw):
    return subprocess.check_output([str(a) for a in args],**kw)
def fetch(url,path,expected=None):
    if path.is_file() and expected and hashlib.file_digest(path.open("rb"),"sha256").hexdigest()==expected:return
    with tempfile.NamedTemporaryFile(dir=path.parent,delete=False) as f: tmp=Path(f.name)
    try:
        subprocess.run(["curl","--fail","--location","--silent","--show-error","--retry","3","--max-time","180",url,"-o",str(tmp)],check=True)
        if expected and hashlib.file_digest(tmp.open("rb"),"sha256").hexdigest()!=expected:raise ValueError("Bad digest: "+path.name)
        tmp.replace(path)
    finally:tmp.unlink(missing_ok=True)

def fields(block):
    return dict(x.split(": ",1) for x in block.splitlines() if x and not x[0].isspace() and ": " in x)

key=CACHE/"debian-archive-keyring.gpg"
key.write_bytes(cmd("docker","run","--rm","--network","none",IMAGE,"cat","/usr/share/keyrings/debian-archive-keyring.gpg"))
origin="https://snapshot.debian.org/archive/debian/"+LOCK["SNAPSHOT"]+"/"
release=CACHE/"InRelease"
fetch(origin+"dists/trixie/InRelease",release)
subprocess.run(["gpgv","--keyring",str(key),str(release)],check=True)
idx="main/binary-amd64/Packages.xz"
sha_part=release.read_text().split("SHA256:",1)[1].split("\nSHA",1)[0]
hash_match=re.search(r"^ ([a-f0-9]{64})\s+\d+\s+"+re.escape(idx)+r"$",sha_part,re.M)
if not hash_match:raise ValueError("Signed index not present")
fetch(origin+"dists/trixie/"+idx,CACHE/"Packages.xz",hash_match[1])
blocks=lzma.open(CACHE/"Packages.xz","rt").read().strip().split("\n\n")
lookup={}
for b in blocks:
    f=fields(b)
    if f.get("Architecture") in ("amd64","all"):
        lookup[(f["Package"],f["Version"])]=(f,b)
# Feed apt authenticated metadata from the host. Only the query runs in this temporary container.
with tempfile.TemporaryDirectory(dir=CACHE) as qr:
    q=Path(qr);q.chmod(0o755)
    with gzip.open(q/"Packages.gz","wb",compresslevel=1) as f:f.write(("\n\n".join(blocks)+"\n").encode())
    out=cmd("docker","run","--rm","--network","none","-v",str(q)+":/index:ro",IMAGE,"sh","-ec", """
rm -f /etc/apt/sources.list.d/debian.sources
echo 'deb [trusted=yes] file:/index ./' >/etc/apt/sources.list
apt-get -qq update >&2
dpkg-query -W -f='BASE ${Package} ${Version}\\n'
apt-get --simulate --no-install-recommends install python3 ca-certificates
""",text=True)
keys=set()
for line in out.splitlines():
    if line.startswith("BASE "):
        _,p,v=line.split();keys.add((p,v))
    if line.startswith("Inst "):
        m=re.match(r"Inst (\S+)(?: \[[^\]]+\])? \((\S+)",line)
        if not m:raise ValueError(line)
        keys.add((m[1],m[2]))
records=[lookup[k] for k in sorted(keys)]
def get(pair):
    f,b=pair
    path=Path(f["Filename"])
    if path.is_absolute() or ".." in path.parts:raise ValueError("Invalid pool path")
    fetch(origin+str(path),POOL/path.name,f["SHA256"])
    return re.sub(r"^Filename: .*?$","Filename: pool/"+path.name,b,flags=re.M)
with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex: selected=list(ex.map(get,records))
with (CACHE/"Packages.gz").open("wb") as stream:
    stream.write(gzip.compress(("\n\n".join(selected)+"\n").encode(),mtime=0))
print("Verified and indexed",len(records),"packages",flush=True)
