//! Fixed child processes only. No stderr, signed download URL or credential is returned to the webview.
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, String>;
pub fn root() -> Result<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or_else(|| "无法定位客户端目录".into())
}
pub fn storage() -> Result<PathBuf> {
    let path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|x| x.is_absolute())
        .ok_or("找不到本地应用目录")?;
    Ok(path.join("AgentOS-Studio").join("updates-v1"))
}
pub fn nonce() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "无法生成临时目录名")?;
    Ok(u128::from_le_bytes(bytes).to_string())
}
pub fn run(command: &mut Command, input: Vec<u8>, seconds: u64, hint: &str) -> Result<Vec<u8>> {
    capture(command, input, seconds, hint, &[0]).map(|(_, out)| out)
}
pub fn capture(
    command: &mut Command,
    input: Vec<u8>,
    seconds: u64,
    hint: &str,
    allowed: &[i32],
) -> Result<(i32, Vec<u8>)> {
    const LIMIT: usize = 2 * 1024 * 1024;
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| hint)?;
    let _guard = if command.get_args().any(|a| a == "run.mjs") {
        match trial_job(&child) {
            Ok(job) => Some(job),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    } else {
        None
    };
    let mut stdin = child.stdin.take().ok_or(hint)?;
    let mut stdout = child.stdout.take().ok_or(hint)?;
    let writer = thread::spawn(move || stdin.write_all(&input));
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = stdout.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            if bytes.len() <= LIMIT {
                bytes.extend_from_slice(&buf[..n]);
            }
        }
        (bytes.len() <= LIMIT).then_some(bytes)
    });
    let start = Instant::now();
    let exit = loop {
        let status = child.try_wait();
        if status.is_err() || start.elapsed() > Duration::from_secs(seconds) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("命令超时或中断。{hint}"));
        }
        if let Ok(Some(status)) = status {
            let code = status.code().ok_or(hint)?;
            if !allowed.contains(&code) {
                return Err(hint.into());
            }
            break code;
        }
        thread::sleep(Duration::from_millis(40));
    };
    while !writer.is_finished() || !reader.is_finished() {
        if start.elapsed() > Duration::from_secs(seconds) {
            return Err(hint.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    if !matches!(writer.join(), Ok(Ok(()))) {
        return Err(hint.into());
    }
    reader
        .join()
        .ok()
        .flatten()
        .map(|out| (exit, out))
        .ok_or_else(|| "工具输出异常或超过 2 MiB".into())
}

// The synthetic trial starts a temporary Gitea instance via Node. Scope its
// process tree to this call so timeout, early failure and Studio exit close it.
fn trial_job(child: &std::process::Child) -> Result<std::os::windows::io::OwnedHandle> {
    use std::{
        mem::size_of,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::null,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    let err = "无法隔离实验子进程，已停止启动";
    // SAFETY: no named or inheritable handles. The valid job handle has one
    // owner, the process handle is borrowed only until assignment completes.
    unsafe {
        let raw = CreateJobObjectW(null(), null());
        if raw.is_null() {
            return Err(err.into());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = Default::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err(err.into());
        }
        Ok(job)
    }
}
