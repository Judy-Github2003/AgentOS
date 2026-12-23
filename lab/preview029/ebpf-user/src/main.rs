//! Windows user-mode toy filter. No command-line input, files, network, helpers, kernel or JIT.
use rbpf::{
    ebpf::{EXIT, JNE_IMM, LD_B_REG, MOV64_IMM},
    EbpfVmRaw,
};

// Five original eBPF instructions. Only the synthetic byte in slot zero can be read.
// In pseudocode: return input[0] == 42 ? 1 : 0.
#[rustfmt::skip]
const PROGRAM:[u8;40] = [
    LD_B_REG,  0x12, 0, 0,  0, 0, 0, 0, // r2 = input[0]
    MOV64_IMM, 0x00, 0, 0,  0, 0, 0, 0, // r0 = 0
    JNE_IMM,   0x02, 1, 0, 42, 0, 0, 0, // skip next if r2 != 42
    MOV64_IMM, 0x00, 0, 0,  1, 0, 0, 0, // r0 = 1
    EXIT,      0x00, 0, 0,  0, 0, 0, 0,
];

fn classify(value: u8) -> u64 {
    let mut one_byte = [value];
    let vm = EbpfVmRaw::new(Some(&PROGRAM)).expect("invalid toy filter");
    let accepted = vm
        .execute_program(&mut one_byte)
        .expect("interpreter error");
    assert_eq!(one_byte, [value]);
    accepted
}

fn main() {
    let cases = [(41u8, 0u64), (42, 1), (43, 0), (0, 0), (255, 0), (42, 1)];
    let mut observations = vec![];
    for (byte, expected) in cases {
        let actual = classify(byte);
        assert_eq!(actual, expected);
        observations.push(format!(
            r#"{{"input":{byte},"expected":{expected},"actual":{actual}}}"#
        ));
    }
    println!(
        r#"{{"engine":"rbpf 0.4.3 EbpfVmRaw::execute_program","os":"{}","arch":"{}","scope":"fixed synthetic data only","input_bytes_per_case":1,"jit":false,"kernel":false,"microsoft_ebpf_for_windows":false,"live_system_events":false,"other_processes":false,"cases":[{}],"passed":true}}"#,
        std::env::consts::OS,
        std::env::consts::ARCH,
        observations.join(",")
    );
}
#[test]
fn exact_match() {
    assert_eq!(classify(42), 1);
}
#[test]
fn neighbors() {
    assert_eq!(classify(41), 0);
    assert_eq!(classify(43), 0);
}
#[test]
fn edges() {
    assert_eq!(classify(0), 0);
    assert_eq!(classify(255), 0);
}
#[test]
fn fresh_vm() {
    assert_eq!([classify(42), classify(0), classify(42)], [1, 0, 1]);
}
