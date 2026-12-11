"""Read only the Docker-labelled P1 Odoo init PID, validated via cgroup membership."""
from pathlib import Path
import json,os,re,subprocess,sys
assert len(sys.argv)==1
base=Path('/home/agentos/.local/share/agentos-discovery-lab')
env=dict(os.environ,DOCKER_HOST='unix://'+str(base/'run/docker.sock'),DOCKER_CONFIG=str(base/'config/client'),LD_LIBRARY_PATH=str(base/'tools/usr/lib64'))
def docker(*args):
    return subprocess.check_output([base/'tools/usr/bin/docker',*args],env=env,text=True).strip()
selected=docker('ps','--filter','label=com.docker.compose.project=agentos-p1-odoo','--filter','label=com.docker.compose.service=odoo','--format','{{.ID}}')
container,pid=docker('inspect','--format','{{.Id}} {{.State.Pid}}',selected).split()
assert pid.isdigit() and re.fullmatch('[0-9a-f]{64}',container)
p=Path('/proc')/pid
cgroup=(p/'cgroup').read_text().strip()
assert container in cgroup, 'container identity mismatch'
stat=(p/'stat').read_text().rsplit(')',1)[1].split()
print(json.dumps(dict(pid=int(pid),nspid=list(map(int,re.search(r'^NSpid:\s*(.*)$',(p/'status').read_text(),re.M)[1].split())),
 pid_namespace=(p/'ns/pid').stat().st_ino,process_start_time=int(stat[19]),executable=str((p/'exe').readlink()),cgroup=cgroup)))
