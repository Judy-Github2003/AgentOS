//! Keep one process for named tabs. A blocked COM call can still be terminated.
//! Never replay a request when a reply is lost.
use super::*;
use std::io::{BufRead, BufReader};
use std::sync::{mpsc, Mutex};
static RUNNER: Mutex<Option<Runner>> = Mutex::new(None);

struct Runner {
    process: std::process::Child,
    replies: mpsc::Receiver<Value>,
}
impl Drop for Runner {
    fn drop(&mut self) {
        drop(self.process.stdin.take());
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
impl Runner {
    fn new() -> R<Self> {
        let mut process = Command::new(std::env::current_exe().map_err(|_| "executable")?)
            .arg("--desktop-window-worker")
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "spawn")?;
        let (tx, replies) = mpsc::sync_channel(1);
        let output = process.stdout.take().ok_or("pipe")?;
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if line.len() > 65536 {
                    break;
                }
                let Ok(json) = serde_json::from_str(&line) else {
                    break;
                };
                if tx.send(json).is_err() {
                    break;
                }
            }
        });
        Ok(Self { process, replies })
    }
}
pub(super) fn finish() {
    if let Ok(mut r) = RUNNER.lock() {
        r.take();
    }
}
pub(super) fn call(args: &Value) -> R<Value> {
    let mut guard = RUNNER.try_lock().map_err(|_| "busy")?;
    if guard
        .as_mut()
        .is_some_and(|r| !matches!(r.process.try_wait(), Ok(None)))
    {
        guard.take();
    }
    if guard.is_none() {
        *guard = Some(Runner::new()?);
    }
    let req = json!({"scope":agent::SCOPE.get(),"args":args}).to_string() + "\n";
    if req.len() > 65536 {
        return Err("invalid".into());
    }
    let r = guard.as_mut().ok_or("worker")?;
    let ok = r
        .process
        .stdin
        .as_mut()
        .ok_or("pipe")?
        .write_all(req.as_bytes())
        .is_ok();
    let response = if ok {
        r.replies.recv_timeout(Duration::from_secs(9)).ok()
    } else {
        None
    };
    if let Some(resp) = response {
        if let Some(v) = resp.get("ok") {
            return Ok(v.clone());
        }
        if let Some(e) = resp["error"].as_str() {
            return Err(e.to_owned());
        }
    }
    guard.take();
    Ok(
        json!({"status":"UNKNOWN","operation":args["operation"],"reason":"worker_unavailable","businessVerified":false}),
    )
}
pub(super) fn worker() -> i32 {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows_sys::Win32::UI::HiDpi::*;
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return 2;
        }
    }
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    loop {
        let mut line = Vec::new();
        match input.by_ref().take(65537).read_until(b'\n', &mut line) {
            Ok(0) => return 0,
            Ok(1..=65536) => (),
            _ => return 2,
        }
        let Ok(req) = serde_json::from_slice::<Value>(&line) else {
            return 2;
        };
        let Some(scope) = req["scope"].as_str() else {
            return 2;
        };
        if !agent::active() && agent::begin(scope.into()).is_err() {
            return 2;
        }
        if agent::SCOPE.get().map(String::as_str) != Some(scope) {
            return 2;
        }
        let reply = match agent::call("window", &req["args"]) {
            Ok(x) => json!({"ok":x}),
            Err(e) => json!({"error":e}),
        };
        if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
            return 1;
        }
    }
}
