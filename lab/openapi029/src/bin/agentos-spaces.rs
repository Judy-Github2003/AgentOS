//! Stdio only. Each client owns its child streams. A per-installation admission lock
//! serializes observations and reservations, not desktop operations.
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env,
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
const VERSION: &str = "0.4.6";
const CAPACITY: usize = 4;
const MAX_FRAME: u64 = 13 * 1024 * 1024;
const UNK: &str = "UNKNOWN: Check the workspace and read back state before any further write.";
const INVALID: &str = "INVALID_ARGUMENTS";
const NOT_OWNED: &str = "WORKSPACE_NOT_FOUND";
const IO_ERR: &str = "NODE_UNAVAILABLE";
type R<T> = Result<T, &'static str>;

fn success(v: V) -> V {
    json!({"isError":false,"content":[{"type":"text","text":v.to_string()}],"structuredContent":v})
}
fn failed(reason: &str) -> V {
    json!({"isError":true,"content":[{"type":"text","text":reason}]})
}
fn schema() -> V {
    let wid = json!({"type":"string","description":"Opaque active ID returned by this connection's workspace.open."});
    let rid = json!({"type":"string","pattern":"^[a-zA-Z0-9._:-]{1,96}$","description":"Unique per connection. Same ID and same payload returns the recorded result. Never retry an UNKNOWN write."});
    let tool = |name: &str, description: &str, props: V, read: bool| {
        let keys: Vec<_> = props.as_object().unwrap().keys().collect();
        json!({"name":name,"description":description,"annotations":{"readOnlyHint":read,"openWorldHint":name=="workspace.call"},
 "inputSchema":{"type":"object","additionalProperties":false,"properties":props,"required":keys}})
    };
    json!({"tools":[
    tool("workspace.status","Node capacity snapshot for managed workspaces only. No peer details.",json!({}),true),
    tool("workspace.list","List live workspaces owned by this connection.",json!({}),true),
    tool("workspace.open","Reserve one slot and start a private application, fresh browser or offline OpenAPI parser. Returns tools, workspace_id and instance_id. Unsaved content is temporary.",json!({"request_id":rid,"profile":{"type":"string","enum":["editor","calculator","openapi","browser"]}}),false),
    tool("workspace.tools","Read the exact tool contracts for an active workspace.",json!({"workspace_id":wid}),true),
    tool("workspace.call","Call one advertised tool. Copy the instance_id constant into desktop arguments. Inspect state after changes. Observe browser controls before interacting. This can change real remote data, confirm the intended effect and read back.",json!({"workspace_id":wid,"request_id":rid,"tool":{"type":"string"},"arguments":{"type":"object"}}),false),
    tool("workspace.close","Stop one owned child, discard temporary documents, verify cleanup and release the slot.",json!({"workspace_id":wid}),false)
    ]})
}
fn lockfile(path: &Path) -> R<File> {
    let mut o = OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path).map_err(|_| IO_ERR)
}
fn admission(root: &Path, reserve: bool) -> R<(usize, Option<File>)> {
    let logs = root.join("logs");
    let gate = lockfile(&logs.join("spaces.gate"))?;
    gate.lock().map_err(|_| IO_ERR)?;
    let mut active = 0;
    for n in 0..CAPACITY {
        let f = lockfile(&logs.join(format!("spaces.{n}.lock")))?;
        match f.try_lock() {
            Ok(()) if reserve => return Ok((active, Some(f))),
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => active += 1,
            Err(_) => return Err(IO_ERR),
        }
    }
    if reserve {
        Err("CAPACITY_FULL")
    } else {
        Ok((active, None))
    }
}
fn browser_state(root: &Path) -> V {
    let count = Command::new(root.join("browser-mcp.sh"))
        .arg("--check")
        .current_dir(root)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success() && o.stdout.len() < 10)
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|n| *n <= 128);
    json!({"version":VERSION,"installed":count.is_some(),"configuredOrigins":count.unwrap_or(0)})
}
fn status(root: &Path) -> R<V> {
    let n = admission(root, false)?.0;
    Ok(
        json!({"version":VERSION,"capacity":CAPACITY,"active":n,"available":CAPACITY-n,"browser":browser_state(root)}),
    )
}
fn nonce() -> R<String> {
    let mut b = [0u8; 16];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|_| IO_ERR)?;
    Ok(format!("ws-{:032x}", u128::from_ne_bytes(b)))
}
fn frame(rd: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    if rd.take(MAX_FRAME).read_until(b'\n', &mut buf)? == 0 {
        return Ok(None);
    }
    if buf.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(buf))
}
fn write_frame(w: &mut impl Write, v: &V) -> io::Result<()> {
    serde_json::to_writer(&mut *w, v)?;
    w.write_all(b"\n")?;
    w.flush()
}
struct Space {
    root: PathBuf,
    id: String,
    profile: String,
    instance: V,
    tools: V,
    child: Child,
    tx: Option<SyncSender<V>>,
    rx: Receiver<V>,
    seq: u64,
    broken: bool,
    _slot: File,
    closed: bool,
}
impl Space {
    fn launch(root: &Path, profile: &str) -> R<Self> {
        let mut cmd = match profile {
            "openapi" => Command::new(root.join("bin/agentos-openapi-mcp")),
            "browser" => {
                let state = browser_state(root);
                if state["installed"] != true {
                    return Err("BROWSER_UNAVAILABLE");
                }
                if state["configuredOrigins"] == 0 {
                    return Err("BROWSER_NO_ORIGINS");
                }
                Command::new(root.join("browser-mcp.sh"))
            }
            "editor" | "calculator" => {
                let mut c = Command::new(root.join("desktop-mcp.sh"));
                c.arg(profile);
                c
            }
            _ => return Err(INVALID),
        };
        let slot = admission(root, true)?.1.ok_or(IO_ERR)?;
        let id = nonce()?;
        let mut child = cmd
            .current_dir(root)
            .env("AGENTOS_WORKSPACE_ID", &id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "LAUNCH_FAILED")?;
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (tx, requests) = mpsc::sync_channel(2);
        let (responses, rx) = mpsc::sync_channel(4);
        thread::spawn(move || {
            while let Ok(request) = requests.recv() {
                if write_frame(&mut input, &request).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            while let Ok(Some(data)) = frame(&mut output) {
                let Ok(v) = serde_json::from_slice::<V>(&data) else {
                    break;
                };
                if responses.send(v).is_err() {
                    break;
                }
            }
        });
        let mut s = Self {
            root: root.to_owned(),
            id,
            profile: profile.into(),
            instance: V::Null,
            tools: V::Null,
            child,
            tx: Some(tx),
            rx,
            seq: 0,
            broken: false,
            _slot: slot,
            closed: false,
        };
        s.initialize()?;
        Ok(s)
    }
    fn send(&self, v: V) -> R<()> {
        self.tx.as_ref().ok_or(UNK)?.try_send(v).map_err(|_| UNK)
    }
    fn rpc(&mut self, method: &str, params: V) -> R<V> {
        if self.broken {
            return Err(UNK);
        }
        self.broken = true;
        self.seq += 1;
        self.send(json!({"jsonrpc":"2.0","method":method,"id":self.seq,"params":params}))?;
        let deadline = Instant::now() + Duration::from_secs(42);
        for _ in 0..64 {
            let v = self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| UNK)?;
            if v["jsonrpc"] != "2.0" {
                return Err(UNK);
            }
            if v.get("id").is_none()
                && v["method"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("notifications/"))
            {
                continue;
            }
            if v["id"] != self.seq || !v["result"].is_object() || v.get("error").is_some() {
                return Err(UNK);
            }
            self.broken = false;
            return Ok(v["result"].clone());
        }
        Err(UNK)
    }
    fn initialize(&mut self) -> R<()> {
        let init=self.rpc("initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"agentos-spaces","version":VERSION}}))?;
        let desktop = self.profile != "openapi";
        let browser = self.profile == "browser";
        let name = if browser {
            "agentos-browser"
        } else if desktop {
            "agentos-fedora-desktop"
        } else {
            "agentos-openapi-mcp"
        };
        if init["protocolVersion"] != "2025-06-18"
            || init["serverInfo"]["name"] != name
            || init["serverInfo"]["version"] != if browser { VERSION } else { "0.4.0" }
        {
            return Err("ENDPOINT_MISMATCH");
        }
        self.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let list = self.rpc("tools/list", json!({}))?;
        let tools = list["tools"].as_array().ok_or("BAD_TOOL_CONTRACT")?;
        let expected: &[&str] = match self.profile.as_str() {
            "editor" => &[
                "system.info",
                "window.list",
                "element.tree",
                "element.inspect",
                "element.invoke",
                "element.set_value",
            ],
            "calculator" => &[
                "system.info",
                "window.list",
                "element.tree",
                "element.inspect",
                "element.invoke",
            ],
            "browser" => &[
                "browser.open",
                "browser.observe",
                "browser.fill",
                "browser.select",
                "browser.invoke",
                "browser.learn",
                "browser.resolve",
            ],
            _ => &["discover_openapi", "describe_operation"],
        };
        if tools.len() != expected.len()
            || !expected
                .iter()
                .all(|n| tools.iter().any(|t| t["name"] == *n))
        {
            return Err("BAD_TOOL_CONTRACT");
        }
        if desktop {
            let path = "/inputSchema/properties/instance_id/const";
            let ins = tools[0]
                .pointer(path)
                .and_then(V::as_str)
                .filter(|s| !s.is_empty())
                .ok_or("BAD_INSTANCE")?;
            if !tools
                .iter()
                .all(|t| t.pointer(path).and_then(V::as_str) == Some(ins))
            {
                return Err("BAD_INSTANCE");
            }
            if browser && !ins.starts_with("web-") {
                return Err("BAD_INSTANCE");
            }
            self.instance = json!(ins);
        }
        self.tools = list["tools"].clone();
        Ok(())
    }
    fn info(&self) -> V {
        json!({"workspace_id":self.id,"instance_id":self.instance,"profile":self.profile,"state":if self.broken{"UNKNOWN"}else{"ready"}})
    }
    fn invoke(&mut self, tool: &str, args: &V) -> R<V> {
        if !args.is_object()
            || !self
                .tools
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == tool)
        {
            return Err("TOOL_NOT_AVAILABLE");
        }
        if !self.instance.is_null() && args["instance_id"] != self.instance {
            return Err("INSTANCE_MISMATCH");
        }
        let v = self.rpc("tools/call", json!({"name":tool,"arguments":args}))?;
        if v["isError"] == true {
            return Ok(v);
        }
        let d = &v["structuredContent"];
        if !d.is_object()
            || (!self.instance.is_null() && d["instance_id"] != self.instance)
            || (self.instance.is_null() && d["executionAllowed"] != false)
        {
            self.broken = true;
            return Err(UNK);
        }
        Ok(v)
    }
    fn receipt(&self) -> bool {
        if self.profile == "openapi" {
            return true;
        }
        let Ok(mut f) = File::open(self.root.join("logs/lan-sessions.jsonl")) else {
            return false;
        };
        let Ok(m) = f.metadata() else { return false };
        if f.seek(SeekFrom::Start(m.len().saturating_sub(131072)))
            .is_err()
        {
            return false;
        }
        let mut tail = String::new();
        if f.take(262144).read_to_string(&mut tail).is_err() {
            return false;
        }
        let matching: Vec<_> = tail
            .lines()
            .filter_map(|l| serde_json::from_str::<V>(l).ok())
            .filter(|r| r["workspace_id"] == self.id)
            .collect();
        let [r] = matching.as_slice() else {
            return false;
        };
        r["id"] == self.instance
            && r["state"] == "stopped"
            && r["profile"] == self.profile
            && r["supervisorExited"] == true
            && r["removed"] == true
    }
    fn stop(&mut self) -> bool {
        if self.closed {
            return false;
        }
        self.closed = true;
        self.tx.take();
        let start = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.success() && self.receipt(),
                Ok(None) if start.elapsed() < Duration::from_secs(15) => {
                    thread::sleep(Duration::from_millis(35))
                }
                _ => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    return false;
                }
            }
        }
    }
}
impl Drop for Space {
    fn drop(&mut self) {
        if !self.closed {
            self.stop();
        }
    }
}

