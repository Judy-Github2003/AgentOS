use crate::{IDENTITIES, Profile, Result, atomic, complete, service_error};
use rmcp::{ErrorData, ServiceExt, model::*, transport::TokioChildProcess};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{process::Command, time::timeout};

const ACP_ID: &str = "macrozheng.mall";
const ADAPTER: &str = "agentos-mall-adapter.exe";
const MANIFEST_LIMIT: u64 = 128 * 1024;
const EVIDENCE_LIMIT: u64 = 16 * 1024 * 1024;
const ADAPTER_LIMIT: u64 = 128 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(45);

const READ_ONLY: &[&str] = &[
    "mall.admin.order.get",
    "mall.admin.product.get",
    "mall.customer.order.get",
    "mall.customer.product.get",
    "mall.order.verify",
    "mall.operation.get",
    "mall.operation.status",
];

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TargetCommits {
    backend: String,
    admin: String,
    storefront: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ToolPermission {
    name: String,
    mutating: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    id: String,
    version: String,
    target_commits: TargetCommits,
    adapter_sha256: String,
    evidence_file: String,
    evidence_sha256: String,
    tools: Vec<ToolPermission>,
    #[serde(skip)]
    schemas: Option<HashMap<String,Value>>,
}

impl Manifest {
    fn validate(&self, profile: Profile) -> Result<()> {
        if self.id != ACP_ID
            || self.version != profile.mall_version()
            || self.target_commits.backend != "dcaa93b3150352e5044708d7211b5bed0af4509f"
            || self.target_commits.admin != "81fc17e5a19f452bd854b106a9d59fa1ed5c7eac"
            || self.target_commits.storefront != "b1eb3cde1d74fbf62e72195bafd9322c8149f4c8"
        {
            return Err("Mall ACP does not match the pinned trial version".into());
        }
        if !is_digest(&self.adapter_sha256) || !is_digest(&self.evidence_sha256) {
            return Err(
                "Mall ACP requires a SHA-256 digest for the adapter and discovery report".into(),
            );
        }
        let file = Path::new(&self.evidence_file);
        if file.file_name().and_then(|name| name.to_str()) != Some(&self.evidence_file)
            || !self.evidence_file.ends_with(".md")
            || self.evidence_file.len() > 96
            || !self
                .evidence_file
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
        {
            return Err(
                "Mall ACP discovery evidence must be a Markdown file next to the manifest".into(),
            );
        }

        let mut names = HashSet::new();
        if self.tools.is_empty()
            || self.tools.len() > 32
            || !self.tools.iter().all(|tool| {
                tool.name.len() <= 64
                    && tool.name.split('.').next() == Some("mall")
                    && tool.name.split('.').count() >= 3
                    && tool.name.split('.').all(|segment| {
                        !segment.is_empty()
                            && segment.bytes().all(|byte| {
                                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                            })
                    })
                    && names.insert(tool.name.as_str())
                    && (tool.mutating || READ_ONLY.contains(&tool.name.as_str()))
            })
        {
            return Err(
                "Mall ACP has duplicate, invalid, or incorrectly classified tool permissions"
                    .into(),
            );
        }
        Ok(())
    }

    fn contract(&self) -> Value {
        json!({
            "id": self.id,
            "version": self.version,
            "targetCommits": self.target_commits,
            "adapterSha256": self.adapter_sha256,
            "evidenceSha256": self.evidence_sha256,
            "license": "Apache-2.0",
            "sources": {
                "backend": "https://github.com/macrozheng/mall",
                "admin": "https://github.com/macrozheng/mall-admin-web",
                "storefront": "https://github.com/macrozheng/mall-app-web"
            }
        })
    }
}

fn is_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn bounded_file(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut content)?;
    if content.len() as u64 > limit {
        return Err(io::Error::other("Mall ACP file exceeds its size limit"));
    }
    Ok(content)
}

pub(super) fn adapter_path(expected: &str) -> Result<PathBuf> {
    let gateway = env::current_exe()?;
    let path = gateway.with_file_name(ADAPTER);
    let mut file = File::open(&path)?;
    let mut sha = Sha256::new();
    let mut remaining = ADAPTER_LIMIT;
    let mut buffer = [0u8; 32 * 1024];
    loop {
        let bytes = file.read(&mut buffer)?;
        if bytes == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(bytes as u64)
            .ok_or("Mall Adapter exceeds the size limit")?;
        sha.update(&buffer[..bytes]);
    }
    if !hex::encode(sha.finalize()).eq_ignore_ascii_case(expected) {
        return Err("Mall Adapter SHA-256 mismatch".into());
    }
    Ok(path)
}

