//! Linux x86-64 self-test against the installed libbpf.so.1 ABI. No attachment.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("This fixture is validated on x86-64 Linux.");

use std::ffi::{c_char, c_int, c_void};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::ptr::{self, NonNull};

const MARKER: [u8; 4] = *b"P0OK";
const BPF_MAP_TYPE_RINGBUF: u32 = 27;
const BPF_PROG_TYPE_SOCKET_FILTER: u32 = 1;
const BPF_FUNC_RINGBUF_OUTPUT: i32 = 130;

#[repr(C)]
#[derive(Clone, Copy)]
struct Insn {
    opcode: u8,
    registers: u8,
    offset: i16,
    immediate: i32,
}

impl Insn {
    const fn new(opcode: u8, dst: u8, src: u8, offset: i16, immediate: i32) -> Self {
        Self {
            opcode,
            registers: (src << 4) | dst,
            offset,
            immediate,
        }
    }
}

// Exact layout of libbpf v1.7's struct bpf_test_run_opts.
#[repr(C)]
#[derive(Default)]
struct TestRun {
    size: usize,
    data_in: *const u8,
    data_out: *mut u8,
    data_size_in: u32,
    data_size_out: u32,
    ctx_in: *const c_void,
    ctx_out: *mut c_void,
    ctx_size_in: u32,
    ctx_size_out: u32,
    retval: u32,
    repeat: c_int,
    duration: u32,
    flags: u32,
    cpu: u32,
    batch_size: u32,
}

#[link(name = "libbpf.so.1", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn bpf_map_create(
        kind: u32,
        name: *const c_char,
        key_size: u32,
        value_size: u32,
        max_entries: u32,
        options: *const c_void,
    ) -> c_int;
    fn bpf_prog_load(
        kind: u32,
        name: *const c_char,
        license: *const c_char,
        insns: *const Insn,
        count: usize,
        options: *const c_void,
    ) -> c_int;
    fn bpf_prog_test_run_opts(fd: c_int, options: *mut TestRun) -> c_int;
    fn ring_buffer__new(
        fd: c_int,
        callback: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> c_int,
        context: *mut c_void,
        options: *const c_void,
    ) -> *mut c_void;
    fn ring_buffer__consume(ring: *mut c_void) -> c_int;
    fn ring_buffer__free(ring: *mut c_void);
}

struct Ring(NonNull<c_void>);
impl Drop for Ring {
    fn drop(&mut self) {
        // Only ring_buffer__new's owning handle is wrapped here.
        unsafe { ring_buffer__free(self.0.as_ptr()) };
    }
}

fn own_fd(raw: c_int, stage: &str) -> io::Result<OwnedFd> {
    if raw < 0 {
        return Err(io::Error::other(format!(
            "{stage}: {}",
            io::Error::from_raw_os_error(-raw)
        )));
    }
    // Both C functions return a new, uniquely owned descriptor on success.
    Ok(unsafe { OwnedFd::from_raw_fd(raw) })
}

unsafe extern "C" fn take_marker(context: *mut c_void, sample: *mut c_void, size: usize) -> c_int {
    if sample.is_null() || context.is_null() || size != MARKER.len() {
        return -22;
    }
    // libbpf calls synchronously during consume. The sample spans size bytes and
    // the caller's four-byte output array remains alive until the ring is dropped.
    unsafe { ptr::copy_nonoverlapping(sample.cast::<u8>(), context.cast::<u8>(), size) };
    0
}

fn run() -> io::Result<()> {
    if std::env::args_os().len() != 1 {
        return Err(io::Error::other("This fixture takes no arguments"));
    }
    let map = own_fd(
        unsafe {
            bpf_map_create(
                BPF_MAP_TYPE_RINGBUF,
                c"p0_self_ring".as_ptr(),
                0,
                0,
                4096,
                ptr::null(),
            )
        },
        "BPF_MAP_CREATE",
    )?;
    // Fixed program: place P0OK on its own stack, submit it to this map, return
    // the helper result. It does not read packet contents or look up a target.
    let fixed = [
        Insn::new(0x62, 10, 0, -4, i32::from_le_bytes(MARKER)), // *(u32 *)(r10 - 4) = P0OK
        Insn::new(0x18, 1, 1, 0, map.as_raw_fd()),              // r1 = this anonymous map
        Insn::new(0, 0, 0, 0, 0),                               // second half of LD_IMM64
        Insn::new(0xbf, 2, 10, 0, 0),                           // r2 = r10
        Insn::new(0x07, 2, 0, 0, -4),                           // r2 points to marker
        Insn::new(0xb7, 3, 0, 0, 4),                            // r3 = size
        Insn::new(0xb7, 4, 0, 0, 0),                            // r4 = default flags
        Insn::new(0x85, 0, 0, 0, BPF_FUNC_RINGBUF_OUTPUT),
        Insn::new(0x95, 0, 0, 0, 0), // exit
    ];
    let prog = own_fd(
        unsafe {
            bpf_prog_load(
                BPF_PROG_TYPE_SOCKET_FILTER,
                c"p0_self_emit".as_ptr(),
                c"MIT".as_ptr(),
                fixed.as_ptr(),
                fixed.len(),
                ptr::null(),
            )
        },
        "BPF_PROG_LOAD",
    )?;

    let mut received = [0u8; 4];
    let raw_ring = unsafe {
        ring_buffer__new(
            map.as_raw_fd(),
            take_marker,
            received.as_mut_ptr().cast(),
            ptr::null(),
        )
    };
    let ring = Ring(NonNull::new(raw_ring).ok_or_else(io::Error::last_os_error)?);
    if unsafe { ring_buffer__consume(ring.0.as_ptr()) } != 0 {
        return Err(io::Error::other("New ring should be empty"));
    }
    // Synthetic packet required by this program type. TEST_RUN stays in the
    // kernel's test harness, without opening a socket or selecting a device.
    let frame = [0u8; 64];
    let mut trial = TestRun {
        size: size_of::<TestRun>(),
        data_in: frame.as_ptr(),
        data_size_in: frame.len() as u32,
        repeat: 1,
        ..TestRun::default()
    };
    let rc = unsafe { bpf_prog_test_run_opts(prog.as_raw_fd(), &mut trial) };
    if rc < 0 {
        return Err(io::Error::other(format!(
            "BPF_PROG_TEST_RUN: {}",
            io::Error::from_raw_os_error(-rc)
        )));
    }
    if trial.retval != 0 {
        return Err(io::Error::other("ringbuf_output returned failure"));
    }
    let consumed = unsafe { ring_buffer__consume(ring.0.as_ptr()) };
    let remaining = unsafe { ring_buffer__consume(ring.0.as_ptr()) };
    if consumed != 1 || received != MARKER || remaining != 0 {
        return Err(io::Error::other(
            "Did not receive exactly one matching marker",
        ));
    }
    drop(ring);
    drop(prog);
    drop(map);
    let status = std::fs::read_to_string("/proc/self/status")?;
    let field = |key: &str| -> io::Result<&str> {
        status
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|value| value.split_whitespace().next())
            .ok_or_else(|| io::Error::other("Missing process status field"))
    };
    println!(
        r#"{{"input_bytes":64,"map_bytes":4096,"test_runs":1,"records_before":0,"records_read":1,"marker":"P0OK","remaining":0,"attached":false,"uid":{},"cap_eff":"{}","no_new_privs":{}}}"#,
        field("Uid:")?,
        field("CapEff:")?,
        field("NoNewPrivs:")?,
    );
    Ok(())
}

fn main() -> io::Result<()> {
    run()
}
