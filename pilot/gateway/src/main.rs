mod acp_registry;
mod connections;
mod diagnostics;
mod hosts;
mod mall;
mod provider;
mod secrets;
use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::Response,
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::*,
    service::{RequestContext, ServiceError},
    transport::{
        TokioChildProcess,
        streamable_http_client::{
            StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
        },
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tokio::{process::Command, time::timeout};

const IDENTITIES: &[&str] = &["studio", "codex", "deepseek", "claude"];
const READ: &[&str] = &[
    "runtime.health",
    "acp.list",
    "task.list",
    "task.status",
    "task.events",
    "task.wait",
    "task.result",
    "operation.get",
];
const WRITE: &[&str] = &["task.start", "task.cancel", "operation.reconcile"];
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Pilot,
    Mall,
    MallReliability,
    MallHardening,
}

impl Profile {
    fn from_name(value: &str) -> Result<Self> {
        match value {
            "mall-lab" => Ok(Self::Mall),
            "mall-reliability-024" => Ok(Self::MallReliability),
            "mall-hardening-025" => Ok(Self::MallHardening),
            "pilot" => Ok(Self::Pilot),
            _ => Err("Unknown AGENTOS_GATEWAY_PROFILE".into()),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Pilot => "pilot",
            Self::Mall => "mall-lab",
            Self::MallReliability => "mall-reliability-024",
            Self::MallHardening => "mall-hardening-025",
        }
    }

    fn is_mall(self) -> bool {
        self != Self::Pilot
    }