fn activation(dir: &Path) -> PathBuf {
    dir.join("acp").join("mall-acp.json")
}

fn trusted_evidence(dir: &Path, sha256: &str) -> PathBuf {
    dir.join("acp")
        .join(format!("discovery-{}.md", sha256.to_ascii_lowercase()))
}

fn active(dir: &Path, profile: Profile) -> Result<Option<Manifest>> {
    if profile == Profile::MallHardening {
        let Some((raw, tools)) = crate::acp_registry::verified_runtime(dir)? else { return Ok(None); };
        let mut manifest: Manifest = serde_json::from_slice(&raw)?;
        manifest.validate(profile)?;
        let mut schemas = HashMap::new();
        for tool in tools.as_array().ok_or("Invalid signed tool list")? {
            let name = tool["name"].as_str().ok_or("Invalid signed tool name")?;
            schemas.insert(name.to_owned(), tool["inputSchema"].clone());
        }
        manifest.schemas = Some(schemas);
        return Ok(Some(manifest));
    }
    let bytes = match bounded_file(&activation(dir), MANIFEST_LIMIT) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    manifest.validate(profile)?;
    let evidence = bounded_file(
        &trusted_evidence(dir, &manifest.evidence_sha256),
        EVIDENCE_LIMIT,
    )?;
    if !hex::encode(Sha256::digest(&evidence)).eq_ignore_ascii_case(&manifest.evidence_sha256) {
        return Err("Activated Mall discovery evidence no longer matches its SHA-256".into());
    }
    Ok(Some(manifest))
}

pub(super) fn install(dir: &Path, profile: Profile, input: &Path) -> Result<Value> {
    let input = input.canonicalize()?;
    let bytes = bounded_file(&input, MANIFEST_LIMIT)?;
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    manifest.validate(profile)?;
    adapter_path(&manifest.adapter_sha256)?;

    let parent = input
        .parent()
        .ok_or("Could not resolve the Mall ACP manifest directory")?;
    let evidence_path = parent.join(&manifest.evidence_file).canonicalize()?;
    if evidence_path.parent() != Some(parent) {
        return Err("Mall ACP evidence points outside the manifest directory".into());
    }
    let evidence = bounded_file(&evidence_path, EVIDENCE_LIMIT)?;
    if evidence.is_empty()
        || !hex::encode(Sha256::digest(&evidence)).eq_ignore_ascii_case(&manifest.evidence_sha256)
    {
        return Err("Mall discovery evidence SHA-256 mismatch or empty report".into());
    }

    fs::create_dir_all(dir.join("acp"))?;
    atomic(&trusted_evidence(dir, &manifest.evidence_sha256), &evidence)?;
    atomic(&activation(dir), &serde_json::to_vec_pretty(&manifest)?)?;
    Ok(json!({"state": "active", "acp": manifest.contract(), "tools": manifest.tools}))
}

fn adapter(
    dir: &Path,
    actor: &str,
    write_allowed: bool,
    manifest: &Manifest,
) -> Result<TokioChildProcess> {
    let config = dir.join("mall-config.json");
    if !config.is_file() {
        return Err("Private Mall lab configuration is unavailable".into());
    }
    if manifest.version == "0.2.5" {
        let raw: Value = serde_json::from_slice(&bounded_file(&config, MANIFEST_LIMIT)?)?;
        if raw["admin_base"] != "http://127.0.0.1:18867/api/" ||
           raw["store_base"] != "http://127.0.0.1:18868/api/" {
            return Err("The 0.2.5 activation is restricted to the fresh isolated Mall carrier".into());
        }
    }
    let mut command = Command::new(adapter_path(&manifest.adapter_sha256)?);
    command
        .creation_flags(0x08000000)
        .kill_on_drop(true)
        .arg("--stdio")
        .env("AGENTOS_MALL_ACTOR", actor)
        .env("AGENTOS_MALL_WRITE", if write_allowed { "1" } else { "0" })
        .env("AGENTOS_MALL_CONFIG", config)
        .stderr(Stdio::null());
    for id in IDENTITIES {
        command.env_remove(format!("AGENTOS_{}_TOKEN", id.to_uppercase()));
    }
    Ok(TokioChildProcess::new(command)?)
}

