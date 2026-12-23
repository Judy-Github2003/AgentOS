//! Fixed, unprivileged Linux fixture. All observations originate in this process.
use std::fs::{self, DirBuilder, OpenOptions};
use std::hint::black_box;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static CALLS: AtomicU32 = AtomicU32::new(0);
const FILE_BYTES: &[u8] = b"agentos-p0-fixture\n";
const REQUEST: &[u8; 4] = b"PING";
const RESPONSE: &[u8; 4] = b"PONG";

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn agentos_probe_target(value: u32) -> u32 {
    CALLS.fetch_add(1, Ordering::Relaxed);
    value.wrapping_mul(3).wrapping_add(1)
}

#[link(name = "c")]
unsafe extern "C" {
    fn getpid() -> i32;
    #[cfg(agentos_pause_for_parent)]
    fn raise(signal: i32) -> i32;
}

struct Trace {
    start: Instant,
    sequence: u32,
}

impl Trace {
    fn record(&mut self, event: &str, value: u64) {
        self.sequence += 1;
        println!(
            "{{\"source\":\"fixture.self\",\"pid\":{},\"seq\":{},\"elapsed_ns\":{},\"event\":\"{}\",\"value\":{}}}",
            process::id(), self.sequence, self.start.elapsed().as_nanos(), event, value
        );
    }
}

fn verify(condition: bool, message: &'static str) -> io::Result<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

fn file_round_trip(path: &Path, trace: &mut Trace) -> io::Result<()> {
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(FILE_BYTES)?;
    }
    trace.record("file.write_complete", FILE_BYTES.len() as u64);
    let contents = fs::read(path)?;
    verify(contents == FILE_BYTES, "file readback mismatch")?;
    trace.record("file.reopen_verified", contents.len() as u64);
    Ok(())
}

fn tcp_round_trip(trace: &mut Trace) -> io::Result<()> {
    let timeout = Duration::from_secs(2);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut client = TcpStream::connect_timeout(&listener.local_addr()?, timeout)?;
    let (mut server, peer) = listener.accept()?;
    verify(peer == client.local_addr()?, "connection did not originate from fixture client")?;
    for socket in [&server, &client] {
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
    }
    trace.record("tcp.own_connection", 1);
    let mut bytes = [0; 4];
    client.write_all(REQUEST)?;
    server.read_exact(&mut bytes)?;
    verify(&bytes == REQUEST, "loopback request mismatch")?;
    trace.record("tcp.server_received", bytes.len() as u64);
    server.write_all(RESPONSE)?;
    client.read_exact(&mut bytes)?;
    verify(&bytes == RESPONSE, "loopback response mismatch")?;
    trace.record("tcp.client_verified", bytes.len() as u64);
    Ok(())
}

struct FixtureState {
    label: &'static str,
    value: u32,
}

fn check_local_state(trace: &mut Trace) -> io::Result<()> {
    let mut state = Box::new(FixtureState { label: "P0-OWNED-MARKER", value: 0 });
    let original = std::ptr::from_ref(state.as_ref());
    for (input, expected) in [(2, 7), (4, 13), (7, 22)] {
        trace.record("target.caller_input", u64::from(input));
        state.value = agentos_probe_target(black_box(input));
        verify(state.value == expected, "function return mismatch")?;
        trace.record("target.caller_verified_return", u64::from(state.value));
    }
    verify(CALLS.load(Ordering::Relaxed) == 3, "function call count mismatch")?;
    verify(
        state.label == "P0-OWNED-MARKER"
            && state.value == 22
            && std::ptr::eq(original, state.as_ref()),
        "owned structure changed unexpectedly",
    )?;
    trace.record("state.owned_verified", u64::from(state.value));
    trace.record("target.count_verified", u64::from(CALLS.load(Ordering::Relaxed)));
    // POSIX getpid takes no arguments, has no preconditions, and returns this process's ID.
    let libc_pid = unsafe { getpid() };
    verify(libc_pid > 0 && libc_pid as u32 == process::id(), "libc PID mismatch")?;
    trace.record("libc.getpid_verified", libc_pid as u64);
    Ok(())
}

fn main() -> io::Result<()> {
    verify(std::env::args_os().len() == 1, "this fixture accepts no arguments")?;
    #[cfg(agentos_pause_for_parent)]
    {
        // Linux x86_64 SIGSTOP. A supervising parent resumes this exact, mapped image.
        let result = unsafe { raise(19) };
        verify(result == 0, "failed to pause this fixture")?;
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let dir = Path::new("/tmp").join(format!("agentos-self-fixture-{}-{stamp}", process::id()));
    DirBuilder::new().mode(0o700).create(&dir)?;
    let path = dir.join("payload");
    let mut trace = Trace { start: Instant::now(), sequence: 0 };
    let result = file_round_trip(&path, &mut trace)
        .and_then(|()| tcp_round_trip(&mut trace))
        .and_then(|()| check_local_state(&mut trace));
    let file_cleanup = match fs::remove_file(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    };
    let dir_cleanup = fs::remove_dir(&dir);
    result?;
    file_cleanup?;
    dir_cleanup?;
    trace.record("fixture.cleanup_verified", 1);
    Ok(())
}