#[derive(Default)]
struct Cache {
    records: BTreeMap<String, ([u8; 32], Option<V>)>,
    bytes: usize,
}
impl Cache {
    fn run(&mut self, op: &str, args: &V, execute: impl FnOnce() -> R<V>) -> R<V> {
        let id = field(args, "request_id")?;
        if id.len() > 96
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
        {
            return Err(INVALID);
        }
        let fingerprint: [u8; 32] =
            Sha256::digest(serde_json::to_vec(&(op, args)).map_err(|_| INVALID)?).into();
        if let Some((prev, result)) = self.records.get(id) {
            if prev != &fingerprint {
                return Err("REQUEST_CONFLICT");
            }
            return result.clone().ok_or("RECEIPT_UNAVAILABLE: do not replay");
        }
        if self.records.len() >= 4096 {
            return Err("REQUEST_LIMIT: close existing workspaces and reconnect");
        }
        let response = execute().unwrap_or_else(failed);
        let size = response.to_string().len();
        // Retain the fingerprint even if payload retention is full. Never repeat a write on cache eviction.
        let retained = if self.bytes + size <= 32 * 1024 * 1024 {
            self.bytes += size;
            Some(response.clone())
        } else {
            None
        };
        self.records.insert(id.into(), (fingerprint, retained));
        Ok(response)
    }
}
fn field<'a>(v: &'a V, k: &str) -> R<&'a str> {
    v[k].as_str().filter(|s| !s.is_empty()).ok_or(INVALID)
}
fn exact(a: &V, keys: &[&str]) -> R<()> {
    if a.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}
