#![forbid(unsafe_code)]
mod discovery;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, stdin};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let intent = std::env::args().nth(1).ok_or("requires an intent")?;
    let mut buf = vec![];
    stdin().take(16_777_217).read_to_end(&mut buf)?;
    if buf.len() > 16_777_216 {
        return Err("spec too large".into());
    }
    let spec: Value = serde_json::from_slice(&buf)?;
    let mut result = discovery::discover(&spec, &intent)?;
    result["specSha256"] = Value::String(
        Sha256::digest(&buf)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    );
    result["intent"] = Value::String(intent);
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
