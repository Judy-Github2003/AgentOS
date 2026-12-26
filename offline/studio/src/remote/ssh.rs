use super::{INVALID, Node, Res, SERVICES, V, json, verify};
use std::{
    io::{Read, Write},
    os::windows::{
        io::{AsHandle, AsRawHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
    System::Threading::{CREATE_NO_WINDOW, TerminateProcess},
};
const SECRET: &str = "AOS_SSH_DPAPI_ONCE";
const BINDING: &str = "AOS_SSH_BINDING";
const PROTECT: &str = "Windows 无法使用此设备的加密凭据，请重新输入密码。";
const AUTH: &str = "SSH 登录失败。请核对用户名、密钥或输入本次密码。";
const CONNECT: &str = "SSH 未连接。请检查设备电源、局域网地址、端口和 SSH 服务。";
const HOST_KEY: &str = "主机密钥未受信任或已变化。请在本机终端核对目标设备指纹后再连接。";

fn dpapi(data: &[u8], binding: &str, encrypt: bool) -> Res<Vec<u8>> {
    if data.is_empty() || data.len() > 4096 || binding.is_empty() {
        return Err(PROTECT.into());
    }
    let blob = |s: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: s.len() as u32,
        pbData: s.as_ptr().cast_mut(),
    };
    let src = blob(data);
    let entropy = blob(binding.as_bytes());
    let mut out = CRYPT_INTEGER_BLOB::default();
    // DPAPI owns the output until LocalFree. No profile-independent or machine-wide key.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &src,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(PROTECT.into());
        }
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let value = bytes.to_vec();
        bytes.fill(0);
        LocalFree(out.pbData.cast());
        Ok(value)
    }
}
pub(super) fn seal(node: &Node, secret: &str) -> Res<String> {
    Ok(dpapi(secret.as_bytes(), &node.binding(), true)?
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
fn unseal(binding: &str, hex: &str) -> Res<Vec<u8>> {
    if !hex.is_ascii() || hex.len() % 2 != 0 || hex.len() > 8192 {
        return Err(PROTECT.into());
    }
    let raw = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| PROTECT))
        .collect::<Result<Vec<_>, _>>()?;
    dpapi(&raw, binding, false)
}
/// OpenSSH spawns this same executable only for the password prompt.
/// Never accept a key confirmation, request for a passphrase, or arbitrary prompt.
pub fn askpass() -> Option<i32> {
    let protected = std::env::var(SECRET).ok()?;
    let binding = std::env::var(BINDING).ok()?;
    let prompt = std::env::args().nth(1).unwrap_or_default();
    if std::env::args_os().len() != 2 || !prompt.trim_end().ends_with("'s password:") {
        return Some(1);
    }
    let mut parts = binding.split('|').skip(2);
    let who = format!("{}@{}'s password:", parts.next()?, parts.next()?);
    if prompt.trim() != who {
        return Some(1);
    }
    let Ok(mut data) = unseal(&binding, &protected) else {
        return Some(1);
    };
    data.push(b'\n');
    let result = std::io::stdout().lock().write_all(&data);
    data.fill(0);
    Some(if result.is_ok() { 0 } else { 1 })
}
fn command(n: &Node, secret: Option<&str>, remote: &str) -> Res<Command> {
    n.validate()?;
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(CONNECT)?)
        .join(r"System32\OpenSSH\ssh.exe");
    if !exe.is_file() {
        return Err("请先安装 Windows OpenSSH 客户端。".into());
    }
    let mut c = Command::new(exe);
    c.creation_flags(CREATE_NO_WINDOW).args([
        "-T",
        "-F",
        "none",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "UpdateHostKeys=no",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "ForwardAgent=no",
        "-o",
        "ForwardX11=no",
        "-o",
        "ConnectTimeout=7",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=2",
        "-o",
        "NumberOfPasswordPrompts=1",
        "-o",
        "LogLevel=ERROR",
        "-p",
        &n.port.to_string(),
        "-l",
        &n.user,
    ]);
    if let Some(s) = secret {
        c.env("SSH_ASKPASS_REQUIRE", "force")
            .env("SSH_ASKPASS", std::env::current_exe().map_err(|_| PROTECT)?)
            .env(SECRET, s)
            .env(BINDING, n.binding())
            .env("DISPLAY", "agentos:0")
            .args(["-o", "PreferredAuthentications=password"]);
    } else {
        c.args([
            "-o",
            "BatchMode=yes",
            "-o",
            "PreferredAuthentications=publickey",
        ]);
    }
    c.arg("--").arg(&n.host).arg(remote);
    Ok(c)
}
fn endpoint(n: &Node, service: &str) -> Res<String> {
    n.validate()?;
    match service {
        "openapi" => Ok(format!("exec {}/bin/agentos-openapi-mcp", n.root)),
        "workspaces" => Ok(format!("exec {}/bin/agentos-spaces", n.root)),
        "calculator" | "editor" => Ok(format!("exec {}/desktop-mcp.sh {service}", n.root)),
        _ => Err(INVALID.into()),
    }
}
pub(super) fn relay(n: &Node, secret: Option<&str>, service: &str) -> Res<i32> {
    let mut cmd = command(n, secret, &endpoint(n, service)?)?;
    // Direct pipe inheritance preserves MCP framing and EOF across both transports.
    let status = cmd
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| CONNECT)?;
    if !status.success() {
        return Err("远程 MCP 已中断。请在远程设备页重新检查连接和授权。".into());
    }
    Ok(0)
}
fn limit(child: &mut Child, seconds: u64) -> Res<mpsc::Sender<()>> {
    let Ok(handle) = child.as_handle().try_clone_to_owned() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(CONNECT.into());
    };
    let (send, recv) = mpsc::channel();
    thread::spawn(move || {
        if matches!(
            recv.recv_timeout(Duration::from_secs(seconds)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            // Owned process handle points to this SSH child even after PID reuse.
            unsafe {
                TerminateProcess(handle.as_raw_handle(), 124);
            }
        }
    });
    Ok(send)
}
fn diagnose(stderr: &str) -> &'static str {
    let text = stderr.to_ascii_lowercase();
    if text.contains("host key")
        || text.contains("host identification")
        || text.contains("verification failed")
    {
        HOST_KEY
    } else if text.contains("permission denied")
        || text.contains("authentication")
        || text.contains("askpass")
    {
        AUTH
    } else {
        CONNECT
    }
}
fn safe_label(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}
fn inventory(n: &Node, secret: Option<&str>) -> Res<V> {
    // Fields are fixed. n.root only contains validated absolute ASCII components.
    let query=r#"export LC_ALL=C; root=__ROOT__; . /etc/os-release; printf 'AOS4\n%s\n' "$PRETTY_NAME"; uname -r; uname -m; nproc; awk '/^MemTotal:/{print int($2/1024)}' /proc/meminfo; disk="$root"; test -d "$disk" || disk="$HOME"; df -Pm "$disk" | awk 'NR==2 {print $4}'; syncstate=$(timedatectl show -p NTPSynchronized --value 2>/dev/null); echo "$syncstate"; test -x "$root/bin/agentos-openapi-mcp" && echo yes || echo no; test -x "$root/desktop-mcp.sh" && test -x /usr/bin/gnome-calculator && echo yes || echo no; test -x "$root/desktop-mcp.sh" && test -x /usr/bin/gnome-text-editor && echo yes || echo no"#.replace("__ROOT__",&n.root);
    // Optional on 0.4.0. A broken capacity command must not hide the other
    // services or be confused with an uninstalled workspace service.
    let query = query
        + concat!(
            r#"; if test -x "$root/bin/agentos-spaces"; then "#,
            r#"if summary=$(timeout 5s "$root/bin/agentos-spaces" --status 2>/dev/null); then "#,
            r#"printf 'spaces %s\n' "$summary"; else echo 'spaces unavailable'; fi; fi"#,
        );
    let mut child = command(n, secret, &query)?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| CONNECT)?;
    let _guard = limit(&mut child, 20)?;
    let mut stdout = String::new();
    let mut stderr = Vec::new();
    let mut err = child.stderr.take().unwrap();
    let reader = thread::spawn(move || {
        let _ = err.by_ref().take(8192).read_to_end(&mut stderr);
        stderr
    });
    let output = child
        .stdout
        .take()
        .unwrap()
        .take(8192)
        .read_to_string(&mut stdout);
    let status = child.wait().map_err(|_| CONNECT)?;
    let err = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(diagnose(&String::from_utf8_lossy(&err)).into());
    }
    if output.is_err() {
        return Err("主机返回了无法识别的资源信息。".into());
    }
    parse(&stdout)
}
fn parse(s: &str) -> Res<V> {
    let fields = s.lines().collect::<Vec<_>>();
    let [
        banner,
        os,
        kernel,
        arch,
        cpu,
        mem,
        free,
        ntp,
        api,
        calc,
        edit,
        extra @ ..,
    ] = fields.as_slice()
    else {
        return Err("资源字段不完整，请核对 Fedora 部署和 SSH 登录脚本。".into());
    };
    if *banner != "AOS4"
        || ![os, kernel, arch].iter().all(|v| safe_label(v))
        || ![api, calc, edit]
            .iter()
            .all(|v| matches!(**v, "yes" | "no"))
    {
        return Err("资源格式错误。".into());
    }
    let number = |v: &str| v.parse::<u64>().map_err(|_| "主机资源数值异常。");
    let mut report = json!({"ssh":true,"os":os,"kernel":kernel,"arch":arch,"cpu":number(cpu)?,"memoryMiB":number(mem)?,"freeMiB":number(free)?,
        "ntp":if matches!(*ntp,"yes"|"no"){*ntp}else{"unknown"},"installed":{"openapi":*api=="yes","desktop":*calc=="yes","editor":*edit=="yes","workspaces":false}});
    match extra {
        [] => (),
        [line] if line.starts_with("spaces ") => {
            report["installed"]["workspaces"] = json!(true);
            if let Ok(value) = serde_json::from_str::<V>(&line["spaces ".len()..])
                && super::valid_capacity(&value)
            {
                report["workspaces"] = value;
            }
        }
        _ => return Err("资源格式错误。".into()),
    }
    Ok(report)
}
fn check(n: &Node, secret: Option<&str>, service: &str) -> Res<V> {
    let mut child = command(n, secret, &endpoint(n, service)?)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CONNECT)?;
    let _guard = limit(&mut child, 50)?;
    let mut report = verify::check(&mut child, service);
    if !child.wait().is_ok_and(|s| s.success()) && report["status"] == "PASS" {
        report["status"] = json!("UNKNOWN");
        report["detail"] = json!("已收到结果，但会话未正常退出，需核对远端状态。");
    }
    Ok(report)
}
pub(super) fn probe(n: &Node, secret: Option<&str>, verify: bool) -> V {
    let mut r = match inventory(n, secret) {
        Ok(r) => r,
        Err(e) => json!({"ssh":false,"outcome":"FAILED","message":e}),
    };
    r["id"] = json!(n.id);
    if r["ssh"] == true {
        let installed = &r["installed"];
        let mut checks = vec![];
        let mut missing = false;
        let spaces = installed["workspaces"] == true;
        for (key, s) in ["openapi", "desktop", "editor", "workspaces"]
            .into_iter()
            .zip(SERVICES)
        {
            let exists = installed[key] == true;
            if s == "workspaces" && !exists {
                continue;
            }
            missing |= !exists;
            if verify {
                checks.push(if exists {check(n,secret,s).unwrap_or_else(|_|json!({"service":s,"tools":0,"status":"FAILED","detail":"无法启动远端服务，请核对 SSH 和安装目录。"}))}
                else{json!({"service":s,"tools":0,"status":"FAILED","detail":"未找到服务入口或对应应用，请检查部署目录。"})});
            }
        }
        // Counts may have changed while other agents connected. Prefer the
        // more recent validated MCP observation, never compare by timestamp.
        if let Some(status) = checks.iter_mut().find(|v| v["service"] == "workspaces") {
            let capacity = status.as_object_mut().and_then(|s| s.remove("workspaces"));
            if let Some(value) = capacity
                && status["status"] == "PASS"
            {
                r["workspaces"] = value;
            }
        }
        let (state, detail) = if !verify {
            if spaces && r.get("workspaces").is_none() {
                (
                    "PARTIAL",
                    "已找到工作空间服务，容量读取失败。请检查节点版本及安装目录。",
                )
            } else if missing {
                ("PARTIAL", "SSH 已连接，部分服务入口或应用缺失。")
            } else {
                (
                    "READY",
                    "SSH 已连接，已找到服务入口。尚未执行本次 MCP 验证。",
                )
            }
        } else if checks.iter().any(|v| v["status"] == "UNKNOWN") {
            ("UNKNOWN", "部分操作结果未确认，未自动重试写入。")
        } else if checks.iter().all(|v| v["status"] == "PASS") {
            if spaces {
                (
                    "VERIFIED",
                    "接口发现、计算器、编辑器和工作空间容量均已完成 MCP 实调及核对。",
                )
            } else {
                (
                    "VERIFIED",
                    "接口发现、计算器和编辑器均已完成 MCP 实调及结果核对。",
                )
            }
        } else {
            (
                "PARTIAL",
                "SSH 已连接，部分服务未通过验证。请查看各项说明。",
            )
        };
        r["outcome"] = json!(state);
        r["message"] = json!(detail);
        if verify {
            r["checks"] = V::Array(checks)
        }
    }
    r["checkedAt"] = json!(chrono::Utc::now().to_rfc3339());
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_probe() {
        let ok = "AOS4\nFedora Linux\n7.2\nx86_64\n12\n32000\n400000\nno\nyes\nno\nyes\n";
        assert_eq!(parse(ok).unwrap()["installed"]["desktop"], false);
        assert_eq!(parse(ok).unwrap()["installed"]["workspaces"], false);
        assert!(parse(ok).unwrap().get("workspaces").is_none());
        assert!(parse(&ok.replace("12", "-1")).is_err());
        assert!(parse(&(ok.to_string() + "fake")).is_err());
        assert_eq!(diagnose("Host key verification failed"), HOST_KEY);
    }
    #[test]
    fn workspace_inventory_uses_only_consistent_anonymous_counts() {
        let header =
            "AOS4\nFedora Linux\n7.2\nx86_64\n12\n32000\n400000\nno\nyes\nyes\nyes\nspaces ";
        let capacity = json!({"version":"0.4.1","capacity":4,"active":2,"available":2});
        let valid = parse(&format!("{header}{capacity}\n")).unwrap();
        assert_eq!(valid["workspaces"], capacity);
        for (key, value) in [
            ("active", json!(-1)),
            ("available", json!(1)),
            ("capacity", json!(0)),
            ("version", json!("invalid")),
            ("agent", json!("private-task")),
        ] {
            let mut dirty = capacity.clone();
            dirty[key] = value;
            let r = parse(&format!("{header}{dirty}\n")).unwrap();
            assert_eq!(r["installed"]["workspaces"], true);
            assert!(r.get("workspaces").is_none());
            assert!(!r.to_string().contains("private-task"));
        }
        let broken = parse(&format!("{header}unavailable\n")).unwrap();
        assert_eq!(broken["ssh"], true);
        assert!(broken.get("workspaces").is_none());
    }
    #[test]
    fn browser_inventory_is_versioned_anonymous_and_distinct_from_site_access() {
        let header =
            "AOS4\nFedora Linux\n7.2\nx86_64\n12\n32000\n400000\nno\nyes\nyes\nyes\nspaces ";
        let mut status = json!({"version":"0.4.2","capacity":4,"active":2,"available":2,
            "browser":{"version":"0.4.2","installed":false,"configuredOrigins":0}});
        for (installed, origins) in [(false, 0), (true, 0), (false, 2), (true, 2)] {
            status["browser"]["installed"] = json!(installed);
            status["browser"]["configuredOrigins"] = json!(origins);
            let report = parse(&format!("{header}{status}\n")).unwrap();
            assert_eq!(report["workspaces"], status);
        }
        for (key, value) in [
            ("installed", json!("yes")),
            ("configuredOrigins", json!(-1)),
            ("configuredOrigins", json!(1.5)),
            ("configuredOrigins", json!(u64::MAX)),
            ("version", json!("0.4.1")),
            ("origins", json!(["private-site"])),
        ] {
            let mut invalid = status.clone();
            invalid["browser"][key] = value;
            let report = parse(&format!("{header}{invalid}\n")).unwrap();
            assert!(report.get("workspaces").is_none());
            assert_eq!(report["installed"]["workspaces"], true);
            assert!(!report.to_string().contains("private-site"));
        }
        status["version"] = json!("0.4.1");
        assert!(!super::super::valid_capacity(&status));
        status["version"] = json!("0.4.2");
        status.as_object_mut().unwrap().remove("browser");
        assert!(!super::super::valid_capacity(&status));
    }
    #[test]
    fn only_owner_binding() {
        let n = Node {
            id: "f".repeat(24),
            name: "node".into(),
            host: "station".into(),
            user: "test".into(),
            root: "/opt/aos".into(),
            port: 22,
        };
        let s = seal(&n, "temporary").unwrap();
        assert_eq!(unseal(&n.binding(), &s).unwrap(), b"temporary");
        assert!(unseal("unrelated", &s).is_err());
        assert!(endpoint(&n, "editor;pwd").is_err());
        assert_eq!(
            endpoint(&n, "workspaces").unwrap(),
            "exec /opt/aos/bin/agentos-spaces"
        );
        assert!(endpoint(&n, "workspaces --status").is_err());
    }
}