    fn mall_version(self) -> &'static str {
        match self {
            Self::Mall => "0.2.3",
            Self::MallReliability => "0.2.4",
            Self::MallHardening => "0.2.5",
            Self::Pilot => unreachable!("a pilot profile cannot activate Mall ACPs"),
        }
    }

    fn base(self) -> Result<PathBuf> {
        let local = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?);
        Ok(match self {
            Self::Pilot => local.join("AgentOS-Studio-Pilot"),
            Self::Mall => local.join("AgentOS-Discovery-Lab").join("mall-gateway"),
            Self::MallReliability => local.join("AgentOS-Discovery-Lab").join("mall-reliability-gateway-024"),
            Self::MallHardening => local.join("AgentOS-Discovery-Lab").join("mall-hardening-gateway-025"),
        })
    }

    fn socket(self) -> &'static str {
        match self {
            Self::Pilot => "127.0.0.1:8765",
            Self::Mall => "127.0.0.1:18765",
            Self::MallReliability => "127.0.0.1:18766",
            Self::MallHardening => "127.0.0.1:18767",
        }
    }

    fn local_host(self) -> &'static str {
        match self {
            Self::Pilot => "localhost:8765",
            Self::Mall => "localhost:18765",
            Self::MallReliability => "localhost:18766",
            Self::MallHardening => "localhost:18767",
        }
    }

    fn origin(self) -> &'static str {
        match self {
            Self::Pilot => "http://127.0.0.1:8765",
            Self::Mall => "http://127.0.0.1:18765",
            Self::MallReliability => "http://127.0.0.1:18766",
            Self::MallHardening => "http://127.0.0.1:18767",
        }
    }

    fn url(self) -> &'static str {
        match self {
            Self::Pilot => "http://127.0.0.1:8765/mcp",
            Self::Mall => "http://127.0.0.1:18765/mcp",
            Self::MallReliability => "http://127.0.0.1:18766/mcp",
            Self::MallHardening => "http://127.0.0.1:18767/mcp",
        }
    }
}
fn token(dir: &Path, id: &str) -> Result<String> {
    secrets::load(dir, id)
}
fn principal(dir: &Path, headers: &HeaderMap) -> Option<&'static str> {
    let token_value = headers
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")?;
    if token_value.len() != 64 {
        return None;
    }
    IDENTITIES.iter().copied().find(|id| {
        token(dir, id)
            .is_ok_and(|expected| bool::from(expected.as_bytes().ct_eq(token_value.as_bytes())))
    })
}
fn policy(dir: &Path, id: &str, name: &str) -> bool {
    if READ.contains(&name) {
        return true;
    }
    WRITE.contains(&name) && allow_writes(dir, id)
}
fn allow_writes(dir: &Path, id: &str) -> bool {
    fs::read(dir.join("policy.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|v| v[id] == true)
}
async fn protect(
    State(gateway): State<Gateway>,
    mut req: Request<Body>,
    next: Next,
) -> std::result::Result<Response, StatusCode> {
    if req
        .headers()
        .get("origin")
        .is_some_and(|v| v != gateway.profile.origin())
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if req
        .headers()
        .get("host")
        .is_some_and(|v| v != gateway.profile.socket() && v != gateway.profile.local_host())
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let host = principal(&gateway.dir, req.headers()).ok_or(StatusCode::UNAUTHORIZED)?;
    req.extensions_mut().insert(Identity(host));
    Ok(next.run(req).await)
}

#[derive(Clone, Copy)]
struct Identity(&'static str);
fn actor(ctx: &RequestContext<RoleServer>) -> &'static str {
    ctx.extensions
        .get::<axum::http::request::Parts>()
        .and_then(|p| p.extensions.get::<Identity>())
        .map(|i| i.0)
        .unwrap_or("unknown")
}
fn wsl() -> Command {
    let sys = PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()));
    let mut cmd = Command::new(sys.join("System32").join("wsl.exe"));
    cmd.creation_flags(0x08000000).kill_on_drop(true).args([
        "-d",
        "AgentOS-Debian-Pilot",
        "-u",
        "agentos",
        "--",
    ]);
    cmd
}
fn transport(id: &str, write: bool) -> std::io::Result<TokioChildProcess> {
    let mut cmd = wsl();
    cmd.args([
        "/usr/bin/env",
        &format!("AGENTOS_PILOT_ACTOR={id}"),
        if write {
            "AGENTOS_PILOT_WRITE=1"
        } else {
            "AGENTOS_PILOT_WRITE=0"
        },
        "/opt/agentos/current/agentos-core",
    ])
    .stderr(Stdio::null());
    TokioChildProcess::new(cmd)
}
#[derive(Clone)]
struct Gateway {
    dir: Arc<PathBuf>,
    profile: Profile,
    core: fn(&str, bool) -> std::io::Result<TokioChildProcess>,
}
fn audit(dir: &Path, actor: &str, tool: &str, ok: bool, since: Instant) {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("audit.jsonl"))
    {
        let _ = writeln!(
            file,
            "{}",
            json!({"at":at,"host":actor,"tool":tool,"ok":ok,"ms":since.elapsed().as_millis()})
        );
    }
}
fn service_error() -> ErrorData {
    ErrorData::internal_error("Runtime unavailable or deadline exceeded", None)
}
fn complete(mut result: CallToolResult) -> CallToolResult {
    result.result_type.get_or_insert(ResultType::COMPLETE);
    result
}
impl ServerHandler for Gateway {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
    async fn list_tools(
        &self,
        p: Option<PaginatedRequestParams>,
        ctx: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        let who = actor(&ctx);
        if who == "unknown" {
            return Err(ErrorData::invalid_request(
                "Missing authenticated caller",
                None,
            ));
        }
        if self.profile.is_mall() {
            let started = Instant::now();
            let result = mall::list(&self.dir, self.profile, who, allow_writes(&self.dir, who)).await;
            audit(&self.dir, who, "tools/list", result.is_ok(), started);
            return result;
        }
        let first_page = p.as_ref().is_none_or(|params| params.cursor.is_none());
        let local_diagnostics = first_page && diagnostics::allowed(who);
        let started = Instant::now();
        let result = timeout(Duration::from_secs(20), async {
            let c =
                ().serve((self.core)(who, false).map_err(|_| service_error())?)
                    .await
                    .map_err(|_| service_error())?;
            let mut list = c.list_tools(p).await.map_err(|_| service_error())?;
            list.result_type.get_or_insert(ResultType::COMPLETE);
            list.tools.retain(|t| policy(&self.dir, who, &t.name));
            {
                let rows = connections::read(&self.dir).unwrap_or_default();
                for row in rows
                    .into_iter()
                    .filter(|row| !row.exports.is_empty())
                    .take(4)
                {
                    let Ok(transport) = connections::transport(&row) else {
                        continue;
                    };
                    if let Ok(Ok(mut other)) = timeout(Duration::from_secs(3), async {
                        let c = ().serve(transport).await.map_err(|_| service_error())?;
                        let data = c.list_tools(None).await.map_err(|_| service_error());
                        let _ = c.cancel().await;
                        data
                    })
                    .await
                    {
                        other
                            .tools
                            .retain(|t| row.exports.iter().any(|n| n == t.name.as_ref()));
                        for t in &mut other.tools {
                            t.name = format!("external.{}.{}", row.id, t.name).into();
                        }
                        list.tools.extend(other.tools);
                    }
                }
            }
            let _ = c.cancel().await;
            Ok(list)
        })
        .await
        .unwrap_or_else(|_| Err(service_error()));
        audit(&self.dir, who, "tools/list", result.is_ok(), started);
        if !local_diagnostics {
            return result;
        }
        // Keep local diagnostics available when the WSL runtime is down.
        let mut list = result.unwrap_or_else(|_| ListToolsResult::with_all_items(Vec::new()));
        list.tools.push(diagnostics::tool());
        Ok(list)
    }
    async fn call_tool(
        &self,
        req: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let who = actor(&ctx);
        let name = req.name.to_string();
        let started = Instant::now();
        if self.profile.is_mall() {
            let result = mall::call(&self.dir, self.profile, who, allow_writes(&self.dir, who), req).await;
            audit(
                &self.dir,
                who,
                &name.chars().take(128).collect::<String>(),
                result.as_ref().is_ok_and(|r| r.is_error != Some(true)),
                started,
            );
            return result.map(Into::into);
        }
        if name == diagnostics::NAME {
            let result = diagnostics::call(&self.dir, who, req);
            audit(
                &self.dir,
                who,
                diagnostics::NAME,
                result.as_ref().is_ok_and(|r| r.is_error != Some(true)),
                started,
            );
            return result.map(Into::into);
        }
        if who != "unknown"
            && let Some((id, tool)) = name
                .strip_prefix("external.")
                .and_then(|s| s.split_once('.'))
        {
            let row = connections::read(&self.dir)
                .ok()
                .and_then(|rows| {
                    rows.into_iter()
                        .find(|r| r.id == id && r.exports.iter().any(|x| x == tool))
                })
                .ok_or_else(|| ErrorData::invalid_params("Upstream tool not allowlisted", None))?;
            let mut req = req;
            req.name = tool.to_owned().into();
            let transport = connections::transport(&row).map_err(|_| service_error())?;
            let result = timeout(Duration::from_secs(15), async {
                let c = ().serve(transport).await.map_err(|_| service_error())?;
                let result = c
                    .call_tool(req)
                    .await
                    .map(complete)
                    .map_err(|_| service_error());
                let _ = c.cancel().await;
                result
            })
            .await
            .unwrap_or_else(|_| Err(service_error()));
            audit(
                &self.dir,
                who,
                &name,
                result.as_ref().is_ok_and(|r| r.is_error != Some(true)),
                started,
            );
            return result.map(Into::into);
        }
        if who == "unknown" || !policy(&self.dir, who, &name) {
            audit(
                &self.dir,
                who,
                &name.chars().take(128).collect::<String>(),
                false,
                started,
            );
            return Err(ErrorData::invalid_params(
                "Tool denied by Gateway allowlist",
                None,
            ));
        }
        let result = timeout(Duration::from_secs(23), async {
            let c =
                ().serve(
                    (self.core)(who, WRITE.contains(&name.as_str())).map_err(|_| service_error())?,
                )
                .await
                .map_err(|_| service_error())?;
            let deadline = Instant::now() + Duration::from_secs(8);
            let result = loop {
                let response = c.call_tool(req.clone()).await.map(complete).map_err(|_| service_error());
                let should_poll = name == "task.wait" && Instant::now() < deadline &&
                    response.as_ref().ok().and_then(|r| r.structured_content.as_ref())
                    .and_then(|v| v["result"]["state"].as_str())
                    .is_some_and(|s| matches!(s, "CREATED" | "ACCEPTED" | "RUNNING" | "VERIFYING" | "WAITING"));
                if !should_poll { break response; }
                tokio::select! {
                    _ = ctx.ct.cancelled() => break Err(ErrorData::internal_error("Wait cancelled",None)),
                    _ = tokio::time::sleep(Duration::from_millis(250)) => {}
                }
            };
            let _ = c.cancel().await;
            result
        })
        .await
        .unwrap_or_else(|_| Err(service_error()));
        audit(
            &self.dir,
            who,
            &name,
            result
                .as_ref()
                .is_ok_and(|r| serde_json::to_value(r).is_ok_and(|v| v["isError"] != true)),
            started,
        );
        result.map(Into::into)
    }
}

