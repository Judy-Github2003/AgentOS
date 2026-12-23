use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
const DISTRO: &str = "AgentOS-Debian-Pilot";
const APP: &str = "/opt/agentos/current/agentos-core";
const KEY: &str = include_str!("../lab-public-key.hex");
type R<T> = Result<T, String>;
fn ioe(e: io::Error) -> String {
    e.to_string()
}
fn sys(name: &str) -> PathBuf {
    PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join(name)
}
fn local() -> R<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?)
            .join("AgentOS-Studio-Pilot"),
    )
}
fn wsl() -> Command {
    let mut c = Command::new(sys("wsl.exe"));
    c.creation_flags(0x08000000);
    c
}
fn decode(mut bytes: &[u8]) -> String {
    let mut result = String::new();
    while !bytes.is_empty() {
        if !bytes.iter().take(20).any(|&b| b == 0) {
            result.push_str(&String::from_utf8_lossy(bytes));
            break;
        }
        let n = bytes
            .chunks_exact(2)
            .position(|c| c == [10, 0])
            .map_or(bytes.len(), |i| (i + 1) * 2);
        let chars = bytes[..n]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect::<Vec<_>>();
        result.push_str(String::from_utf16_lossy(&chars).trim_start_matches('\u{feff}'));
        bytes = &bytes[n..];
    }
    result
}
fn capture(c: &mut Command) -> R<String> {
    let o = c.output().map_err(ioe)?;
    if !o.status.success() {
        return Err(format!(
            "command failed ({}): {}",
            o.status,
            (decode(&o.stderr) + &decode(&o.stdout)).trim()
        ));
    }
    Ok(decode(&o.stdout).trim().to_string())
}
fn distro_list() -> R<Vec<String>> {
    Ok(capture(wsl().args(["--list", "--quiet"]))?
        .lines()
        .map(|l| l.trim().to_owned())
        .collect())
}
fn exists() -> R<bool> {
    Ok(distro_list()?
        .iter()
        .any(|s| s.eq_ignore_ascii_case(DISTRO)))
}
fn linux(root: bool, cmd: &str, args: &[&str]) -> Command {
    let mut c = wsl();
    c.args([
        "--distribution",
        DISTRO,
        "--user",
        if root { "root" } else { "agentos" },
        "--exec",
        cmd,
    ])
    .args(args);
    c
}
fn registration(dir: &Path) -> R<String> {
    let mut c = Command::new(sys("WindowsPowerShell/v1.0/powershell.exe"));
    let script = r#"$ErrorActionPreference='Stop';$r=@(Get-ChildItem HKCU:/Software/Microsoft/Windows/CurrentVersion/Lxss | Get-ItemProperty | Where-Object DistributionName -eq 'AgentOS-Debian-Pilot');if($r.Count -ne 1){exit 2};$p=$r[0].BasePath -replace '^\\\\\?\\','';if([IO.Path]::GetFullPath($p) -ne [IO.Path]::GetFullPath($env:AGENTOS_EXPECT_PATH)){exit 3};$r[0].PSChildName"#;
    c.creation_flags(0x08000000)
        .env("AGENTOS_EXPECT_PATH", dir.join("distribution"))
        .args(["-NoProfile", "-NonInteractive", "-Command", script]);
    capture(&mut c)
}
fn owned(dir: &Path) -> R<()> {
    let data = fs::read(dir.join("managed.json")).map_err(|_| "UNMANAGED_DISTRIBUTION")?;
    let v: Value = serde_json::from_slice(&data).map_err(|_| "invalid ownership receipt")?;
    if v["registration_id"] != registration(dir)? {
        return Err("DISTRIBUTION_ID_MISMATCH".into());
    }
    Ok(())
}
fn digest(path: &Path) -> R<String> {
    let mut f = File::open(path).map_err(ioe)?;
    let mut h = Sha256::new();
    let mut b = [0u8; 65536];
    loop {
        let n = f.read(&mut b).map_err(ioe)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(hex::encode(h.finalize()))
}
fn verified(dir: &Path) -> R<Value> {
    let data = fs::read(dir.join("manifest.json")).map_err(ioe)?;
    let public: [u8; 32] = hex::decode(KEY.trim())
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "invalid public key")?;
    let sig = fs::read(dir.join("manifest.sig")).map_err(ioe)?;
    VerifyingKey::from_bytes(&public)
        .map_err(|e| e.to_string())?
        .verify_strict(
            &data,
            &Signature::from_slice(&sig).map_err(|e| e.to_string())?,
        )
        .map_err(|_| "SIGNATURE_INVALID")?;
    let m: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if m["schema"] != "agentos.offline.v1" || m["arch"] != "amd64" {
        return Err("INCOMPATIBLE_BUNDLE".into());
    }
    let files = m["artifacts"].as_object().ok_or("invalid artifacts")?;
    for (name, meta) in files {
        let mut path = dir.to_path_buf();
        for part in name.split('/') {
            if part.is_empty()
                || part == "."
                || part == ".."
                || !part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_+.%".contains(&c))
            {
                return Err("invalid artifact path".into());
            }
            path.push(part);
            if fs::symlink_metadata(&path).map_err(ioe)?.file_attributes() & 0x400 != 0 {
                return Err("reparse point in bundle".into());
            }
        }
        if !path.is_file()
            || Some(fs::metadata(&path).map_err(ioe)?.len()) != meta["size"].as_u64()
            || meta["sha256"] != digest(&path)?
        {
            return Err(format!("ARTIFACT_INVALID {name}"));
        }
    }
    Ok(m)
}
fn mcp_query(action: &str) -> R<Value> {
    let mut child = linux(false, APP, &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(ioe)?;
    let mut input = child.stdin.take().ok_or("missing MCP input")?;
    let mut output = BufReader::new(child.stdout.take().ok_or("missing MCP output")?);
    let mut reply = |id: u64| -> R<Value> {
        loop {
            let mut line = Vec::new();
            let n = (&mut output)
                .take(1024 * 1024 + 1)
                .read_until(b'\n', &mut line)
                .map_err(ioe)?;
            if n == 0 || n > 1024 * 1024 {
                return Err("MCP_STREAM_INVALID".into());
            }
            let v: Value = serde_json::from_slice(&line).map_err(|e| e.to_string())?;
            if v.get("id").is_none() {
                continue;
            }
            if v["id"] != id || v.get("result").is_none() {
                return Err(format!("MCP_RESPONSE_INVALID: {}", v["error"]));
            }
            return Ok(v["result"].clone());
        }
    };
    let result = (|| {
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"AgentOS Studio","version":env!("CARGO_PKG_VERSION")}}});
        writeln!(input, "{init}").map_err(ioe)?;
        reply(1)?;
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .map_err(ioe)?;
        let req = if action == "tools" {
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}})
        } else {
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"runtime.health","arguments":{}}})
        };
        writeln!(input, "{req}").map_err(ioe)?;
        reply(2)
    })();
    drop(input);
    if result.is_err() {
        let _ = child.kill();
    }
    child.wait().map_err(ioe)?;
    result
}
fn health() -> R<Value> {
    let raw = capture(&mut linux(false, APP, &["--health"]))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if v["ok"] != true {
        return Err("HEALTH_FAILED".into());
    }
    Ok(v)
}
fn epoch() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn receipt(path: &Path, v: &Value) -> R<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(ioe)?;
    writeln!(f, "{v}").map_err(ioe)?;
    f.sync_all().map_err(ioe)
}
fn pin_file(bundle: &Path, m: &Value, name: &str, private: &Path) -> R<PathBuf> {
    let meta = m["artifacts"].get(name).ok_or("OFFLINE_ARTIFACT_MISSING")?;
    let path = private.join(format!(
        "stage-{}-{}.{}",
        std::process::id(),
        epoch(),
        if name.ends_with(".tar.gz") {
            "tar.gz"
        } else {
            "bin"
        }
    ));
    fs::copy(bundle.join(name), &path).map_err(ioe)?;
    if meta["sha256"] != digest(&path)? {
        let _ = fs::remove_file(&path);
        return Err("STAGED_ARTIFACT_INVALID".into());
    }
    Ok(path)
}
fn preflight() -> Value {
    let version = capture(wsl().arg("--version"));
    let listed = distro_list();
    let shell = sys("WindowsPowerShell/v1.0/powershell.exe");
    let script = r#"$ErrorActionPreference='SilentlyContinue'; $os=Get-CimInstance Win32_OperatingSystem; $cpu=Get-CimInstance Win32_Processor | Select-Object -First 1; $cs=Get-CimInstance Win32_ComputerSystem; $disk=Get-PSDrive -Name ([IO.Path]::GetPathRoot($env:LOCALAPPDATA).Substring(0,1)); $feature=Get-WindowsOptionalFeature -Online -FeatureName VirtualMachinePlatform; [ordered]@{windows=$os.Version; architecture=$os.OSArchitecture; free_bytes=$disk.Free; hypervisor_present=$cs.HypervisorPresent; firmware_virtualization=$cpu.VirtualizationFirmwareEnabled; virtual_machine_platform=if($feature){[string]$feature.State}else{'unavailable'}; elevated=([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator); policy='unavailable'}|ConvertTo-Json -Compress"#;
    let mut c = Command::new(shell);
    c.creation_flags(0x08000000)
        .args(["-NoProfile", "-NonInteractive", "-Command", script]);
    let host = capture(&mut c)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    json!({"wsl_present":sys("wsl.exe").is_file(),"wsl_version":version.ok(),"distributions":listed.as_ref().ok(),"wsl_error":listed.err(),"host":host,"offline_prerequisites":"see prerequisites inventory in delivery"})
}
const ACP_CATALOG: &str = "/etc/agentos-pilot/acp.json";
const ACP_PREVIOUS: &str = "/etc/agentos-pilot/acp.previous.json";
const ACP_STAGE: &str = "/etc/agentos-pilot/acp.staged.json";

