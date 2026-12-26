//! User-scoped SSH profiles. A profile selects a fixed set of MCP entry points.
mod ssh;
mod verify;
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
type Res<T> = Result<T, String>;
const INVALID: &str = "远程设备参数无效，请核对名称、主机、用户、端口和绝对路径。";
const IO: &str = "无法读写远程设备配置。请检查本机目录权限。";
const SERVICES: [&str; 4] = ["openapi", "calculator", "editor", "workspaces"];

// Both the shell inventory and MCP call must provide the same anonymous
// contract. Never persist arbitrary remote fields, instance IDs or task names.
fn valid_capacity(v: &V) -> bool {
    let (Some(capacity), Some(active), Some(available)) = (
        v["capacity"].as_u64(),
        v["active"].as_u64(),
        v["available"].as_u64(),
    ) else {
        return false;
    };
    if !(1..=u16::MAX as u64).contains(&capacity)
        || active > capacity
        || available != capacity - active
    {
        return false;
    }
    match v["version"].as_str() {
        Some("0.4.1") => v.as_object().is_some_and(|obj| obj.len() == 4),
        Some("0.4.2" | "0.4.6") => {
            let browser = &v["browser"];
            v.as_object().is_some_and(|obj| obj.len() == 5)
                && browser.as_object().is_some_and(|obj| obj.len() == 3)
                && browser["version"] == v["version"]
                && browser["installed"].is_boolean()
                && browser["configuredOrigins"]
                    .as_u64()
                    .is_some_and(|n| n <= u32::MAX as u64)
        }
        _ => false,
    }
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Node {
    #[serde(default)]
    id: String,
    name: String,
    host: String,
    user: String,
    port: u16,
    root: String,
}
#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    node: Node,
    last: Option<V>,
    credential: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    node: Option<Node>,
    id: Option<String>,
    password: Option<String>,
    #[serde(default)]
    remember: bool,
}
fn valid_id(s: &str) -> bool {
    s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn word(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && s != "."
        && s != ".."
}
impl Node {
    fn validate(&self) -> Res<()> {
        let host = &self.host;
        let valid_host = host.parse::<std::net::IpAddr>().is_ok()
            || (host.len() <= 253
                && host
                    .split('.')
                    .all(|l| word(l) && l.len() <= 63 && !l.ends_with('-') && !l.contains('_')));
        if !valid_id(&self.id)
            || !valid_host
            || self.port == 0
            || !word(&self.user)
            || self.user.len() > 64
            || self.name.trim().is_empty()
            || self.name.chars().count() > 64
            || self.name.chars().any(char::is_control)
            || self.root.len() > 320
            || !self.root.starts_with('/')
            || !self.root[1..].split('/').all(word)
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    fn binding(&self) -> String {
        format!(
            "AgentOS-LAN-1|{}|{}|{}|{}|{}",
            self.id, self.user, self.host, self.port, self.root
        )
    }
}
fn nonce() -> Res<String> {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).map_err(|_| IO)?;
    Ok(bytes.iter().map(|v| format!("{v:02x}")).collect())
}
fn directory() -> Res<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(IO)?;
    Ok(base.join("AgentOS-Studio").join("remote-v1"))
}
fn read(path: &Path) -> Res<Vec<Entry>> {
    let raw = match fs::read(path) {
        Ok(raw) if raw.len() <= 1024 * 1024 => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        _ => return Err(IO.into()),
    };
    let rows: Vec<Entry> =
        serde_json::from_slice(&raw).map_err(|_| "设备列表损坏，已停止写入。")?;
    for row in &rows {
        row.node.validate()?;
    }
    Ok(rows)
}
fn store(path: &Path, rows: &[Entry]) -> Res<()> {
    let data = serde_json::to_vec_pretty(rows).map_err(|_| IO)?;
    if data.len() > 1024 * 1024 {
        return Err("设备列表过大。".into());
    }
    let temp = path.with_extension(format!("{}.tmp", nonce()?));
    let mut file = File::create_new(&temp).map_err(|_| IO)?;
    let out = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file);
    if out.and_then(|_| fs::rename(&temp, path)).is_err() {
        let _ = fs::remove_file(&temp);
        return Err(IO.into());
    }
    Ok(())
}
fn update<T>(dir: &Path, change: impl FnOnce(&mut Vec<Entry>) -> Res<T>) -> Res<(Vec<Entry>, T)> {
    fs::create_dir_all(dir).map_err(|_| IO)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("devices.lock"))
        .map_err(|_| IO)?;
    lock.try_lock()
        .map_err(|_| "另一个控制台正在更新设备列表，请稍后重试。")?;
    let path = dir.join("devices.json");
    let mut rows = read(&path)?;
    let result = change(&mut rows)?;
    store(&path, &rows)?;
    Ok((rows, result))
}
fn index(rows: &[Entry], id: &str) -> Res<usize> {
    rows.iter()
        .position(|r| r.node.id == id)
        .ok_or("找不到此设备，请刷新列表。".into())
}
fn render(rows: &[Entry], result: Option<V>) -> Res<V> {
    let exe = std::env::current_exe().map_err(|_| IO)?;
    let mut nodes = Vec::new();
    for row in rows {
        let mut n = serde_json::to_value(&row.node).map_err(|_| IO)?;
        n["hasCredential"] = json!(row.credential.is_some());
        if let Some(last) = &row.last {
            n["last"] = last.clone();
        }
        for service in SERVICES {
            n["connections"][service] =
                json!({"command":exe,"args":["--remote-mcp",row.node.id,service]});
        }
        nodes.push(n);
    }
    let mut out = json!({"nodes":nodes});
    if let Some(result) = result {
        out["result"] = result;
    }
    Ok(out)
}
fn handle(dir: &Path, raw: V) -> Res<V> {
    let q: Request = serde_json::from_value(raw).map_err(|_| INVALID)?;
    let id = q.id.as_deref().unwrap_or_default();
    if !matches!(q.action.as_str(), "probe" | "verify") && (q.password.is_some() || q.remember) {
        return Err(INVALID.into());
    }
    if q.action != "save" && q.node.is_some() {
        return Err(INVALID.into());
    }
    match q.action.as_str() {
        "list" if id.is_empty() => render(&read(&dir.join("devices.json"))?, None),
        "save" if id.is_empty() => {
            let mut n = q.node.ok_or(INVALID)?;
            let creating = n.id.is_empty();
            if creating {
                n.id = nonce()?;
            }
            n.validate()?;
            let (rows, _) = update(dir, |rows| {
                if rows.iter().any(|r| {
                    r.node.id != n.id && r.node.name.to_lowercase() == n.name.to_lowercase()
                }) {
                    return Err("设备名称重复，请换个名称。".into());
                }
                if creating {
                    if rows.len() >= 64 {
                        return Err("已达到 64 台设备上限。".into());
                    }
                    rows.push(Entry {
                        node: n,
                        last: None,
                        credential: None,
                    })
                } else {
                    let i = index(rows, &n.id)?;
                    let old = &mut rows[i];
                    if old.node.binding() != n.binding() {
                        old.credential = None;
                        old.last = None;
                    }
                    old.node = n;
                }
                Ok(())
            })?;
            render(&rows, None)
        }
        "forget" | "remove" if valid_id(id) => {
            let (rows, _) = update(dir, |rows| {
                let i = index(rows, id)?;
                if q.action == "remove" {
                    rows.remove(i);
                } else {
                    rows[i].credential = None;
                }
                Ok(())
            })?;
            render(&rows, None)
        }
        "probe" | "verify" if valid_id(id) => {
            let rows = read(&dir.join("devices.json"))?;
            let entry = &rows[index(&rows, id)?];
            let credential = match q.password {
                Some(ref p)
                    if !p.is_empty() && p.len() <= 512 && !p.contains(['\n', '\r', '\0']) =>
                {
                    Some(ssh::seal(&entry.node, p)?)
                }
                None if !q.remember => entry.credential.clone(),
                _ => return Err(INVALID.into()),
            };
            let report = ssh::probe(&entry.node, credential.as_deref(), q.action == "verify");
            let (rows, _) = update(dir, |rows| {
                let i = index(rows, id)?;
                if rows[i].node != entry.node || rows[i].credential != entry.credential {
                    return Err("检查期间设备配置有变动，已丢弃旧结果。".into());
                }
                if q.remember && report["ssh"] == true {
                    rows[i].credential = credential;
                }
                rows[i].last = Some(report.clone());
                Ok(())
            })?;
            render(&rows, Some(report))
        }
        _ => Err(INVALID.into()),
    }
}
pub fn request(raw: V) -> Res<V> {
    handle(&directory()?, raw)
}
// Optional one-shot authentication for pipe-based harnesses. Consume exactly
// the first frame and let ssh inherit all following protocol bytes directly.
fn read_auth(input: impl std::io::Read) -> Res<String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Auth {
        password: String,
    }
    let mut bytes = Vec::new();
    for byte in input.take(4096).bytes() {
        let c = byte.map_err(|_| INVALID)?;
        if c == b'\n' {
            let a: Auth = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
            if a.password.is_empty()
                || a.password.len() > 512
                || a.password.contains(['\r', '\n', '\0'])
            {
                return Err(INVALID.into());
            }
            return Ok(a.password);
        }
        bytes.push(c);
    }
    Err(INVALID.into())
}
pub fn serve() -> i32 {
    let run = || -> Res<i32> {
        let args: Vec<_> = std::env::args().skip(2).collect();
        let (id, service, once) = match args.as_slice() {
            [id, service] => (id, service, false),
            [id, service, flag] if flag == "--auth-stdin" => (id, service, true),
            _ => return Err(INVALID.into()),
        };
        if !valid_id(id) || !SERVICES.contains(&service.as_str()) {
            return Err(INVALID.into());
        }
        let rows = read(&directory()?.join("devices.json"))?;
        let e = &rows[index(&rows, id)?];
        if once {
            use std::io::IsTerminal;
            use std::os::windows::io::AsHandle;
            let input = std::io::stdin();
            if input.is_terminal() {
                return Err("仅接受管道输入。".into());
            }
            let stream = File::from(
                input
                    .as_handle()
                    .try_clone_to_owned()
                    .map_err(|_| INVALID)?,
            );
            let key = ssh::seal(&e.node, &read_auth(stream)?)?;
            ssh::relay(&e.node, Some(&key), service)
        } else {
            ssh::relay(&e.node, e.credential.as_deref(), service)
        }
    };
    run().unwrap_or_else(|msg| {
        eprintln!("{msg}");
        1
    })
}
pub use ssh::askpass;