fn builtin_tools() -> Vec<Tool> {
    let schema = json!({"type":"object","properties":{},"additionalProperties":false});
    let empty = schema.as_object().expect("fixed object schema").clone();
    vec![
        Tool::new(
            "runtime.health",
            "Read the isolated Mall Gateway status",
            empty.clone(),
        ),
        Tool::new(
            "acp.list",
            "Read the verified ACP registration for this lab",
            empty,
        ),
    ]
}

pub(super) async fn list(
    dir: &Path,
    profile: Profile,
    actor: &str,
    write_allowed: bool,
) -> std::result::Result<ListToolsResult, ErrorData> {
    let mut tools = builtin_tools();
    let Some(manifest) = active(dir, profile).map_err(|_| service_error())? else {
        return Ok(ListToolsResult::with_all_items(tools));
    };
    let transport = adapter(dir, actor, write_allowed, &manifest).map_err(|_| service_error())?;
    let result = timeout(DEADLINE, async {
        let client = ().serve(transport).await.map_err(|_| service_error())?;
        let result = client.list_all_tools().await.map_err(|_| service_error());
        let _ = client.cancel().await;
        result
    })
    .await
    .map_err(|_| service_error())??;
    let mut adapter_tools = HashMap::new();
    for tool in result {
        if adapter_tools.insert(tool.name.to_string(), tool).is_some() {
            return Err(service_error());
        }
    }
    for permission in manifest.tools {
        if permission.mutating && !write_allowed {
            continue;
        }
        let tool = adapter_tools
            .remove(&permission.name)
            .ok_or_else(service_error)?;
        if manifest.schemas.as_ref().is_some_and(|schemas| {
            schemas.get(&permission.name) != Some(&Value::Object(tool.input_schema.as_ref().clone()))
        }) { return Err(service_error()); }
        tools.push(tool);
    }
    Ok(ListToolsResult::with_all_items(tools))
}

pub(super) async fn call(
    dir: &Path,
    profile: Profile,
    actor: &str,
    write_allowed: bool,
    request: CallToolRequestParams,
) -> std::result::Result<CallToolResult, ErrorData> {
    if actor == "unknown" {
        return Err(ErrorData::invalid_request(
            "Missing authenticated caller",
            None,
        ));
    }
    let manifest = active(dir, profile).map_err(|_| service_error())?;
    match request.name.as_ref() {
        "runtime.health" => {
            let registered = manifest.is_some();
            return Ok(CallToolResult::structured(json!({
                "ok": true,
                "result": {"version": profile.mall_version(), "profile": profile.name(), "acpRegistered": registered}
            })));
        }
        "acp.list" => {
            let contracts: Vec<_> = manifest.iter().map(Manifest::contract).collect();
            return Ok(CallToolResult::structured(
                json!({"ok": true, "result": contracts}),
            ));
        }
        _ => {}
    }
    let manifest =
        manifest.ok_or_else(|| ErrorData::invalid_params("Mall ACP is not active", None))?;
    let permitted = manifest
        .tools
        .iter()
        .find(|tool| tool.name == request.name)
        .filter(|tool| write_allowed || !tool.mutating)
        .ok_or_else(|| {
            ErrorData::invalid_params("Tool denied by Mall ACP or Host write policy", None)
        })?;

    let transport = adapter(dir, actor, write_allowed, &manifest).map_err(|_| service_error())?;
    let result = timeout(DEADLINE, async {
        let client = ().serve(transport).await.map_err(|_| service_error())?;
        let answer = client
            .call_tool(request)
            .await
            .map(complete)
            .map_err(|_| service_error());
        let _ = client.cancel().await;
        answer
    })
    .await;
    match result {
        Ok(Ok(answer)) => Ok(answer),
        _ if permitted.mutating => Ok(CallToolResult::structured_error(json!({
            "ok": false,
            "code": "UNKNOWN",
            "message": "The adapter response was lost. Reconcile using this operation's original idempotency key before retrying."
        }))),
        _ => Err(service_error()),
    }
}
