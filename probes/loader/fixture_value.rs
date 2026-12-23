//! A fixture-owned C ABI. The test builds two copies with distinct library names.
#[unsafe(no_mangle)]
pub extern "C" fn agentos_lab_loader_value(input: u32) -> u32 {
    input.wrapping_mul(3).wrapping_add(1)
}
