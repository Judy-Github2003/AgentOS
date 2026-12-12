use super::message;
use serde::{Deserialize, Serialize};
use std::{
    env,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const MAX_LOG: usize = 64 * 1024;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CommandLog {
    action: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub stdout: String,
    pub stderr: String,
    pub output_truncated: bool,
}

impl CommandLog {
    pub fn checked_output(&self) -> Result<String, String> {
        if self.exit_code == Some(0) && !self.timed_out {
            return Ok(format!("{}\n{}", self.stdout, self.stderr)
                .trim()
                .to_owned());
        }
        if self.timed_out {
            return Err(format!("{} 超出时限。", self.action));
        }
        let detail = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        Err(format!(
            "{} 退出码 {:?}：{}",
            self.action,
            self.exit_code,
            detail.chars().take(1600).collect::<String>()
        ))
    }
}

pub(super) fn system_tool(name: &str) -> Result<PathBuf, String> {
    env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("System32").join(name))
        .ok_or("缺少 Windows 系统目录".into())
}

pub(super) fn logged(
    command: Command,
    action: &str,
    timeout: Duration,
    logs: &mut Vec<CommandLog>,
) -> Result<String, String> {
    let log = execute(command, action, timeout, None)?;
    let result = log.checked_output();
    logs.push(log);
    result
}

pub(super) fn execute(
    mut command: Command,
    action: &str,
    timeout: Duration,
    input: Option<&'static [u8]>,
) -> Result<CommandLog, String> {
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(message)?;
    if let Some(input) = input {
        let mut writer = child.stdin.take().ok_or("命令输入不可用。")?;
        thread::spawn(move || {
            let _ = writer.write_all(input);
        });
    }
    let out = drain(child.stdout.take().ok_or("命令输出不可用。")?);
    let err = drain(child.stderr.take().ok_or("命令错误输出不可用。")?);
    let started = Instant::now();
    let (exit_code, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (status.code(), false),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break (None, true);
            }
            Ok(None) => thread::sleep(Duration::from_millis(30)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(message(error));
            }
        }
    };
    let (stdout, sc) = out
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|_| (Vec::new(), true));
    let (stderr, se) = err
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|_| (Vec::new(), true));
    Ok(CommandLog {
        action: action.into(),
        exit_code,
        timed_out,
        stdout: safe_log(&stdout),
        stderr: safe_log(&stderr),
        output_truncated: sc || se,
    })
}

fn drain(mut input: impl Read + Send + 'static) -> mpsc::Receiver<(Vec<u8>, bool)> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut kept = Vec::new();
        let mut truncated = false;
        let mut buffer = [0; 4096];
        loop {
            let Ok(size) = input.read(&mut buffer) else {
                break;
            };
            if size == 0 {
                break;
            }
            let room = MAX_LOG.saturating_sub(kept.len());
            truncated |= size > room;
            kept.extend_from_slice(&buffer[..size.min(room)]);
        }
        let _ = sender.send((kept, truncated));
    });
    receiver
}

fn decode_process_output(mut bytes: &[u8]) -> String {
    let mut out = String::new();
    loop {
        if bytes.is_empty() {
            return out;
        }
        let utf16 = bytes.starts_with(&[0xff, 0xfe])
            || bytes
                .iter()
                .take(12)
                .skip(1)
                .step_by(2)
                .filter(|&&b| b == 0)
                .count()
                >= 3;
        if !utf16 {
            out.push_str(&String::from_utf8_lossy(bytes));
            return out;
        }
        let end = bytes
            .chunks_exact(2)
            .position(|chunk| chunk == [b'\n', 0])
            .map_or(bytes.len(), |index| (index + 1) * 2);
        let units = bytes[..end]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect::<Vec<_>>();
        out.push_str(String::from_utf16_lossy(&units).trim_start_matches('\u{feff}'));
        bytes = &bytes[end..];
    }
}

fn safe_log(bytes: &[u8]) -> String {
    let output = decode_process_output(bytes);
    output
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|line| {
            let lower = line.to_ascii_lowercase();
            if lower.contains("authorization:")
                || lower.contains("password=")
                || lower.contains("cookie:")
                || lower.contains("token=")
                || (line.contains("://") && line.contains('@'))
            {
                "[redacted credential-bearing line]"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_wsl_host_and_guest_output_preserves_both_encodings() {
        let mut raw = "wsl: 本地代理提示。\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        raw.extend_from_slice("Operation aborted by the user.\n".as_bytes());
        assert_eq!(
            safe_log(&raw),
            "wsl: 本地代理提示。\nOperation aborted by the user."
        );
    }
}
