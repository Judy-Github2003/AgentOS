//! Cooperative test subject. Only this process changes its synthetic 4 KiB page.
use std::ffi::{c_int, c_ulong};
use std::io::{self, BufRead, Write};

unsafe extern "C" {
    fn getppid() -> c_int;
    fn prctl(option: c_int, ...) -> c_int;
}

#[repr(align(4096))]
struct Page([u8; 4096]);
const MARKER: &[u8] = b"AGENTOS_FIXED_CE_7QZ19";
const INITIAL: u32 = 0x45671283;
const FINAL: u32 = 0x19274586;

fn main() -> io::Result<()> {
    if std::env::args_os().len() != 1 {
        return Err(io::Error::other("no arguments accepted"));
    }
    // Yama's process-local opt-in is limited to the known parent test session and its descendants.
    // This creates no access to unrelated processes and changes no system settings.
    let parent = unsafe { getppid() };
    if parent <= 1
        || unsafe {
            prctl(
                0x59616d61,
                parent as c_ulong,
                0 as c_ulong,
                0 as c_ulong,
                0 as c_ulong,
            )
        } != 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut page = Box::new(Page([0; 4096]));
    let base = page.0.as_ptr() as usize;
    page.0[64..64 + MARKER.len()].copy_from_slice(MARKER);
    page.0[128..132].copy_from_slice(&INITIAL.to_ne_bytes());
    page.0[132..136].copy_from_slice(&0x11882277u32.to_ne_bytes());
    page.0[192..192 + size_of::<usize>()].copy_from_slice(&(base + 128).to_ne_bytes());
    std::hint::black_box(&page);
    println!("{base:x}");
    io::stdout().flush()?;
    for line in io::stdin().lock().lines() {
        match line?.as_str() {
            "advance" => {
                page.0[128..132].copy_from_slice(&FINAL.to_ne_bytes());
                std::hint::black_box(&page);
                println!("advanced");
                io::stdout().flush()?;
            }
            "finish" => break,
            _ => return Err(io::Error::other("invalid fixture transition")),
        }
    }
    Ok(())
}