#[cfg(test)]
mod tests {
    use super::*;
    fn spec() -> V {
        json!({"name":"node","host":"fedora.local","user":"tester","port":22,"root":"/home/tester/app"})
    }
    #[test]
    fn single_frame_auth() {
        let mut pipe = &b"{\"password\":\"sample\"}\nsecond frame\n"[..];
        assert_eq!(read_auth(&mut pipe).unwrap(), "sample");
        assert_eq!(pipe, b"second frame\n");
        assert!(read_auth(&b"{\"method\":\"initialize\"}\n"[..]).is_err());
        assert!(read_auth(&b"{\"password\":\"x\"}"[..]).is_err());
    }
    #[test]
    fn reject_injection() {
        for (key, value) in [
            ("host", "-oProxyCommand=foo"),
            ("user", "a@b"),
            ("root", "/usr/../etc"),
            ("root", "/tmp/a;ls"),
            ("host", "a\nb"),
            ("root", "/tmp/$(cmd)"),
        ] {
            let mut v = spec();
            v["id"] = json!("a".repeat(24));
            v[key] = json!(value);
            assert!(
                serde_json::from_value::<Node>(v)
                    .unwrap()
                    .validate()
                    .is_err()
            )
        }
    }
    #[test]
    fn isolated_registry() {
        let tmp = std::env::temp_dir().join(nonce().unwrap());
        let add = |n| handle(&tmp, json!({"action":"save","node":n})).unwrap();
        let first = add(spec());
        let id = first["nodes"][0]["id"].clone();
        assert!(first["nodes"][0]["connections"]["editor"]["args"][0] == "--remote-mcp");
        assert_eq!(
            first["nodes"][0]["connections"]["workspaces"]["args"],
            json!(["--remote-mcp", id, "workspaces"])
        );
        assert!(handle(&tmp, json!({"action":"list","password":"dummy"})).is_err());
        let mut other = spec();
        other["name"] = json!("second");
        other["port"] = json!(2222);
        assert_eq!(add(other)["nodes"].as_array().unwrap().len(), 2);
        let n = read(&tmp.join("devices.json")).unwrap().remove(0).node;
        let blob = ssh::seal(&n, "never-in-response").unwrap();
        update(&tmp, |rows| {
            rows[0].credential = Some(blob);
            Ok(())
        })
        .unwrap();
        let public = handle(&tmp, json!({"action":"list"})).unwrap();
        assert!(public["nodes"][0]["hasCredential"] == true);
        assert!(
            !public.to_string().contains("never-in-response")
                && !public.to_string().contains("\"credential\"")
        );
        let mut edit = spec();
        edit["id"] = id.clone();
        edit["root"] = json!("/home/tester/new");
        assert!(add(edit)["nodes"][0]["hasCredential"] == false);
        let removed = handle(&tmp, json!({"action":"remove","id":id})).unwrap();
        assert_eq!(removed["nodes"].as_array().unwrap().len(), 1);
        fs::remove_dir_all(tmp).unwrap();
    }
}
