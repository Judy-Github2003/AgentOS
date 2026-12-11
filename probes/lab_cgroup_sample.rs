//! Linux metadata sampler for the two named services in this P0 lab.
use std::env;
use std::ffi::c_long;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

const PROJECT: &str = "agentos-discovery-lab";
const SAMPLE_COUNT: usize = 600;
const INTERVAL: Duration = Duration::from_millis(250);

#[repr(C)]
struct Timespec {
    seconds: c_long,
    nanos: c_long,
}
unsafe extern "C" {
    fn clock_gettime(clock_id: i32, ts: *mut Timespec) -> i32;
}

fn monotonic_ns() -> io::Result<i64> {
    let mut ts = Timespec {
        seconds: 0,
        nanos: 0,
    };
    // CLOCK_MONOTONIC on the lab's x86-64 Fedora host. ts is a writable timespec.
    if unsafe { clock_gettime(1, &mut ts) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(ts.seconds * 1_000_000_000 + ts.nanos)
}

fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn start_ticks(pid: u32) -> io::Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    stat.rsplit_once(')')
        .and_then(|(_, tail)| tail.split_whitespace().nth(19))
        .and_then(|start| start.parse().ok())
        .ok_or_else(|| bad("missing process start time"))
}

struct Service {
    name: &'static str,
    pid: u32,
    start: u64,
    group: PathBuf,
}

impl Service {
    fn resolve(name: &'static str) -> io::Result<Self> {
        let home = env::var_os("HOME").ok_or_else(|| bad("HOME missing"))?;
        let lab = PathBuf::from(home).join(".local/share/agentos-discovery-lab");
        let out = Command::new(lab.join("tools/usr/bin/docker"))
            .args(["--host", &format!("unix://{}", lab.join("run/docker.sock").display()),
                   "inspect", "--format", r#"{{.Id}} {{.State.Pid}} {{.State.Status}} {{index .Config.Labels "com.docker.compose.project"}}"#,
                   &format!("{PROJECT}-{name}-1")]).output()?;
        if !out.status.success() {
            return Err(bad("could not inspect the lab service"));
        }
        let row = String::from_utf8(out.stdout).map_err(|_| bad("invalid response"))?;
        let fields: Vec<_> = row.split_whitespace().collect();
        if fields.len() != 4
            || fields[2] != "running"
            || fields[3] != PROJECT
            || fields[0].len() != 64
            || !fields[0].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(bad("unexpected service identity"));
        }
        let pid = fields[1].parse().map_err(|_| bad("invalid PID"))?;
        let membership = fs::read_to_string(format!("/proc/{pid}/cgroup"))?;
        let relative = membership
            .trim()
            .strip_prefix("0::/")
            .ok_or_else(|| bad("missing cgroup v2 path"))?;
        let group = PathBuf::from("/sys/fs/cgroup").join(relative);
        if group.file_name().and_then(|v| v.to_str())
            != Some(&format!("docker-{}.scope", fields[0]))
        {
            return Err(bad("container and Fedora cgroup differ"));
        }
        Ok(Self {
            name,
            pid,
            start: start_ticks(pid)?,
            group,
        })
    }

    fn sample(&self, output: &mut impl Write) -> io::Result<()> {
        if start_ticks(self.pid)? != self.start {
            return Err(bad("service restarted"));
        }
        let cpu = fs::read_to_string(self.group.join("cpu.stat"))?;
        let usec: u64 = cpu
            .lines()
            .find_map(|l| l.strip_prefix("usage_usec "))
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| bad("invalid cpu.stat"))?;
        let memory: u64 = fs::read_to_string(self.group.join("memory.current"))?
            .trim()
            .parse()
            .map_err(|_| bad("invalid memory.current"))?;
        writeln!(
            output,
            "{},{},{},{},{},{}",
            monotonic_ns()?,
            self.name,
            self.pid,
            self.start,
            usec,
            memory
        )
    }
}

fn main() -> io::Result<()> {
    let services = [Service::resolve("odoo")?, Service::resolve("db")?];
    let mut output = io::stdout().lock();
    writeln!(
        output,
        "timestamp_ns,service,pid,process_start_ticks,cpu_usage_us,memory_bytes"
    )?;
    for index in 0..SAMPLE_COUNT {
        for service in &services {
            service.sample(&mut output)?;
        }
        output.flush()?;
        if index + 1 < SAMPLE_COUNT {
            std::thread::sleep(INTERVAL);
        }
    }
    Ok(())
}
