//! Windows desktop operations. Every UIA request runs in a fresh, time-bounded process.
//! Studio and agent-selected windows use distinct sessions.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
mod agent;
mod capture;
mod compare;
mod fast;
mod hud;
pub mod mcp;
mod native;
mod overlay;
#[allow(dead_code)]
#[path = "../../preview029/structure/src/bin/agentos-pad-settings.rs"]
mod pad_settings;
mod progress;
mod recipes;
mod resident;
type R<T> = Result<T, String>;
fn hash(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn key() -> R<String> {
    let mut r = [0; 16];
    getrandom::fill(&mut r).map_err(|_| "random")?;
    Ok(format!("{:032x}", u128::from_le_bytes(r)))
}
fn operation_path(op: &str) -> R<PathBuf> {
    Ok(shared()?.join(hash(op)))
}
fn shared() -> R<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("storage")?)
        .join("AgentOS-Studio")
        .join("desktop035");
    fs::create_dir_all(&p).map_err(|_| "storage")?;
    Ok(p)
}
fn dir() -> R<PathBuf> {
    if let Some(scope) = agent::SCOPE.get() {
        let p = agent::root()?.join(scope);
        fs::create_dir_all(&p).map_err(|_| "storage")?;
        return Ok(p);
    }
    shared()
}
#[derive(Serialize, Deserialize)]
struct Link {
    target: native::Target,
    nonce: String,
    write: bool,
}
impl Link {
    fn get() -> R<Self> {
        serde_json::from_slice(&fs::read(dir()?.join("window.json")).map_err(|_| "unbound")?)
            .map_err(|_| "unbound".into())
    }
    fn live(&self) -> bool {
        Self::get().is_ok_and(|l| l.nonce == self.nonce) && self.target.check().is_ok()
    }
    fn summary(&self) -> Value {
        json!({"bound":true,"app":self.target.app,"session":self.nonce,"allowActions":self.write,"id":self.target.hwnd})
    }
}
fn exclusive(name: &str) -> R<fs::File> {
    let root = if name == "actions.lock" {
        shared()?
    } else {
        dir()?
    };
    fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join(name))
        .map_err(|_| "busy".into())
}
fn detach(expected: Option<&str>) -> R<Value> {
    let _guard = exclusive("scope.lock")?;
    if let Ok(link) = Link::get() {
        if expected.is_some_and(|s| s != link.nonce) {
            return Err("session_changed".into());
        }
        fs::remove_file(dir()?.join("window.json")).map_err(|_| "storage")?;
    }
    Ok(json!({"bound":false,"status":"stopped"}))
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Step {
    #[serde(rename = "ref")]
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desired: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expect: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    session: String,
    operation: String,
    steps: Vec<Step>,
}
fn operation_ok(op: &str) -> bool {
    (8..=80).contains(&op.len())
        && op
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
fn plan_ok(p: &Plan) -> bool {
    operation_ok(&p.operation) && steps_ok(&p.steps)
}
fn steps_ok(steps: &[Step]) -> bool {
    (1..=8).contains(&steps.len())
        && steps.iter().all(|s| {
            s.id.len() == 64
                && s.id.bytes().all(|b| b.is_ascii_hexdigit())
                && match (&s.desired, &s.expect, &s.text) {
                    (Some(_), None, None) => true,
                    (None, None, Some(x)) => {
                        !x.trim().is_empty()
                            && x.chars().count() <= 256
                            && !x.chars().any(char::is_control)
                    }
                    (None, Some(x), None) => {
                        !x.trim().is_empty() && x.len() <= 180 && !x.chars().any(char::is_control)
                    }
                    _ => false,
                }
        })
}
fn valid(n: &native::Node, v: &native::View, s: &Step) -> R<()> {
    if !n.enabled {
        return Err("disabled".into());
    }
    match n.action {
        "fill" if s.text.is_some() => Ok(()),
        "toggle" | "expand" if n.state.is_some() && s.desired.is_some() => Ok(()),
        "select" if s.desired == Some(true) => Ok(()),
        "invoke" if s.expect.as_ref().is_some_and(|x| v.visible(x) == 0) => Ok(()),
        _ => Err("precondition".into()),
    }
}
fn confirmed(v: &native::View, s: &Step) -> bool {
    !v.truncated
        && match &s.expect {
            Some(x) => v.visible(x) == 1,
            None => v.find(&s.id).is_ok_and(|n| match s.text.as_deref() {
                Some(txt) => n.matches_text(txt),
                None => n.state == s.desired,
            }),
        }
}
fn run(link: &Link, p: Plan, reader: &native::Reader, external: bool) -> R<Value> {
    if !plan_ok(&p) || p.session != link.nonce {
        return Err("invalid_plan".into());
    }
    if external && !link.write {
        return Err("read_only".into());
    }
    let _run = exclusive("actions.lock")?;
    let path = operation_path(&p.operation)?;
    let digest = hash(&json!([p.session, p.steps]).to_string());
    if path.exists() {
        let old: Value = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(json!({}));
        if old["digest"] != digest {
            return Err("operation_conflict".into());
        }
        let mut reply = old
            .get("receipt")
            .cloned()
            .unwrap_or(json!({"status":"UNKNOWN","operation":p.operation}));
        reply["replayed"] = json!(true);
        return Ok(reply);
    }

    let initial = reader.read(link)?;
    let learnable = external && agent::active();
    let mut anchors = Vec::new();
    for step in &p.steps {
        let node = initial.find(&step.id)?;
        valid(node, &initial, step)?;
        if learnable {
            anchors.push(recipes::anchor(&node.selector, node.action, step));
        }
    }
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| "operation_conflict")?;
    f.write_all(json!({"digest":digest}).to_string().as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|_| "storage")?;
    drop(f);
    let mut watch = progress::Runner::new(link, &p)?;
    let mut rows = vec![];
    let mut status = "verified";
    let mut reason = String::new();
    for (i, s) in p.steps.iter().enumerate() {
        let before = (|| {
            watch.show(i + 1, "running", initial.find(&s.id)?.rect)?;
            loop {
                watch.checkpoint()?;
                let v = reader.read(link)?;
                let n = v.find(&s.id)?;
                valid(n, &v, s)?;
                if watch.checkpoint()? {
                    continue;
                }
                if confirmed(&v, s) {
                    return Ok(None);
                }
                return n.dispatch(s, link).map(Some);
            }
        })();
        let method = match before {
            Err(e) => {
                status = "stopped";
                reason = e;
                break;
            }
            Ok(None) => {
                rows.push(json!({"index":i,"outcome":"already_set","dispatched":false}));
                continue;
            }
            Ok(Some(method)) => method,
        };
        let mut started = Instant::now();
        if watch
            .show(i + 1, "checking", initial.find(&s.id)?.rect)
            .is_err()
        {
            status = "UNKNOWN";
            reason = "storage".into();
            break;
        }
        let mut ok = false;
        let mut last = None;
        let mut events = watch.events();
        loop {
            let stopped = match watch.checkpoint() {
                Ok(true) => {
                    started = Instant::now();
                    last = None;
                    false
                }
                Ok(false) => false,
                Err(_) => true,
            };
            let due = last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(180))
                || watch.events() != events;
            if due || stopped {
                events = watch.events();
                last = Some(Instant::now());
                ok = reader.read(link).is_ok_and(|v| confirmed(&v, s));
            }
            if stopped {
                reason = "interrupted".into();
                break;
            }
            if ok || started.elapsed() >= Duration::from_secs(3) {
                break;
            }
            thread::sleep(Duration::from_millis(24))
        }
        rows.push(
            json!({"index":i,"dispatched":true,"method":method,"outcome":if ok{"control_verified"}else{"UNKNOWN"}}),
        );
        if !ok {
            status = "UNKNOWN";
            if reason.is_empty() {
                reason = "unconfirmed".into()
            }
            break;
        }
        if !reason.is_empty() {
            status = "stopped";
            break;
        }
    }
    watch.finish(status, &reason);
    let result = json!({"status":status,"operation":p.operation,"steps":rows,"reason":reason,"events":watch.events(),"watching":watch.active(),"businessVerified":false,"replayed":false});
    let mut record = json!({"digest":digest,"receipt":result});
    if learnable && status == "verified" {
        record["template"] = recipes::template(&digest, anchors);
    }
    let saved = record.to_string();
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, saved).is_ok() {
        let _ = fs::rename(tmp, path);
    }
    Ok(result)
}
fn process(action: &str, args: &Value, external: bool) -> R<Value> {
    if external && agent::active() && agent::EXTRA.iter().any(|(op, _)| action == *op) {
        return agent::call(action, args);
    }
    if external
        && !matches!(
            action,
            "status"
                | "observe"
                | "guide"
                | "run"
                | "stop"
                | "preview"
                | "recipes"
                | "resolve"
                | "progress"
                | "pause"
                | "resume"
        )
    {
        return Err("not_allowed".into());
    }
    if !args.is_object() {
        return Err("invalid".into());
    }
    match action {
        "status" => {
            let mut v = Link::get()
                .ok()
                .filter(|l| !external || l.live())
                .map(|l| l.summary())
                .unwrap_or(json!({"bound":false}));
            if !external {
                v["studioPath"] = json!(std::env::current_exe().ok())
            }
            return Ok(v);
        }
        "progress" | "pause" | "resume" => return progress::control(action, args, external),
        "list" => return Ok(native::list()),
        "pad" => return native::pad_report(),
        "bind" => {
            let _guard = exclusive("scope.lock")?;
            let target = native::identify(args["id"].as_i64().ok_or("invalid")? as isize)
                .ok_or("window_changed")?;
            if args["key"] != hash(&json!(target).to_string()) {
                return Err("window_changed".into());
            }
            target.check()?;
            let link = Link {
                target,
                nonce: key()?,
                write: args["allowActions"] == true,
            };
            let dst = dir()?.join("window.json");
            let tmp = dir()?.join("scope.new");
            fs::write(&tmp, json!(link).to_string())
                .and_then(|_| fs::rename(tmp, dst))
                .map_err(|_| "storage")?;
            return Ok(link.summary());
        }
        "stop" => return detach(Some(args["session"].as_str().ok_or("invalid")?)),
        _ => (),
    }
    let link = Link::get()?;
    if args["session"] != link.nonce {
        return Err("session_changed".into());
    }
    link.target.check()?;
    if action == "recipes" {
        return recipes::list(&link);
    }
    if action == "forget" {
        return recipes::forget(&link, args);
    }
    if action == "compare" {
        return compare::compare(&link.target);
    }
    let reader = native::Reader::new()?;
    match action {
        "preview" | "resolve" | "save" => {
            let v = reader.read(&link)?;
            if !link.live() {
                return Err("session_changed".into());
            }
            recipes::handle(action, &link, args, &v, external)
        }
        "observe" => {
            let mut v = reader.read(&link)?;
            if v.nodes.is_empty() {
                thread::sleep(Duration::from_millis(270));
                v = reader.read(&link)?
            }
            if !link.live() {
                return Err("session_changed".into());
            }
            let mut out = link.summary();
            out["controls"] = Value::Array(v.nodes.iter().map(native::Node::row).collect());
            out["truncated"] = json!(v.truncated);
            out["visited"] = json!(v.visited);
            out["scan"] = json!(v.scan);
            Ok(out)
        }
        "guide" => {
            let id = args["ref"].as_str().ok_or("invalid")?;
            let v = reader.read(&link)?;
            let rect = v.find(id)?.rect;
            let mut last = Instant::now();
            let check = || {
                if last.elapsed() < Duration::from_millis(120) {
                    return false;
                }
                last = Instant::now();
                !link.live()
                    || !reader
                        .read(&link)
                        .is_ok_and(|v| v.find(id).is_ok_and(|n| n.rect == rect))
            };
            let callback = std::cell::RefCell::new(check);
            overlay::show(rect, link.target.hwnd, 3200, || callback.borrow_mut()())?;
            Ok(json!({"status":"shown","changed":false}))
        }
        "run" => run(
            &link,
            serde_json::from_value(args.clone()).map_err(|_| "invalid_plan")?,
            &reader,
            external,
        ),
        _ => Err("invalid".into()),
    }
}
pub fn window_worker() -> i32 {
    resident::worker()
}
pub fn worker() -> i32 {
    // UIA rectangles and overlay must refer to the same physical pixels.
    use windows_sys::Win32::UI::HiDpi::*;
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let req = serde_json::from_reader::<_, Value>(std::io::stdin().lock().take(65537))
        .unwrap_or(Value::Null);
    if let Some(id) = req["agentScope"].as_str() {
        if agent::begin(id.to_owned()).is_err() {
            return 2;
        }
    }
    let response = match process(
        req["action"].as_str().unwrap_or(""),
        &req["args"],
        req["mcp"] == true,
    ) {
        Ok(v) => json!({"ok":v}),
        Err(e) => json!({"error":e}),
    };
    println!("{response}");
    0
}
pub fn request(action: &str, args: Value, external: bool) -> R<Value> {
    if external && agent::active() {
        match action {
            "windows" | "status" | "stop" | "connect" => return process(action, &args, true),
            "window" if args["action"] == "tab" => return resident::call(&args),
            "window" => return agent::call("window", &args),
            "verify" | "watch" if args.get("titleContains").is_some() => {
                return agent::call(action, &args)
            }
            _ => (),
        }
    }
    // Polling progress is a local state read. It must not enumerate windows or start a process.
    if matches!(action, "progress" | "pause" | "resume") {
        return progress::control(action, &args, external);
    }
    let data = json!({"action":action,"args":args,"mcp":external,"agentScope":agent::SCOPE.get()})
        .to_string();
    if data.len() > 65536 {
        return Err("invalid".into());
    }
    let mut child = Command::new(std::env::current_exe().map_err(|_| "executable")?)
        .arg("--desktop-worker")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "spawn")?;
    let mut pipe = child.stdout.take().unwrap();
    let output = thread::spawn(move || {
        let mut data = vec![];
        let _ = (&mut pipe).take(2 * 1024 * 1024).read_to_end(&mut data);
        data
    });
    let _ = child.stdin.take().unwrap().write_all(data.as_bytes());
    let mut start = Instant::now();
    let mut check = Instant::now();
    let failed = loop {
        if action == "run" && check.elapsed() >= Duration::from_millis(400) {
            check = Instant::now();
            if progress::control("progress", &args, external).is_ok_and(|v| {
                v["active"] == true && v["operation"] == args["operation"] && v["stage"] == "paused"
            }) {
                start = Instant::now()
            }
        }
        match child.try_wait() {
            Ok(Some(s)) => break !s.success(),
            Ok(None) if start.elapsed().as_secs() < if action == "run" { 38 } else { 12 } => {
                use std::os::windows::io::AsRawHandle;
                unsafe {
                    windows_sys::Win32::System::Threading::WaitForSingleObject(
                        child.as_raw_handle(),
                        75,
                    );
                }
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break true;
            }
        }
    };
    let data = output.join().unwrap_or_default();
    let resp: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
    if failed || resp.is_null() {
        return Err(if matches!(action, "run" | "window") {
            "UNKNOWN"
        } else {
            "timeout"
        }
        .into());
    }
    resp.get("ok")
        .cloned()
        .ok_or_else(|| resp["error"].as_str().unwrap_or("failed").to_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plans_are_bounded_and_explicit() {
        let mut p = Plan {
            operation: "request_1".into(),
            session: "local".into(),
            steps: vec![Step {
                id: "a".repeat(64),
                desired: Some(true),
                expect: None,
                text: None,
            }],
        };
        assert!(plan_ok(&p));
        p.steps[0].expect = Some("button".into());
        assert!(!plan_ok(&p));
        p.steps[0].desired = None;
        assert!(plan_ok(&p));
        p.steps.resize(9, p.steps[0].clone());
        assert!(!plan_ok(&p));
    }
}