fn acp_catalog() -> R<Value> {
    let text = capture(&mut linux(true, "/usr/bin/cat", &[ACP_CATALOG]))?;
    serde_json::from_str(&text).map_err(|_| "invalid installed ACP catalog".into())
}
fn acp_write(dir: &Path, next: &Value, backup: bool) -> R<()> {
    capture(&mut linux(
        true,
        "/usr/bin/install",
        &["-d", "-m", "0755", "/etc/agentos-pilot"],
    ))?;
    let local = dir.join(format!("acp-stage-{}-{}.json", std::process::id(), epoch()));
    receipt(&local, next)?;
    let mut install = linux(
        true,
        "/usr/bin/install",
        &["-m", "0644", "/dev/stdin", ACP_STAGE],
    );
    install.stdin(File::open(&local).map_err(ioe)?);
    let written = capture(&mut install);
    let _ = fs::remove_file(local);
    written?;
    if backup && capture(&mut linux(true, "/usr/bin/test", &["-f", ACP_CATALOG])).is_ok() {
        capture(&mut linux(
            true,
            "/usr/bin/install",
            &["-m", "0644", ACP_CATALOG, ACP_PREVIOUS],
        ))?;
    }
    capture(&mut linux(
        true,
        "/usr/bin/mv",
        &["-f", ACP_STAGE, ACP_CATALOG],
    ))?;
    Ok(())
}
fn acp_manage(dir: &Path, act: &str, args: &[String]) -> R<Value> {
    let mut next = match (act, args) {
        ("acp-install", [_, path]) => {
            let root = Path::new(path);
            let manifest = verified(root)?;
            if manifest["kind"] != "acp"
                || [
                    "metadata/sbom.json",
                    "metadata/LICENSE.txt",
                    "acp/catalog.json",
                ]
                .iter()
                .any(|name| manifest["artifacts"].get(name).is_none())
            {
                return Err("ACP_REQUIRED_METADATA_MISSING".into());
            }
            let stage = pin_file(root, &manifest, "acp/catalog.json", dir)?;
            let data = fs::read(&stage);
            let _ = fs::remove_file(stage);
            let v: Value =
                serde_json::from_slice(&data.map_err(ioe)?).map_err(|_| "malformed ACP catalog")?;
            let rows = v
                .as_array()
                .filter(|rows| !rows.is_empty() && rows.len() <= 2)
                .ok_or("invalid ACP catalog")?;
            let known: Value = serde_json::from_str(include_str!("../../../pilot/lab/acp.json"))
                .map_err(|_| "internal ACP map invalid")?;
            let mut merged = acp_catalog().unwrap_or(json!([]));
            let existing = merged
                .as_array_mut()
                .ok_or("invalid installed ACP catalog")?;
            for row in rows {
                let expected = known
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["id"] == row["id"])
                    .ok_or("unknown ACP id")?;
                if row["instance_id"] != expected["instance_id"]
                    || row["erp_version"] != expected["erp_version"]
                    || row["capabilities"] != expected["capabilities"]
                    || row["permissions"] != expected["permissions"]
                    || row["version"] != manifest["version"]
                {
                    return Err("ACP_INCOMPATIBLE".into());
                }
                let enabled = existing
                    .iter()
                    .find(|r| r["id"] == row["id"])
                    .is_some_and(|r| r["enabled"] == true);
                existing.retain(|r| r["id"] != row["id"]);
                let mut row = row.clone();
                row["enabled"] = json!(enabled);
                existing.push(row);
            }
            merged
        }
        ("acp-toggle", [_, id, state]) if matches!(state.as_str(), "enable" | "disable") => {
            let mut v = acp_catalog()?;
            let row = v
                .as_array_mut()
                .and_then(|a| a.iter_mut().find(|r| r["id"] == id.as_str()))
                .ok_or("ACP_NOT_INSTALLED")?;
            row["enabled"] = json!(state == "enable");
            v
        }
        ("acp-rollback", [_]) => {
            let previous = capture(&mut linux(true, "/usr/bin/cat", &[ACP_PREVIOUS]))?;
            serde_json::from_str(&previous).map_err(|_| "invalid prior ACP catalog")?
        }
        _ => return Err("invalid ACP operation".into()),
    };
    let rows = next.as_array_mut().ok_or("invalid ACP catalog")?;
    rows.sort_by_key(|row| row["id"].as_str().unwrap_or("").to_owned());
    acp_write(dir, &next, true)?;
    Ok(next)
}
fn run(args: &[String], dir: &Path) -> R<Value> {
    let act = args.first().map(String::as_str).unwrap_or("status");
    if act == "preflight" {
        return Ok(preflight());
    }
    if act == "status" {
        return Ok(
            json!({"distro":DISTRO,"registered":exists()?,"managed":dir.join("managed.json").exists(),"running":capture(wsl().args(["--list","--running","--quiet"]))?.lines().any(|n|n.trim()==DISTRO)}),
        );
    }
    if act == "host-config" {
        return Ok(
            json!({"mcpServers":{"agentos":{"command":env::current_exe().map_err(ioe)?.with_file_name("agentos.exe"),"args":["mcp","stdio"]}}}),
        );
    }
    fs::create_dir_all(dir).map_err(ioe)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("lifecycle.lock"))
        .map_err(ioe)?;
    let read_only = matches!(
        act,
        "health" | "start" | "tools" | "tool-health" | "mcp" | "verify"
    );
    if read_only {
        lock.try_lock_shared()
    } else {
        lock.try_lock()
    }
    .map_err(|_| "RUNTIME_BUSY")?;
    if matches!(act, "install" | "update" | "verify") {
        if args.len() != 2 {
            return Err("local offline bundle directory required".into());
        }
        let b = Path::new(&args[1]);
        let m = verified(b)?;
        if act == "verify" {
            return Ok(
                json!({"signature":"verified","artifacts":m["artifacts"].as_object().unwrap().len(),"version":m["version"],"trust":"local build key"}),
            );
        }
        let kind = m["kind"].as_str().ok_or("bundle kind missing")?;
        if act == "install" {
            if kind != "install" {
                return Err("install bundle required".into());
            }
            let location = dir.join("distribution");
            if dir.join("managed.json").exists() || exists()? || location.exists() {
                return Err("DISTRO_OR_DIRECTORY_ALREADY_EXISTS".into());
            }
            let checks = preflight();
            let minimum = m["artifacts"]["linux/rootfs.tar.gz"]["size"]
                .as_u64()
                .unwrap_or(0)
                .saturating_mul(3)
                .saturating_add(512 * 1024 * 1024);
            if checks["host"]["free_bytes"]
                .as_u64()
                .is_some_and(|n| n < minimum)
            {
                return Err("INSUFFICIENT_DISK_SPACE".into());
            }
            let tar = pin_file(b, &m, "linux/rootfs.tar.gz", dir)?;
            let stage = dir.join(format!("install-{}.json", epoch()));
            receipt(
                &stage,
                &json!({"step":"verified","version":m["version"],"distro":DISTRO}),
            )?;
            let imported = capture(
                wsl()
                    .arg("--import")
                    .arg(DISTRO)
                    .arg(&location)
                    .arg(&tar)
                    .args(["--version", "2"]),
            );
            let _ = fs::remove_file(tar);
            imported?;
            let marker = dir.join("managed.json");
            receipt(
                &marker,
                &json!({"name":DISTRO,"installed_version":m["version"],"registration_id":registration(dir)?}),
            )?;
            return health();
        }
        owned(dir)?;
        if kind != "update" {
            return Err("update bundle required".into());
        }
        let version = m["version"]
            .as_str()
            .filter(|v| {
                !v.is_empty()
                    && v.len() < 48
                    && v.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                    && v.split('.').all(|p| !p.is_empty())
            })
            .ok_or("invalid version")?;
        let staged = pin_file(b, &m, "linux/agentos-core", dir)?;
        let hash = m["artifacts"]["linux/agentos-core"]["sha256"]
            .as_str()
            .ok_or("missing digest")?;
        let mut proc = linux(
            true,
            "/usr/local/sbin/agentos-release",
            &["update", version, hash],
        );
        proc.stdin(File::open(&staged).map_err(ioe)?);
        let op = capture(&mut proc);
        let _ = fs::remove_file(staged);
        op?;
        return health();
    }
    owned(dir)?;
    match act {
        "acp-install" | "acp-toggle" | "acp-rollback" => acp_manage(dir, act, args),
        "start" => {
            let state = health()?;
            fs::write(dir.join("worker.enabled"), b"1").map_err(ioe)?;
            Ok(state)
        }
        "health" => health(),
        "tools" | "tool-health" => mcp_query(act),
        "stop" => {
            match fs::remove_file(dir.join("worker.enabled")) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(ioe(e)),
            }
            capture(wsl().args(["--terminate", DISTRO]))?;
            Ok(json!({"state":"stopped"}))
        }
        "backup" => {
            let root = dir.join("backups");
            fs::create_dir_all(&root).map_err(ioe)?;
            let path = root.join(format!("agentos-{}.tar", epoch()));
            capture(wsl().args(["--export", DISTRO]).arg(&path))?;
            Ok(json!({"path":path,"sha256":digest(&path)?}))
        }
        "rollback" => {
            capture(&mut linux(
                true,
                "/usr/local/sbin/agentos-release",
                &["rollback"],
            ))?;
            health()
        }
        "mcp" if args.get(1).is_some_and(|s| s == "stdio") && args.len() == 2 => {
            let st = linux(false, APP, &[])
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .status()
                .map_err(ioe)?;
            if !st.success() {
                return Err("WSL_BRIDGE_FAILED".into());
            }
            Ok(Value::Null)
        }
        _ => Err("unsupported operation".into()),
    }
}
pub fn entry(_daemon: bool) {
    let mut a: Vec<String> = env::args().skip(1).collect();
    if a.first().is_some_and(|s| s == "runtime") {
        a.remove(0);
    }
    match local().and_then(|d| run(&a, &d)) {
        Ok(Value::Null) => (),
        Ok(v) => println!("{v}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}
