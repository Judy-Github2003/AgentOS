//! Only the opt-in fixture calls this private ABI. No libc hooks or attachment API.
#[cfg(feature = "count")]
unsafe extern "C" {
    fn p1_owned_ld_ack(slot: u64);
}
#[unsafe(no_mangle)]
pub extern "C" fn p1_fixture_marker(slot: u64) {
    #[cfg(feature = "count")]
    unsafe {
        p1_owned_ld_ack(slot)
    };
    std::hint::black_box(slot);
}
