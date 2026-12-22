//! The HUD, Studio and the stdio service share an operation-scoped pause channel.
//! No control labels, values, or window captions are written to this channel.
use super::*;
fn location(link: &Link) -> R<PathBuf> {
    Ok(dir()?.join(format!("state-{}.json", hash(&link.nonce))))
}
fn gate(link: &Link, op: &str) -> R<PathBuf> {
    Ok(dir()?.join(format!("pause-{}", hash(&format!("{}:{op}", link.nonce)))))
}
fn persist(p: &std::path::Path, v: &str) -> R<()> {
    let temp = p.with_extension(key()?);
    fs::write(&temp, v)
        .and_then(|_| fs::rename(&temp, p))
        .map_err(|_| "storage".into())
}
fn state(link: &Link) -> Value {
    let empty =
        json!({"stage":"idle","index":0,"total":0,"active":false,"operation":"","reason":""});
    let Some(mut v) = location(link)
        .ok()
        .and_then(|p| fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
        return empty;
    };
    if v["active"] == true && exclusive("actions.lock").is_ok() {
        v["stage"] = json!("UNKNOWN");
        v["active"] = json!(false);
        v["reason"] = json!("worker_ended");
    }
    v
}
pub fn control(action: &str, args: &Value, external: bool) -> R<Value> {
    let link = Link::get()?;
    if args["session"] != link.nonce {
        return Err("session_changed".into());
    }
    let v = state(&link);
    if action == "progress" {
        return Ok(v);
    }
    if external && !link.write {
        return Err("read_only".into());
    }
    let op = args["operation"].as_str().ok_or("invalid")?;
    if v["operation"] != op || v["active"] != true {
        return Err("not_running".into());
    }
    signal(&link, op, action == "pause", external)?;
    Ok(json!({"requested":true}))
}
fn signal(link: &Link, op: &str, pause: bool, external: bool) -> R<()> {
    let _guard = exclusive("signal.lock")?;
    let p = gate(link, op)?;
    let current = fs::read_to_string(&p).unwrap_or_default();
    if external && current == "user" {
        return Err("user_paused".into());
    }
    if pause {
        persist(&p, if external { "mcp" } else { "user" })
    } else {
        match fs::remove_file(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err("storage".into()),
        }
    }
}
pub struct Runner<'a> {
    link: &'a Link,
    op: &'a str,
    watch: native::Watch,
    panel: hud::Hud,
    total: usize,
    position: usize,
    stage: String,
    rect: Option<[i32; 4]>,
    gate: PathBuf,
}
impl<'a> Runner<'a> {
    pub fn new(link: &'a Link, p: &'a Plan) -> R<Self> {
        let total = p.steps.len();
        Ok(Self {
            link,
            op: &p.operation,
            watch: native::Watch::new(&link.target),
            panel: hud::Hud::new(link.target.hwnd, total),
            total,
            position: 0,
            stage: String::new(),
            rect: None,
            gate: gate(link, &p.operation)?,
        })
    }
    pub fn events(&self) -> usize {
        self.watch.events()
    }
    pub fn active(&self) -> bool {
        self.watch.active()
    }
    fn record(&mut self, stage: &str, active: bool, reason: &str) -> R<()> {
        let v = json!({"active":active,"operation":self.op,"index":self.position,"total":self.total,"stage":stage,"reason":reason});
        persist(&location(self.link)?, &v.to_string())?;
        self.stage = stage.to_owned();
        if active {
            self.panel.update(self.position, stage, self.rect)
        }
        Ok(())
    }
    pub fn show(&mut self, index: usize, stage: &str, rect: [i32; 4]) -> R<()> {
        self.position = index;
        self.rect = Some(rect);
        self.record(stage, true, "")
    }
    pub fn finish(&mut self, status: &str, reason: &str) {
        let _ = self.record(status, false, reason);
        let _ = fs::remove_file(&self.gate);
    }
    // Returns true when a pause ended. The caller must then acquire a fresh UIA element.
    pub fn checkpoint(&mut self) -> R<bool> {
        let previous = self.stage.clone();
        let mut paused = false;
        loop {
            match self.panel.poll() {
                Some(hud::Command::Stop) => return Err("interrupted".into()),
                Some(hud::Command::Pause) => signal(self.link, self.op, true, false)?,
                Some(hud::Command::Resume) => signal(self.link, self.op, false, false)?,
                None => {}
            }
            if !self.link.live() || self.watch.poll(&self.link.target, &self.panel) {
                return Err("interrupted".into());
            }
            if !self.gate.try_exists().map_err(|_| "storage")? {
                if paused {
                    self.record(&previous, true, "")?;
                }
                return Ok(paused);
            }
            if !paused {
                self.record("paused", true, "")?;
                paused = true;
            }
            thread::sleep(Duration::from_millis(35));
        }
    }
}
