// cargo-progenitor 0.17.1 passes two optional nightly-only formatting settings.
// Use real stable rustfmt on the generated Rust source with default style.
use std::{env, process::Command};

fn main() {
    let formatter = env::var_os("AGENTOS_STABLE_RUSTFMT").expect("stable rustfmt path");
    let status = Command::new(formatter)
        .args(["--edition", "2024"])
        .status()
        .expect("invoke stable rustfmt");
    std::process::exit(status.code().unwrap_or(1));
}
