//! Serve pinned, loopback-only MCP tools from OpenAPI or a reviewed observation.
mod contract;
mod engine;
mod evidence;
mod observed;
#[path = "../../../offline/studio/src/discovery_parser.rs"]
mod parser;
mod promote;
mod transport;
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
};
type R<T> = Result<T, String>;
fn hash(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn strval(v: &V) -> R<&str> {
    v.as_str().ok_or("string required".into())
}
fn array(v: &V) -> R<&Vec<V>> {
    v.as_array().ok_or("array required".into())
}
fn bytes(p: &Path) -> R<Vec<u8>> {
    let mut b = Vec::new();
    fs::File::open(p)
        .and_then(|f| f.take(8388609).read_to_end(&mut b))
        .map_err(|_| "file unavailable")?;
    if b.len() > 8388608 {
        return Err("file too big".into());
    }
    Ok(b)
}
fn read(p: &Path) -> R<V> {
    serde_json::from_slice(&bytes(p)?).map_err(|_| "invalid JSON".into())
}
fn go() -> R<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let opt = |k: &str| args.windows(2).find(|p| p[0] == k).map(|p| p[1].as_str());
    let arg = |k: &str| opt(k).ok_or_else(|| format!("missing {k}"));
    let cmd = args.first().map(String::as_str).unwrap_or("");
    if matches!(cmd, "promote" | "reconcile") {
        let v = if cmd == "promote" {
            promote::build(
                &bytes(Path::new(arg("--trace")?))?,
                &read(Path::new(arg("--select")?))?,
            )?
        } else {
            let b = bytes(Path::new(arg("--events")?))?;
            let s = std::str::from_utf8(&b).map_err(|_| "event stream must be UTF-8")?;
            let events = s
                .trim_start_matches('\u{feff}')
                .lines()
                .filter(|s| !s.trim().is_empty())
                .map(|l| serde_json::from_str::<V>(l).map_err(|_| "invalid event JSON".to_owned()))
                .collect::<R<Vec<_>>>()?;
            let mut v =
                json!({"schema":"agentos.evidence.v1","events":events,"streamSha256":hash(&b)});
            v["review"] = evidence::summarize(&v)?;
            v
        };
        let data = serde_json::to_vec_pretty(&v).unwrap();
        if data.len() > 8388608 {
            return Err("output over 8 MiB".into());
        }
        fs::File::create_new(arg("--out")?)
            .and_then(|mut f| f.write_all(&data))
            .map_err(|_| "use a new output file")?;
        println!(
            "{}",
            json!({"sha256":hash(&data),"schema":v["schema"],"tools":v["tools"].as_array().map(Vec::len),"counts":v["review"]["counts"]})
        );
        return Ok(());
    }
    if matches!(cmd, "observe" | "compile" | "discover" | "explore") {
        return observed::run(&args);
    }
    if cmd == "serve" {
        let data = bytes(Path::new(arg("--pack")?))?;
        if hash(&data) != arg("--digest")? {
            return Err("tool pack digest mismatch".into());
        }
        let p: V = serde_json::from_slice(&data).map_err(|_| "invalid pack")?;
        if p["schema"] == "agentos.observed.v1" {
            contract::origin(strval(&p["origin"])?)?;
            return observed::run(&args);
        }
        if p["schema"] == "agentos.evidence.v1" {
            evidence::summarize(&p)?;
        } else {
            contract::check(&p)?;
        }
        let root = if let Some(dir) = opt("--journal") {
            PathBuf::from(dir)
        } else {
            PathBuf::from(
                std::env::var_os("LOCALAPPDATA")
                    .or_else(|| std::env::var_os("HOME"))
                    .ok_or("no local data directory")?,
            )
            .join("AgentOS")
            .join("business-receipts")
        };
        let mut input = io::stdin().lock();
        loop {
            let mut line = String::new();
            if input
                .by_ref()
                .take(262145)
                .read_line(&mut line)
                .map_err(|_| "stdio")?
                == 0
            {
                break;
            }
            if line.len() > 262144 {
                return Err("line limit".into());
            }
            let reply = match serde_json::from_str::<V>(&line) {
                Ok(r) => engine::reply(&p, &root, &r),
                Err(_) => Some(
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}}),
                ),
            };
            if let Some(v) = reply {
                println!("{v}");
                io::stdout().flush().map_err(|_| "output closed")?;
            }
        }
        return Ok(());
    }
    if cmd == "--version" {
        println!("agentos-business {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if !matches!(cmd, "catalog" | "build" | "repair") {
        return Err("explore --url URL --kind folder --name LABEL --out DIR [--allow-create] | discover --trace FILE [--views FILE] --out FILE [--recipe FILE] | promote --trace FILE --select FILE --out FILE | reconcile --events FILE --out FILE | catalog --spec FILE | build --spec FILE --select FILE --origin URL [--prefix /api] --out FILE | repair --pack FILE --spec FILE --out FILE | observe --url http://127.0.0.1:PORT/ --out FILE | compile --trace FILE --recipe FILE --out FILE | serve --pack FILE --digest SHA256 [--journal DIR]".into());
    }
    let data = bytes(Path::new(arg("--spec")?))?;
    let cat = parser::parse(std::str::from_utf8(&data).map_err(|_| "UTF-8 required")?)?;
    if cmd == "catalog" {
        println!("{cat}");
        return Ok(());
    }
    let p = if cmd == "build" {
        let raw: V = serde_json::from_slice(&data).map_err(|_| "invalid spec")?;
        let prefix = opt("--prefix")
            .or_else(|| raw["basePath"].as_str())
            .unwrap_or("")
            .trim_end_matches('/');
        contract::build(
            &cat,
            &read(Path::new(arg("--select")?))?,
            arg("--origin")?,
            prefix,
        )?
    } else {
        let old = read(Path::new(arg("--pack")?))?;
        contract::check(&old)?;
        contract::recover(&old, &cat)?
    };
    contract::check(&p)?;
    let b = serde_json::to_vec_pretty(&p).unwrap();
    let name = arg("--out")?;
    fs::File::create_new(name)
        .and_then(|mut f| f.write_all(&b))
        .map_err(|_| "cannot create pack; use a new file")?;
    println!(
        "{}",
        json!({"schema":p["schema"],"sha256":hash(&b),"tools":array(&p["tools"])?.len(),"changes":p["changes"]})
    );
    Ok(())
}
fn main() {
    if let Err(e) = go() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
