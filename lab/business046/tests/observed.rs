//! Synthetic installation. The fixture only reads stdin and reports argv and boolean checks.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const SCRIPT: &str = "labs/observed/observed.cjs";
const PACKAGE: &str = "labs/observed/node_modules/playwright-core/package.json";
const INDEX: &str = "labs/observed/node_modules/playwright-core/index.js";
const STUB: &str = r#"
const env = process.env;
const stdin = require('node:fs').readFileSync(0, 'utf8');
const argv = process.argv.slice(2);
if (argv.includes('force-failure')) process.exit(2);
console.log(JSON.stringify({
  argv, stdin, local: require('playwright-core') === 1,
  login: env.AGENTOS_WEB_USER === 'fixture-user' && env.AGENTOS_WEB_PASSWORD === 'fixture-password',
  clean: !env.NODE_OPTIONS && !env.NODE_PATH
}));
"#;

fn digest(data: &str) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct Install(PathBuf);
impl Install {
    fn new() -> Self {
        let tmp = env::temp_dir().join(format!(
            "agentos dispatch {}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&tmp).unwrap();
        let install = Self(tmp);
        let root = &install.0;
        fs::copy(
            env!("CARGO_BIN_EXE_agentos-business"),
            root.join("business.exe"),
        )
        .unwrap();
        fs::create_dir_all(root.join(PACKAGE).parent().unwrap()).unwrap();
        let mut sums = String::new();
        for (path, data) in [
            (SCRIPT, STUB),
            (PACKAGE, "{}"),
            (INDEX, "module.exports = 1;"),
        ] {
            fs::write(root.join(path), data).unwrap();
            sums.push_str(&format!("{}  {path}\r\n", digest(data)));
        }
        fs::write(root.join("SHA256SUMS.txt"), sums).unwrap();
        install
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(self.0.join("business.exe"));
        cmd.current_dir(&self.0).env_clear();
        for var in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
            if let Some(value) = env::var_os(var) {
                cmd.env(var, value);
            }
        }
        cmd.env("AGENTOS_WEB_USER", "fixture-user")
            .env("AGENTOS_WEB_PASSWORD", "fixture-password")
            .env("NODE_OPTIONS", "--invalid-observer-test-option")
            .env("NODE_PATH", "unexpected-folder");
        cmd
    }

    fn pack(&self, origin: &str) -> String {
        let data = json!({"schema":"agentos.observed.v1","origin":origin}).to_string();
        fs::write(self.0.join("pack"), &data).unwrap();
        digest(&data)
    }

    fn refused(&self, args: &[&str], reason: &str) {
        let output = self.command().args(args).output().unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(error.contains(reason), "expected {reason}, got {error}");
        assert!(!error.contains("fixture-"));
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn observed_pack_requires_both_digest_and_loopback_origin() {
    let install = Install::new();
    let sha = install.pack("http://localhost:8000");
    install.refused(
        &["serve", "--pack", "pack", "--digest", "bad"],
        "digest mismatch",
    );
    install.refused(
        &["serve", "--pack", "pack", "--digest", &sha],
        "loopback only",
    );
    let sha = install.pack("http://127.0.0.1:8000/");
    install.refused(&["serve", "--pack", "pack", "--digest", &sha], "bad port");
}

#[test]
fn modified_missing_duplicate_or_extra_components_fail_closed() {
    let install = Install::new();
    let reject = |reason| {
        install.refused(
            &["observe", "--url", "http://127.0.0.1:8000/", "--out", "new"],
            reason,
        )
    };
    let root = &install.0;
    let sums = root.join("SHA256SUMS.txt");
    let clean = fs::read_to_string(&sums).unwrap();
    fs::remove_file(&sums).unwrap();
    reject("SHA256SUMS");
    fs::write(&sums, clean.repeat(2)).unwrap();
    reject("duplicate");
    fs::write(&sums, clean).unwrap();
    fs::write(root.join(SCRIPT), "throw new Error();").unwrap();
    reject("digest mismatch");
    fs::write(root.join(SCRIPT), STUB).unwrap();
    let shadow = root.join("labs/observed/node_modules/playwright-core.js");
    fs::write(&shadow, "").unwrap();
    reject("unlisted");
    fs::remove_file(shadow).unwrap();
    fs::write(root.join(INDEX), "module.exports = 0;").unwrap();
    reject("digest mismatch");
    fs::remove_file(root.join(INDEX)).unwrap();
    reject("missing observation component");
}

#[test]
#[ignore = "requires system Node.js"]
fn fixed_node_stdio_dispatch_with_synthetic_credentials() {
    let install = Install::new();
    let sha = install.pack("http://127.0.0.1:8000");
    for args in [
        vec![
            "observe",
            "--url",
            "http://127.0.0.1:8000/",
            "--out",
            "trace file",
        ],
        vec![
            "compile",
            "--trace",
            "trace file",
            "--recipe",
            "recipe",
            "--out",
            "next",
        ],
        vec!["serve", "--pack", "pack", "--digest", &sha],
        vec![
            "serve",
            "--pack",
            "pack",
            "--digest",
            &sha,
            "--journal",
            "journal dir",
        ],
    ] {
        let mut child = install
            .command()
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"stdio\n").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result,
            json!({"argv":args,"stdin":"stdio\n","login":true,"clean":true,"local":true})
        );
    }
    install.refused(
        &[
            "serve",
            "--pack",
            "pack",
            "--digest",
            &sha,
            "--journal",
            "force-failure",
        ],
        "observed command failed",
    );
}
