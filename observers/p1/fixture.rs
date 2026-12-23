//! Owned, single-threaded loopback client. No runtime target, path or PID argument.
use std::{
    fs::File,
    io::{self, BufRead, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::Instant,
};
#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, ts: *mut Timespec) -> i32;
    fn p1_fixture_marker(slot: u64);
}
fn mono() -> u64 {
    let mut ts = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(1, &mut ts) }, 0);
    ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
}
#[unsafe(no_mangle)]
pub extern "C" fn p1_owned_ld_ack(slot: u64) {
    println!("LD {slot} {}", mono());
}
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn p1_owned_step(slot: u64) -> u64 {
    let _file = File::open("/dev/null").unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let _socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    assert!(listener.accept().unwrap().1.ip().is_loopback());
    unsafe { p1_fixture_marker(slot) };
    std::hint::black_box(slot + 7)
}
fn main() {
    assert_eq!(std::env::args_os().count(), 1);
    println!("READY {}", std::process::id());
    io::stdout().flush().unwrap();
    let mut expected = 1;
    for line in io::stdin().lock().lines() {
        let slot: u64 = line.unwrap().parse().unwrap();
        assert_eq!(slot, expected);
        let begin = mono();
        let elapsed = Instant::now();
        let value = p1_owned_step(slot);
        println!(
            "DONE {slot} {begin} {} {} {value}",
            mono(),
            elapsed.elapsed().as_nanos()
        );
        io::stdout().flush().unwrap();
        expected += 1;
    }
}
