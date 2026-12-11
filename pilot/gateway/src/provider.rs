use serde_json::{Value, json};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

trait RuntimeProvider {
    fn id(&self) -> &'static str;
    async fn detect(&self) -> Value;
}
struct Provider {
    id: &'static str,
    script: &'static str,
}
impl RuntimeProvider for Provider {
    fn id(&self) -> &'static str {
        self.id
    }
    async fn detect(&self) -> Value {
        let sys =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()));
        let mut cmd = Command::new(sys.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", self.script])
            .stdin(Stdio::null())
            .creation_flags(0x08000000)
            .kill_on_drop(true);
        let result = timeout(Duration::from_secs(8), cmd.output()).await;
        let (status, details) = match result {
            Ok(Ok(r)) if r.status.success() => (
                "detected",
                String::from_utf8_lossy(&r.stdout).trim().to_owned(),
            ),
            Ok(Ok(r)) if r.status.code() == Some(2) => ("unavailable", String::new()),
            Ok(Ok(_)) => ("restricted", String::new()),
            _ => ("timeout_or_unavailable", String::new()),
        };
        json!({"id":self.id(),"status":status,"details":details,"experimental":self.id()!="wsl2",
            "capabilities":if self.id()=="wsl2"{json!(["import","start","stop","status","export","stdio","update","rollback"])}else{json!(["detect"])}})
    }
}
pub async fn inventory() -> Value {
    let w = Provider {
        id: "wsl2",
        script: r#"$p=Get-Command wsl.exe -ErrorAction SilentlyContinue;if(!$p){exit 2};& $p.Source --version | ForEach-Object { $_ -replace [char]0,'' };exit $LASTEXITCODE"#,
    };
    let v = Provider {
        id: "vmware",
        script: r#"$p=Get-Command vmrun.exe -ErrorAction SilentlyContinue;if(!$p){$i=Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\VMware, Inc.\VMware Workstation' -ErrorAction SilentlyContinue;if($i.InstallPath){$p=Get-Command (Join-Path $i.InstallPath 'vmrun.exe') -ErrorAction SilentlyContinue}};if(!$p){exit 2};(Get-Item $p.Source).VersionInfo.FileVersion;& $p.Source -T ws list | Select-Object -First 1;exit $LASTEXITCODE"#,
    };
    let b = Provider {
        id: "virtualbox",
        script: r#"$p=Get-Command VBoxManage.exe -ErrorAction SilentlyContinue;if(!$p){$i=Get-ItemProperty 'HKLM:\SOFTWARE\Oracle\VirtualBox' -ErrorAction SilentlyContinue;if($i.InstallDir){$p=Get-Command (Join-Path $i.InstallDir 'VBoxManage.exe') -ErrorAction SilentlyContinue}};if(!$p){exit 2};& $p.Source --version;exit $LASTEXITCODE"#,
    };
    let h = Provider {
        id: "hyperv",
        script: r#"if(!(Get-Command Get-VM -ErrorAction SilentlyContinue)){exit 2};try{$v=@(Get-VM -ErrorAction Stop);$s=@(Get-VMSwitch -ErrorAction Stop);"VMs=$($v.Count);Switches=$($s.Count)"}catch{exit 3}"#,
    };
    let (w, v, b, h) = tokio::join!(w.detect(), v.detect(), b.detect(), h.detect());
    json!([w, v, b, h])
}