fn router(gateway: Gateway) -> Router {
    let factory = gateway.clone();
    let service = StreamableHttpService::new(
        move || Ok(factory.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_max_request_body_bytes(128 * 1024),
    );
    Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(gateway, protect))
}

async fn serve(dir: PathBuf, profile: Profile) -> Result<()> {
    for id in IDENTITIES {
        secrets::create(&dir, id)?;
    }
    let listener = tokio::net::TcpListener::bind(profile.socket()).await?;
    let gateway = Gateway {
        dir: Arc::new(dir),
        profile,
        core: transport,
    };
    let app = router(gateway.clone());
    if profile == Profile::Pilot {
        let enabled = gateway.dir.join("worker.enabled");
        fs::write(&enabled, b"1")?;
        tokio::spawn(async move {
            loop {
                if !enabled.is_file() {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                let mut worker = wsl();
                let _ = worker
                    .args(["/opt/agentos/current/agentos-core", "--worker"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }
    axum::serve(listener, app).await?;
    Ok(())
}
async fn client(request: &str, mode: &str, dir: &Path, profile: Profile) -> Result<Value> {
    let p: Value = serde_json::from_str(request)?;
    if profile.is_mall() && mode != "http" {
        return Err("Mall lab clients must use the authenticated loopback Gateway".into());
    }
    if mode == "external" {
        let id = p["server"]
            .as_str()
            .ok_or("choose an upstream connection")?;
        let row = connections::read(dir)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or("unknown upstream connection")?;
        let transport = connections::transport(&row)?;
        return query(().serve(transport).await?, p).await;
    }
    let c = if mode == "stdio" {
        ().serve(transport("studio", false)?).await?
    } else {
        let config =
            StreamableHttpClientTransportConfig::with_uri(profile.url()).auth_header(token(dir, "studio")?);
        let t = StreamableHttpClientTransport::from_config(config);
        return query(().serve(t).await?, p).await;
    };
    query(c, p).await
}
async fn query(c: rmcp::service::RunningService<rmcp::RoleClient, ()>, p: Value) -> Result<Value> {
    let result:Result<Value>=async {
        if p["action"]=="call"{
            let req=serde_json::from_value::<CallToolRequestParams>(json!({"name":p["tool"],"arguments":p["arguments"].as_object().cloned().unwrap_or_default()}))?;
            return Ok(serde_json::to_value(c.call_tool(req).await?)?);
        }
        let info=c.peer_info().ok_or("missing serverInfo")?;
        let resources=if info.capabilities.resources.is_some(){serde_json::to_value(c.list_all_resources().await?)?}else{Value::Null};
        let templates=if info.capabilities.resources.is_some(){serde_json::to_value(c.list_all_resource_templates().await?)?}else{Value::Null};
        let prompts=if info.capabilities.prompts.is_some(){serde_json::to_value(c.list_all_prompts().await?)?}else{Value::Null};
        Ok(json!({"server":info,"tools":c.list_all_tools().await?,"resources":resources,"resourceTemplates":templates,"prompts":prompts}))
    }.await;
    let _ = c.cancel().await;
    result
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    fs::rename(temp, path)?;
    Ok(())
}
#[derive(Clone)]
struct Relay {
    dir: PathBuf,
    id: String,
    profile: Profile,
}
impl Relay {
    async fn connect(&self) -> Result<rmcp::service::RunningService<rmcp::RoleClient, ()>> {
        let opts = StreamableHttpClientTransportConfig::with_uri(self.profile.url())
            .auth_header(token(&self.dir, &self.id)?);
        Ok(
            ().serve(StreamableHttpClientTransport::from_config(opts))
                .await?,
        )
    }

    fn upstream_error(&self, error: ServiceError) -> ErrorData {
        if self.profile.is_mall() && let ServiceError::McpError(error) = error {
            return error;
        }
        service_error()
    }
}
impl ServerHandler for Relay {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
    async fn list_tools(
        &self,
        p: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        let c = self.connect().await.map_err(|_| service_error())?;
        let reply = c
            .list_tools(p)
            .await
            .map(|mut list| {
                list.result_type.get_or_insert(ResultType::COMPLETE);
                list
            })
            .map_err(|error| self.upstream_error(error));
        let _ = c.cancel().await;
        reply
    }
    async fn call_tool(
        &self,
        r: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let c = self.connect().await.map_err(|_| service_error())?;
        let reply = c
            .call_tool(r)
            .await
            .map(complete)
            .map(Into::into)
            .map_err(|error| self.upstream_error(error));
        let _ = c.cancel().await;
        reply
    }
}
fn startup_status(profile: Profile, tools: &[Value]) -> Value {
    let diagnostics_only = profile == Profile::Pilot
        && tools.len() == 1
        && tools[0]["name"] == diagnostics::NAME;
    let state = if diagnostics_only { "diagnostics_only" } else { "ready" };
    json!({"state":state, "gateway":profile.url(), "tools":tools.len()})
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut a: Vec<String> = env::args().skip(1).collect();
    let profile = if matches!(a.as_slice(), [cmd, _, flag] if cmd == "relay" && matches!(flag.as_str(), "mall-lab" | "mall-reliability-024" | "mall-hardening-025")) {
        Profile::from_name(&a.pop().expect("explicit relay profile"))?
    } else {
        let name = env::var("AGENTOS_GATEWAY_PROFILE").or_else(|error| match error {
            env::VarError::NotPresent => Ok("pilot".to_owned()),
            _ => Err(error),
        })?;
        Profile::from_name(&name)?
    };
    let dir = profile.base()?;
    fs::create_dir_all(&dir)?;
    let out = match a.as_slice() {
        [cmd] if cmd == "serve" => return serve(dir, profile).await,
        [cmd] if cmd == "gateway-start" => {
            let connected = tokio::net::TcpStream::connect(profile.socket())
                .await
                .is_ok();
            if !connected {
                let mut c = Command::new(env::current_exe()?);
                c.creation_flags(0x08000200)
                    .arg("serve")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(
                        OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(dir.join("gateway-errors.log"))?,
                    );
                c.spawn()?;
                for _ in 0..30 {
                    if tokio::net::TcpStream::connect(profile.socket())
                        .await
                        .is_ok()
                    {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            let deadline = if profile.is_mall() { 50 } else { 25 };
            let result = timeout(
                Duration::from_secs(deadline),
                client(r#"{"action":"list"}"#, "http", &dir, profile),
            )
            .await??;
            let tools = result["tools"].as_array().ok_or("Missing Gateway tool inventory")?;
            startup_status(profile, tools)
        }
        [cmd, key, approval] if cmd == "mall-acp-trust" && approval == "--approve-isolated-lab" && profile == Profile::MallHardening => {
            acp_registry::trust(&dir,Path::new(key))?
        }
        [cmd, package] if cmd == "mall-acp-activate" && profile == Profile::MallHardening => {
            acp_registry::activate(&dir,Path::new(package))?
        }
        [cmd] if cmd == "mall-acp-disable" && profile == Profile::MallHardening => {
            acp_registry::disable(&dir)?
        }
        [cmd] if cmd == "mall-acp-rollback" && profile == Profile::MallHardening => {
            acp_registry::rollback(&dir)?
        }
        [cmd, path] if cmd == "mall-acp-install" && profile.is_mall() => {
            if profile == Profile::MallHardening {
                return Err("0.2.5 requires the signed, independently verified ACP activation flow".into());
            }
            mall::install(&dir, profile, Path::new(path))?
        }
        [cmd] if cmd == "providers" => provider::inventory().await,
        [cmd] if cmd == "connections" && profile == Profile::Pilot => serde_json::to_value(connections::read(&dir)?)?,
        [cmd, action, data] if cmd == "connection" && profile == Profile::Pilot => connections::manage(&dir, action, data)?,
        [cmd, host, action] if cmd == "profile" => hosts::manage(&dir, profile, host, action)?,
        [cmd, host, action] if cmd == "profile-user" && profile == Profile::Pilot => hosts::manage_user(host, action)?,
        [cmd, host] if cmd == "profile-test" && ["codex", "deepseek", "claude"].contains(&host.as_str()) => {
            let probe = Relay { dir: dir.clone(), id: host.clone(), profile };
            timeout(Duration::from_secs(25), query(probe.connect().await?,
                json!({"action":"call","tool":"runtime.health","arguments":{}}))).await??
        }
        [cmd, id] if cmd == "relay" && ["deepseek", "claude", "codex"].contains(&id.as_str()) => {
            Relay {
                dir,
                id: id.clone(),
                profile,
            }
            .serve(rmcp::transport::stdio())
            .await?
            .waiting()
            .await?;
            return Ok(());
        }
        [cmd, request, mode] if cmd == "client" => {
            let deadline = if profile.is_mall() { 50 } else { 30 };
            timeout(Duration::from_secs(deadline), client(request, mode, &dir, profile)).await??
        }
        [cmd] if cmd == "audit" => {
            let s = fs::read_to_string(dir.join("audit.jsonl")).unwrap_or_default();
            json!(
                s.lines()
                    .rev()
                    .take(100)
                    .filter_map(|x| serde_json::from_str::<Value>(x).ok())
                    .collect::<Vec<_>>()
            )
        }
        [cmd] if cmd == "policy" => fs::read(dir.join("policy.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(json!({})),
        [cmd, id, value]
            if cmd == "permission"
                && IDENTITIES.contains(&id.as_str())
                && matches!(value.as_str(), "enable" | "disable") =>
        {
            let path = dir.join("policy.json");
            let mut obj = fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .unwrap_or(json!({}));
            obj[id] = json!(value == "enable");
            atomic(&path, &serde_json::to_vec_pretty(&obj)?)?;
            obj
        }
        [cmd, id, exe, args @ ..] if cmd == "with-host" && IDENTITIES.contains(&id.as_str()) => {
            let secret = token(&dir, id)?;
            let status = Command::new(exe)
                .args(args)
                .env(format!("AGENTOS_{}_TOKEN", id.to_uppercase()), secret)
                .status()
                .await?;
            std::process::exit(status.code().unwrap_or(1));
        }
        _ => return Err("Unsupported gateway operation".into()),
    };
    println!("{out}");
    Ok(())
}