struct Client {
    root: PathBuf,
    live: BTreeMap<String, Space>,
    cache: Cache,
    ready: bool,
}
impl Client {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            live: BTreeMap::new(),
            cache: Cache::default(),
            ready: false,
        }
    }
    fn dispatch(&mut self, op: &str, a: &V) -> R<V> {
        let spaces = &mut self.live;
        match op {
            "workspace.status" => {
                exact(a, &[])?;
                Ok(success(status(&self.root)?))
            }
            "workspace.list" => {
                exact(a, &[])?;
                Ok(success(
                    json!({"workspaces":spaces.values().map(Space::info).collect::<Vec<_>>()}),
                ))
            }
            "workspace.open" => {
                exact(a, &["profile", "request_id"])?;
                let result = self.cache.run(op, a, || {
                    let s = Space::launch(&self.root, field(a, "profile")?)?;
                    let mut data = s.info();
                    data["tools"] = s.tools.clone();
                    spaces.insert(s.id.clone(), s);
                    Ok(success(data))
                })?;
                if let Some(wid) = result["structuredContent"]["workspace_id"].as_str() {
                    if !spaces.contains_key(wid) {
                        return Err("WORKSPACE_CLOSED");
                    }
                }
                Ok(result)
            }
            "workspace.tools" => {
                exact(a, &["workspace_id"])?;
                let s = spaces.get(field(a, "workspace_id")?).ok_or(NOT_OWNED)?;
                Ok(success(json!({"tools":s.tools})))
            }
            "workspace.call" => {
                exact(a, &["workspace_id", "request_id", "tool", "arguments"])?;
                self.cache.run(op, a, || {
                    let s = spaces.get_mut(field(a, "workspace_id")?).ok_or(NOT_OWNED)?;
                    s.invoke(field(a, "tool")?, &a["arguments"])
                })
            }
            "workspace.close" => {
                exact(a, &["workspace_id"])?;
                let mut s = spaces.remove(field(a, "workspace_id")?).ok_or(NOT_OWNED)?;
                let ok = s.stop();
                Ok(success(
                    json!({"workspace_id":s.id,"closed":true,"cleanup":if ok{"verified"}else{"unknown"}}),
                ))
            }
            _ => Err("TOOL_NOT_AVAILABLE"),
        }
    }
    fn answer(&mut self, v: &V) -> Option<V> {
        let id = v.get("id")?;
        let error = |code: i32, msg: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}});
        if v["jsonrpc"] != "2.0" || !(id.is_string() || id.is_i64() || id.is_u64()) {
            return Some(error(-32600, "Invalid request"));
        }
        let p = &v["params"];
        let result = match v["method"].as_str() {
            Some("initialize") if !self.ready => {
                self.ready = true;
                let protocol = match p["protocolVersion"].as_str() {
                    Some(s @ ("2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05")) => s,
                    _ => "2025-06-18",
                };
                json!({"protocolVersion":protocol,"capabilities":{"tools":{"listChanged":false}},
 "serverInfo":{"name":"agentos-spaces","version":VERSION},
 "instructions":"Use workspace.status and open. Only this connection can operate its own workspaces. Each client stream is serial. Use independent connections for concurrency. Unique request_id per operation, scoped to this connection. Never repeat uncertain writes. Close to discard temporary documents."})
            }
            Some("ping") => json!({}),
            Some("tools/list") if self.ready => schema(),
            Some("tools/call") if self.ready => {
                let Some(name) = p["name"].as_str() else {
                    return Some(error(-32602, "Expected tool name"));
                };
                self.dispatch(name, p.get("arguments").unwrap_or(&json!({})))
                    .unwrap_or_else(failed)
            }
            _ => return Some(error(-32601, "Method unavailable")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}
fn main() -> io::Result<()> {
    let exe = env::current_exe()?;
    let root = exe
        .parent()
        .and_then(Path::parent)
        .ok_or(io::ErrorKind::InvalidInput)?
        .to_owned();
    if env::args().len() == 2 && env::args().nth(1).as_deref() == Some("--status") {
        println!("{}", status(&root).map_err(io::Error::other)?);
        return Ok(());
    }
    if env::args().len() != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut client = Client::new(root);
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while let Some(bytes) = frame(&mut input)? {
        let answer = match serde_json::from_slice::<V>(&bytes) {
            Ok(req) => client.answer(&req),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}}),
            ),
        };
        if let Some(v) = answer {
            write_frame(&mut output, &v)?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contract() {
        let mut c = Client::new(PathBuf::new());
        assert!(
            c.answer(&json!({"jsonrpc":"2.0","method":"tools/list","id":1}))
                .unwrap()
                .get("error")
                .is_some()
        );
        assert!(
            c.answer(
                &json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"workspace.open"}})
            )
            .is_none()
        );
        assert_eq!(schema()["tools"].as_array().unwrap().len(), 6);
        assert_eq!(
            c.dispatch(
                "workspace.open",
                &json!({"profile":"other","request_id":"A"})
            )
            .unwrap()["isError"],
            true
        );
        assert_eq!(
            c.dispatch("workspace.close", &json!({"workspace_id":"peer"})),
            Err(NOT_OWNED)
        );
        assert_eq!(
            c.dispatch("workspace.tools", &json!({"workspace_id":"peer","cmd":"x"})),
            Err(INVALID)
        );
    }
    #[test]
    fn uncertain_write_is_never_replayed() {
        let mut cache = Cache::default();
        let args = json!({"request_id":"edit.1","arguments":{"value":"hello"}});
        let first = cache.run("call", &args, || Err(UNK)).unwrap();
        assert_eq!(first, failed(UNK));
        assert_eq!(cache.run("call", &args, || panic!()).unwrap(), first);
        assert_eq!(
            cache.run("open", &args, || panic!()),
            Err("REQUEST_CONFLICT")
        );
        assert_eq!(
            cache.run("call", &json!({"request_id":"edit.1"}), || panic!()),
            Err("REQUEST_CONFLICT")
        );
        cache.bytes = 32 * 1024 * 1024;
        let overflow = json!({"request_id":"big"});
        cache.run("call", &overflow, || Ok(json!({}))).unwrap();
        assert!(cache.run("call", &overflow, || panic!()).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn four_leases() {
        use std::fs;
        let base = env::temp_dir().join(nonce().unwrap());
        fs::create_dir(&base).unwrap();
        fs::create_dir(base.join("logs")).unwrap();
        let mut leases = Vec::new();
        for n in 0..4 {
            assert_eq!(status(&base).unwrap()["active"], n);
            leases.push(admission(&base, true).unwrap().1.unwrap());
        }
        assert_eq!(admission(&base, true).unwrap_err(), "CAPACITY_FULL");
        leases.pop();
        assert_eq!(status(&base).unwrap()["available"], 1);
        drop(leases);
        assert_eq!(status(&base).unwrap()["active"], 0);
        fs::remove_dir_all(base).unwrap();
    }
}
