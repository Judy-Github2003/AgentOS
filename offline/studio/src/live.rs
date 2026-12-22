//! AgentOS Live. The desktop runtime stays warm until the user exits it.
//! Only fixed control messages cross this pipe. No text, model keys or frames.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{Mutex, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;
struct Session {
    child: Child,
    rx: mpsc::Receiver<Value>,
    last: Value,
}
static OWNER: OnceLock<Mutex<Option<Session>>> = OnceLock::new();

fn command(mode: &str) -> Result<Command> {
    let root = crate::local_exec::root()?;
    let dir = root.join("live");
    let manifest = crate::release_bundle::Manifest::load(&root)?;
    for path in [
        "live/live_host.py",
        "live/python/python.exe",
        "live/freefall_win/agent.py",
        "live/freefall_win/ui/app.py",
    ] {
        manifest.verify_file(&root, path)?;
    }
    let mut cmd = Command::new(dir.join("python/python.exe"));
    cmd.current_dir(&dir)
        .args(["-I", "-B", "-X", "utf8"])
        .arg(dir.join("live_host.py"))
        .arg(mode)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(cmd)
}

impl Session {
    fn start(mode: &str) -> Result<Self> {
        let mut child = command(mode)?
            .spawn()
            .map_err(|_| "无法启动实时助手，请检查完整安装包")?;
        let stdout = child.stdout.take().ok_or("启动通道不可用")?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if let Some(val) = line
                    .strip_prefix("AOS ")
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                {
                    if tx.send(val).is_err() {
                        break;
                    }
                }
            }
        });
        let mut session = Self {
            child,
            rx,
            last: Value::Null,
        };
        if let Ok(msg) = session.rx.recv_timeout(Duration::from_secs(20)) {
            if msg["ready"] == true {
                session.last = msg;
                return Ok(session);
            }
            if msg["reason"] == "duplicate" {
                return Err("另一个 AgentOS 窗口已经打开了实时助手".into());
            }
        }
        session.close();
        Err("实时助手未就绪，请核对完整运行包".into())
    }
    fn send(&mut self, cmd: &str) -> Result<()> {
        writeln!(self.child.stdin.as_mut().ok_or("助手已关闭")?, "{cmd}")
            .map_err(|_| "助手已退出".into())
    }
    fn close(&mut self) {
        let _ = self.send("exit");
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(30))
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn request(action: &str) -> Result<Value> {
    if action == "check" {
        let mut s = Session::start("check")?;
        let answer = s.last.clone();
        s.close();
        return Ok(answer);
    }
    if !matches!(action, "status" | "panel" | "settings" | "stop" | "exit") {
        return Err("不支持的指令".into());
    }
    let mut current = OWNER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| "助手状态不可用")?;
    if let Some(s) = current.as_mut() {
        if s.child.try_wait().map_err(|_| "助手状态不可用")?.is_some() {
            *current = None
        }
    }
    if action == "exit" {
        if let Some(mut s) = current.take() {
            s.close()
        }
    } else if matches!(action, "panel" | "settings") && current.is_none() {
        *current = Some(Session::start(action)?);
        return Ok(current.as_ref().unwrap().last.clone());
    }
    if let Some(s) = current.as_mut() {
        if action != "status" {
            s.send(action)?
        }
        for v in s.rx.try_iter() {
            s.last = v
        }
        Ok(s.last.clone())
    } else {
        Ok(json!({"ready":false}))
    }
}

#[tauri::command]
pub async fn live_center(action: String) -> Result<Value> {
    if action == "check" {
        return Err("请使用命令行自检".into());
    }
    tauri::async_runtime::spawn_blocking(move || request(&action))
        .await
        .map_err(|_| "实时助手连接中断".to_string())?
}
