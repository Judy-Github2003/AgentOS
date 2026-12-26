use crate::{
    local_exec::{self, Result},
    release_bundle::{self as bundle, EXE, Manifest},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};
const VERSION: &str = env!("CARGO_PKG_VERSION");
const GH: &str = r"C:\Program Files\GitHub CLI\gh.exe";
const REPO: &str = "Judy-Github2003/AgentOS";
const INVALID: &str = "GitHub 正式版信息不完整，请等待发布完成后再检查";
const DISK: &str = "无法保存版本文件，请检查磁盘空间、路径及写入权限";
const RECHECK: &str = "发布内容有变化，请重新检查更新并确认";
const BROKEN: &str = "更新记录或文件已改变，请从原目录启动之前的版本";
static LATEST: Mutex<Option<Release>> = Mutex::new(None);
#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    version: String,
    digest: String,
    size: u64,
}
pub(crate) fn version(v: &str) -> Result<[u32; 3]> {
    let mut out = [0; 3];
    let mut fields = v.split('.');
    for n in &mut out {
        let s = fields.next().ok_or(INVALID)?;
        *n = s.parse().map_err(|_| INVALID)?;
        if n.to_string() != s {
            return Err(INVALID.into());
        }
    }
    if fields.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(out)
}
fn file_name(v: &str) -> String {
    format!("AgentOS-MCP-Console-{v}.zip")
}
fn parse(data: &Value) -> Result<Release> {
    if data["draft"] != false || data["prerelease"] != false {
        return Err(INVALID.into());
    }
    let v = data["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix("agentos-v"))
        .ok_or(INVALID)?;
    version(v)?;
    let name = file_name(v);
    let mut matches = data["assets"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|a| a["name"] == name);
    let asset = matches.next().ok_or(INVALID)?;
    if matches.next().is_some() || asset["state"] != "uploaded" {
        return Err(INVALID.into());
    }
    let digest = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|x| bundle::is_digest(x))
        .ok_or(INVALID)?;
    let size = asset["size"]
        .as_u64()
        .filter(|s| (1..=128 * 1024 * 1024).contains(s))
        .ok_or(INVALID)?;
    Ok(Release {
        version: v.to_owned(),
        digest: digest.into(),
        size,
    })
}
fn gh() -> Command {
    let mut gh = Command::new(GH);
    gh.env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1")
        .env("GH_PAGER", "cat")
        .current_dir(r"C:\Program Files\GitHub CLI");
    gh
}
fn latest() -> Result<Release> {
    if !Path::new(GH).is_file() {
        return Err("请先在标准目录安装 GitHub CLI".into());
    }
    let data = local_exec::run(
        gh().args(["api", &format!("repos/{REPO}/releases/latest")]),
        vec![],
        35,
        "无法读取正式版，请检查网络和 GitHub CLI 登录状态",
    )?;
    parse(&serde_json::from_slice(&data).map_err(|_| INVALID)?)
}
#[derive(Serialize, Deserialize)]
struct Pair {
    new_version: String,
    new_manifest: String,
    old_version: String,
    old_manifest: String,
}
fn read_pair(unit: &Path) -> Result<Pair> {
    bundle::plain(unit)?;
    let path = unit.join("pair.json");
    bundle::plain(&path)?;
    if fs::metadata(&path).map_err(|_| BROKEN)?.len() > 2048 {
        return Err(BROKEN.into());
    }
    let p: Pair =
        serde_json::from_slice(&fs::read(path).map_err(|_| BROKEN)?).map_err(|_| BROKEN)?;
    if version(&p.old_version)? >= version(&p.new_version)?
        || !bundle::is_digest(&p.old_manifest)
        || !bundle::is_digest(&p.new_manifest)
    {
        return Err(BROKEN.into());
    }
    Ok(p)
}
fn active(root: &Path, store: &Path) -> Result<Option<(PathBuf, Pair)>> {
    let Some(unit) = root.parent() else {
        return Ok(None);
    };
    if unit.parent() != Some(store) || root != unit.join("current") {
        return Ok(None);
    }
    if !unit
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(bundle::is_digest)
    {
        return Ok(None);
    }
    let p = read_pair(unit)?;
    if p.new_version != VERSION || p.new_manifest != bundle::hash(&root.join("SHA256SUMS.txt"))? {
        return Err(BROKEN.into());
    }
    Ok(Some((unit.to_owned(), p)))
}
fn check_copy(dir: &Path, v: &str, sha: &str) -> Result<()> {
    if bundle::verify(dir, v)? != sha {
        return Err(BROKEN.into());
    }
    Ok(())
}
fn copy_backup(root: &Path, old: &Path, v: &str) -> Result<String> {
    let expected = bundle::verify(root, v)?;
    let manifest = Manifest::load(root)?;
    fs::create_dir(old).map_err(|_| DISK)?;
    for name in manifest
        .0
        .keys()
        .map(String::as_str)
        .chain(["SHA256SUMS.txt"])
    {
        let target = old.join(name);
        fs::create_dir_all(target.parent().ok_or(DISK)?).map_err(|_| DISK)?;
        fs::copy(root.join(name), target).map_err(|_| DISK)?;
    }
    check_copy(old, v, &expected)?;
    Ok(expected)
}
fn prepare(
    source: &Path,
    old_version: &str,
    release: &Release,
    archive: &Path,
    staging: &Path,
    unit: &Path,
) -> Result<()> {
    if version(&release.version)? <= version(old_version)? {
        return Err("只能安装更高的正式版".into());
    }
    if fs::metadata(archive).map_err(|_| DISK)?.len() != release.size
        || bundle::hash(archive)? != release.digest
    {
        return Err("安装包与 GitHub 摘要不一致，已停止安装".into());
    }
    fs::create_dir(staging).map_err(|_| DISK)?;
    let new_manifest = bundle::extract(archive, &staging.join("current"), &release.version)?;
    let old_manifest = copy_backup(source, &staging.join("previous"), old_version)?;
    let pair = Pair {
        new_version: release.version.clone(),
        new_manifest,
        old_version: old_version.into(),
        old_manifest,
    };
    fs::write(
        staging.join("pair.json"),
        serde_json::to_vec(&pair).map_err(|_| DISK)?,
    )
    .map_err(|_| DISK)?;
    if unit.exists() {
        return Err(RECHECK.into());
    }
    fs::rename(staging, unit).map_err(|_| DISK)?;
    Ok(())
}
fn launch(path: &Path) -> Result<()> {
    Command::new(path.join(EXE))
        .current_dir(path)
        .spawn()
        .map_err(|_| "版本文件已就绪，无法打开窗口，请从目录启动")?;
    Ok(())
}
fn install(root: &Path, store: &Path, r: &Release) -> Result<()> {
    if version(&r.version)? <= version(VERSION)? {
        return Err("没有更高的正式版".into());
    }
    fs::create_dir_all(store).map_err(|_| DISK)?;
    bundle::plain(store)?;
    // Never reuse a previous installation by target digest alone. Two sources
    // updating to the same release need different verified rollback copies.
    let mut unit_id = [0; 32];
    getrandom::fill(&mut unit_id).map_err(|_| DISK)?;
    let unit = store.join(bundle::hex(&unit_id));
    {
        let temp = store.join(format!("incoming-{}", local_exec::nonce()?));
        fs::create_dir(&temp).map_err(|_| DISK)?;
        let name = file_name(&r.version);
        let result = (|| {
            local_exec::run(
                gh().args([
                    "release",
                    "download",
                    &format!("agentos-v{}", r.version),
                    "--repo",
                    REPO,
                    "--pattern",
                    &name,
                    "--dir",
                ])
                .arg(&temp),
                vec![],
                360,
                "下载失败，请核对网络与 GitHub 仓库权限",
            )?;
            prepare(
                root,
                VERSION,
                r,
                &temp.join(name),
                &temp.join("stage"),
                &unit,
            )
        })();
        let _ = fs::remove_dir_all(&temp);
        result?;
    }
    let pair = read_pair(&unit)?;
    if pair.new_version != r.version || pair.old_version != VERSION {
        return Err(BROKEN.into());
    }
    let dir = unit.join("current");
    check_copy(&dir, &pair.new_version, &pair.new_manifest)?;
    check_copy(
        &unit.join("previous"),
        &pair.old_version,
        &pair.old_manifest,
    )?;
    launch(&dir)
}

