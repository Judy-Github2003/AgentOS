//! Standalone opt-in ELF loader fixture for x86_64 Fedora. The only socket peer
//! is its own loopback listener. No arguments, target selection or attachment.
use std::ffi::{c_char, c_int, c_void, CString};
use std::fs::{self, DirBuilder};
use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Barrier;
use std::time::Instant;

const THREADS: usize = 4;
const LOOPS: usize = 8;
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

#[no_mangle]
pub extern "C" fn agentos_owned_loader_cookie() -> u32 {
    0xa65050f1
}

#[no_mangle]
pub extern "C" fn agentos_owned_loader_count(slot: u32) {
    if let Some(count) = COUNTS.get(slot as usize) {
        count.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe extern "C" {
    fn owned_create(p: *const c_char) -> c_int;
    fn owned_reopen(p: *const c_char) -> c_int;
    fn owned_read(fd: c_int, p: *mut c_void, n: usize) -> isize;
    fn owned_write(fd: c_int, p: *const c_void, n: usize) -> isize;
    fn owned_socket() -> c_int;
    fn owned_connect_loopback(fd: c_int, port: u16) -> c_int;
    fn __errno_location() -> *mut c_int;
}

// Fedora glibc exposes the current thread's errno through this accessor.
unsafe fn owned_errno() -> c_int {
    unsafe { *__errno_location() }
}
unsafe fn owned_set_errno(value: c_int) {
    unsafe {
        *__errno_location() = value;
    }
}

fn checked_fd(fd: c_int) -> OwnedFd {
    assert!(fd >= 0, "{}", std::io::Error::last_os_error());
    // Newly opened descriptor is handed to this owner exactly once.
    unsafe { OwnedFd::from_raw_fd(fd) }
}

fn fixed_round(dir: &Path, worker: usize, iteration: usize) {
    let path = dir.join(format!("t{worker}-i{iteration}"));
    let name = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    let payload = [13u8, worker as u8, iteration as u8];
    let mut readback = [0u8; 3];
    let sentinel = 1000 + worker as i32;

    // All buffers, paths and file descriptors belong to this round, and live
    // through their synchronous C ABI calls.
    unsafe {
        owned_set_errno(sentinel);
        let file = checked_fd(owned_create(name.as_ptr()));
        assert_eq!(owned_errno(), sentinel);
        assert_eq!(
            owned_write(file.as_raw_fd(), payload.as_ptr().cast(), payload.len()),
            3
        );
        assert_eq!(owned_errno(), sentinel);
        drop(file);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        owned_set_errno(sentinel);
        let file = checked_fd(owned_reopen(name.as_ptr()));
        assert_eq!(owned_errno(), sentinel);
        assert_eq!(
            owned_read(
                file.as_raw_fd(),
                readback.as_mut_ptr().cast(),
                readback.len()
            ),
            3
        );
        assert_eq!(owned_errno(), sentinel);
        assert_eq!(readback, payload);
        drop(file);
        fs::remove_file(&path).unwrap();
        assert_eq!(owned_reopen(name.as_ptr()), -1);
        assert_eq!(owned_errno(), 2); // ENOENT on x86_64 Linux
        assert_eq!(
            owned_read(-1, readback.as_mut_ptr().cast(), readback.len()),
            -1
        );
        assert_eq!(owned_errno(), 9); // EBADF
        assert_eq!(owned_write(-1, payload.as_ptr().cast(), payload.len()), -1);
        assert_eq!(owned_errno(), 9);

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let socket = checked_fd(owned_socket());
        owned_set_errno(sentinel);
        assert_eq!(owned_connect_loopback(socket.as_raw_fd(), port), 0);
        assert_eq!(owned_errno(), sentinel);
        let (_accepted, peer) = listener.accept().unwrap();
        assert!(peer.ip().is_loopback());
        assert_eq!(owned_connect_loopback(-1, port), -1);
        assert_eq!(owned_errno(), 9);
    }
}

fn main() {
    assert_eq!(std::env::args_os().count(), 1);
    let dir = PathBuf::from(format!("/tmp/agentos-owned-abi-{}", std::process::id()));
    DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let barrier = Barrier::new(THREADS);
    let start = Instant::now();
    std::thread::scope(|scope| {
        for worker in 0..THREADS {
            let (dir, barrier) = (&dir, &barrier);
            scope.spawn(move || {
                barrier.wait();
                for iteration in 0..LOOPS {
                    fixed_round(dir, worker, iteration);
                }
            });
        }
    });
    let elapsed = start.elapsed().as_nanos();
    fs::remove_dir(dir).unwrap();
    let counts = COUNTS.each_ref().map(|n| n.load(Ordering::Relaxed));
    println!("{{\"workers\":{THREADS},\"rounds\":{},\"result\":\"ok\",\"counts\":{counts:?},\"elapsed_ns\":{elapsed}}}", THREADS * LOOPS);
}
