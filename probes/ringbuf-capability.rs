//! One transient ring-buffer map on the P0 x86-64 Linux host. No programs or attachments.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("This check uses the x86-64 Linux syscall ABI.");

use std::ffi::c_long;
use std::io;
use std::os::fd::{FromRawFd, OwnedFd};

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
}

// Linux x86-64 UAPI, bpf(2) and the map-creation prefix of union bpf_attr.
const SYS_BPF: c_long = 321;
const BPF_MAP_CREATE: c_long = 0;
const BPF_MAP_TYPE_RINGBUF: u32 = 27;

#[repr(C)]
struct MapCreate {
    map_type: u32,
    key_size: u32,
    value_size: u32,
    max_entries: u32,
    map_flags: u32,
}

fn main() -> io::Result<()> {
    let attributes = MapCreate {
        map_type: BPF_MAP_TYPE_RINGBUF,
        key_size: 0,
        value_size: 0,
        max_entries: 65_536,
        map_flags: 0,
    };
    // The kernel only reads this initialized fixed-size structure during the call.
    let fd = unsafe {
        syscall(
            SYS_BPF,
            BPF_MAP_CREATE,
            &attributes as *const MapCreate,
            size_of::<MapCreate>(),
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }

    // BPF_MAP_CREATE returned a new descriptor owned solely by this process.
    drop(unsafe { OwnedFd::from_raw_fd(fd as i32) });
    println!("ringbuf_bytes=65536 created=true released=true");
    Ok(())
}