pub fn request(action: &str) -> Result<Value> {
    let mut cached = LATEST.try_lock().map_err(|_| "已有更新操作正在进行")?;
    let root = local_exec::root()?;
    let store = local_exec::storage()?.join("versions");
    let active = active(&root, &store)?;
    let mut installed = active.as_ref().map(|(_, p)| p.new_version.clone());
    let previous = active.as_ref().map(|(_, p)| p.old_version.clone());
    let dir = root.clone();
    let message = match action {
        "status" => "仅显示本机状态，检查更新时才会访问 GitHub",
        "check" => {
            *cached = None;
            let r = latest()?;
            let newer = version(&r.version)? > version(VERSION)?;
            *cached = Some(r);
            if newer {
                "有新的正式版可用，确认后下载并校验"
            } else {
                "当前没有更高的正式版"
            }
        }
        "install" => {
            let r = cached.as_ref().ok_or("请先检查更新")?;
            if &latest()? != r {
                *cached = None;
                return Err(RECHECK.into());
            }
            install(&root, &store, r)?;
            installed = Some(r.version.clone());
            "已校验并打开新版本，可自行关闭当前窗口"
        }
        "rollback" => {
            let (unit, p) = active
                .as_ref()
                .ok_or("当前版本没有经过更新器校验的上一版")?;
            let dir = unit.join("previous");
            check_copy(&dir, &p.old_version, &p.old_manifest)?;
            launch(&dir)?;
            "已验证并启动上一版，当前窗口仍保留"
        }
        "open" => {
            let explorer = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .ok_or(DISK)?
                .join("explorer.exe");
            Command::new(explorer)
                .arg(&dir)
                .spawn()
                .map_err(|_| "无法打开客户端目录")?;
            "已打开当前客户端目录"
        }
        _ => return Err("未知更新操作".into()),
    };
    let available = cached.as_ref().is_some_and(|r| {
        version(&r.version).ok() > version(VERSION).ok() && Some(&r.version) != installed.as_ref()
    });
    Ok(
        json!({"current":VERSION,"latest":cached.as_ref().map(|r|&r.version),"available":available,
        "installed":installed,"previous":previous,"dir":dir,"gh":Path::new(GH).is_file(),"message":message,
        "sha256":cached.as_ref().map(|r|&r.digest)}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn asset() -> Value {
        json!({"tag_name":"agentos-v0.2.10","draft":false,"prerelease":false,"assets":[
        {"name":"AgentOS-MCP-Console-0.2.10.zip","state":"uploaded","size":128,"digest":format!("sha256:{}","f".repeat(64))}]})
    }
    #[test]
    fn only_stable_semver() {
        assert!(version("0.2.10").unwrap() > version("0.2.9").unwrap());
        for bad in [
            "v0.2.9",
            "0.2",
            "00.2.9",
            "0.2.+9",
            "0.2.9-alpha.1",
            "1.2.3/",
            "9.1.2.0",
        ] {
            assert!(version(bad).is_err())
        }
        assert_eq!(parse(&asset()).unwrap().version, "0.2.10");
        for field in ["draft", "prerelease"] {
            let mut a = asset();
            a[field] = json!(true);
            assert!(parse(&a).is_err())
        }
        for field in ["state", "size", "digest", "name"] {
            let mut a = asset();
            a["assets"][0][field] = Value::Null;
            assert!(parse(&a).is_err())
        }
        let mut a = asset();
        a["assets"]
            .as_array_mut()
            .unwrap()
            .push(asset()["assets"][0].clone());
        assert!(parse(&a).is_err())
    }
    fn zip(path: &Path, v: &str, extra: Option<&str>) -> Release {
        use sha2::{Digest, Sha256};
        let mut zip = zip::ZipWriter::new(fs::File::create_new(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        let mut manifest = String::new();
        for name in [
            EXE,
            "WebView2Loader.dll",
            "agentos-pilotd.exe",
            "agentos.exe",
            "agentosd.exe",
            "VERSION",
            "labs/openapi/agentos-openapi-mcp.exe",
            "labs/notion/agentos-notion-mcp.exe",
            crate::business_pack::EXE,
            "labs/observed/observed.cjs",
            "labs/observed/graph.cjs",
            "labs/observed/explore.mjs",
            "labs/observed/node_modules/playwright-core/package.json",
        ] {
            if matches!(
                name,
                "labs/observed/graph.cjs" | "labs/observed/explore.mjs"
            ) && version(v).unwrap() < [0, 5, 4]
            {
                continue;
            }
            if name.starts_with("labs/observed/") && version(v).unwrap() < [0, 5, 0] {
                continue;
            }
            if name == crate::business_pack::EXE && version(v).unwrap() < [0, 4, 6] {
                continue;
            }
            zip.start_file(name, opts).unwrap();
            zip.write_all(v.as_bytes()).unwrap();
            manifest.push_str(&format!(
                "{}  {name}\n",
                bundle::hex(&Sha256::digest(v.as_bytes()))
            ));
        }
        zip.start_file("SHA256SUMS.txt", opts).unwrap();
        zip.write_all(manifest.as_bytes()).unwrap();
        if let Some(entry) = extra {
            zip.start_file(entry, opts).unwrap();
            zip.write_all(b"unlisted").unwrap()
        }
        zip.finish().unwrap();
        Release {
            version: v.into(),
            digest: bundle::hash(path).unwrap(),
            size: path.metadata().unwrap().len(),
        }
    }
    #[test]
    fn side_by_side_and_rollback() {
        check_upgrade("0.2.8");
    }
    #[test]
    fn upgrade_from_042_preserves_original_without_business_exe() {
        check_upgrade("0.4.2");
    }
    #[test]
    fn upgrade_from_046_preserves_its_business_exe_for_rollback() {
        check_upgrade("0.4.6");
    }
    fn check_upgrade(old_version: &str) {
        let base = std::env::temp_dir().join(local_exec::nonce().unwrap());
        fs::create_dir(&base).unwrap();
        let src = base.join("source");
        let old = base.join("a.zip");
        zip(&old, old_version, None);
        bundle::extract(&old, &src, old_version).unwrap();
        let had_business = version(old_version).unwrap() >= [0, 4, 6];
        assert_eq!(src.join(crate::business_pack::EXE).exists(), had_business);
        fs::write(src.join("personal.json"), "private").unwrap();
        let new = base.join("b.zip");
        let r = zip(&new, VERSION, None);
        let unit = base.join(&r.digest);
        let staging = base.join("staging");
        let mut bad = r.clone();
        bad.digest = "0".repeat(64);
        assert!(prepare(&src, old_version, &bad, &new, &staging, &unit).is_err());
        assert!(!unit.exists());
        assert!(prepare(&src, VERSION, &r, &new, &staging, &unit).is_err());
        prepare(&src, old_version, &r, &new, &staging, &unit).unwrap();
        let (_, p) = active(&unit.join("current"), &base).unwrap().unwrap();
        assert_eq!(p.old_version, old_version);
        let current = unit.join("current");
        check_copy(&current, VERSION, &p.new_manifest).unwrap();
        let mut incomplete = Manifest::load(&current).unwrap();
        assert!(incomplete.0.remove(crate::business_pack::EXE).is_some());
        assert!(incomplete.verify(&current, VERSION).is_err());
        let previous = unit.join("previous");
        let companion = previous.join(crate::business_pack::EXE);
        assert_eq!(companion.exists(), had_business);
        if had_business {
            assert_eq!(fs::read(companion).unwrap(), old_version.as_bytes());
        }
        assert!(!previous.join("personal.json").exists());
        assert!(src.join("personal.json").exists());
        check_copy(&previous, &p.old_version, &p.old_manifest).unwrap();
        fs::write(previous.join(EXE), b"edited").unwrap();
        assert!(check_copy(&previous, &p.old_version, &p.old_manifest).is_err());
        bundle::verify(&src, old_version).unwrap();
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn reject_unlisted_and_traversal() {
        for extra in [
            "rogue.dll",
            "../outside",
            "agentos-STUDIO.EXE",
            "bad:stream",
        ] {
            let base = std::env::temp_dir().join(local_exec::nonce().unwrap());
            fs::create_dir(&base).unwrap();
            let path = base.join("test.zip");
            zip(&path, VERSION, Some(extra));
            assert!(bundle::extract(&path, &base.join("out"), VERSION).is_err());
            assert!(!base.join("outside").exists());
            fs::remove_dir_all(base).unwrap();
        }
    }
    #[test]
    #[ignore = "requires the final distribution zip and expected sha256"]
    fn packaged_upgrade() {
        let archive = PathBuf::from(std::env::var_os("AGENTOS_TEST_ARCHIVE").unwrap());
        let r = Release {
            version: VERSION.into(),
            digest: std::env::var("AGENTOS_TEST_SHA256").unwrap(),
            size: archive.metadata().unwrap().len(),
        };
        let base = std::env::temp_dir().join(local_exec::nonce().unwrap());
        fs::create_dir(&base).unwrap();
        let source = base.join("synthetic");
        let old = base.join("fixture.zip");
        zip(&old, "0.2.8", None);
        bundle::extract(&old, &source, "0.2.8").unwrap();
        let unit = base.join(&r.digest);
        prepare(&source, "0.2.8", &r, &archive, &base.join("stage"), &unit).unwrap();
        let (_, pair) = active(&unit.join("current"), &base).unwrap().unwrap();
        check_copy(&unit.join("current"), VERSION, &pair.new_manifest).unwrap();
        check_copy(&unit.join("previous"), "0.2.8", &pair.old_manifest).unwrap();
        fs::remove_dir_all(base).unwrap();
    }
}
