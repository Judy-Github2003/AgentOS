#![forbid(unsafe_code)]
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, model::*, service::RequestContext};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{env, fs, io::Write, path::PathBuf, process::Command, time::Duration};
use uuid::Uuid;
mod discovery;

type R<T> = Result<T, Box<dyn std::error::Error>>;
const NODE: &str = r"C:\Program Files\nodejs\node.exe";
const AUDIT: &[u8] = include_bytes!("../audit.mjs");
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn load(p: &std::path::Path) -> Option<V> {
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}
fn valid_title(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 90
        && s.chars().all(|c| c.is_alphanumeric() || " -_".contains(c))
}
fn allowed(op: &V) -> bool {
    op["method"] == "POST"
        && op["operationId"] == "issueCreateIssue"
        && op["path"] == "/repos/{owner}/{repo}/issues"
        && op["pathParams"] == json!(["owner", "repo"])
        && op["schema"]["required"] == json!(["title"])
        && ["body", "title"]
            .iter()
            .all(|k| op["schema"]["properties"][*k]["type"] == "string")
        && op["responses"]["201"].is_object()
        && op["responses"]["403"].is_object()
}
fn bound(op: &str, req: &str) -> String {
    format!("op={op} request={req}")
}
fn result(status: &str, op: &str, req: &str) -> V {
    json!({"status":status,"operation":op,"request":req,"autoRetry":false})
}
struct Gateway {
    nonce: Uuid,
    root: PathBuf,
    dir: PathBuf,
    ledger: PathBuf,
    name: String,
    repo: String,
    owner: String,
    repo_id: u64,
    endpoint: String,
    grant: String,
    write: bool,
    client: reqwest::Client,
    plan: V,
    schema: V,
}
impl Gateway {
    fn new() -> R<Self> {
        let root = env::current_dir()?;
        let id = env::var("LAB_RUN")?;
        let grant = env::var("LAB_GRANT")?;
        let port: u16 = env::var("LAB_PORT")?.parse()?;
        if !hex(&id, 32) || !hex(&grant, 64) || port < 1024 {
            return Err("invalid session".into());
        }
        let dir = root.join("runtime").join(&id);
        let ev = root.join("evidence").join(&id);
        let selected = load(&ev.join("choice.json")).ok_or("missing discovery")?;
        let metadata = load(&ev.join("repository.json")).ok_or("missing repository")?;
        let raw = fs::read(ev.join("swagger.json"))?;
        let spec: V = serde_json::from_slice(&raw)?;
        let mut derived = discovery::discover(&spec, "create issue")?;
        let sum: String = Sha256::digest(&raw)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        derived["specSha256"] = json!(sum);
        derived["intent"] = json!("create issue");
        if selected != derived {
            return Err("metadata and discovery mismatch".into());
        }
        let owner = format!("lab{}", &id[..8]);
        let repo = format!("board-{}", &id[24..]);
        let repo_id = metadata["id"]
            .as_u64()
            .filter(|x| *x > 0)
            .ok_or("bad repository id")?;
        if !allowed(&selected)
            || spec["basePath"] != "/api/v1"
            || metadata["private"] != true
            || metadata["owner"] != owner
            || metadata["repo"] != repo
            || metadata["hasIssues"] != true
            || metadata["archived"] != false
            || fs::read(root.join("audit.mjs"))? != AUDIT
        {
            return Err("outside allowed scope".into());
        }
        let name = selected["operationId"].as_str().unwrap().to_owned();
        let path = selected["path"]
            .as_str()
            .unwrap()
            .replace("{owner}", &owner)
            .replace("{repo}", &repo);
        let endpoint = format!(
            "http://127.0.0.1:{port}{}{}",
            spec["basePath"].as_str().unwrap(),
            path
        );
        let ledger = dir.join("operations");
        fs::create_dir_all(&ledger)?;
        let write = env::var("LAB_SCOPE")? == "write:issue";
        let plan = json!({"name":name,"owner":owner,"repo":repo,"repositoryId":repo_id,
      "expected":"在指定私有仓库创建一张打开的工单，正文包含操作号和请求号。",
      "exclusions":["不修改代码","不分配人员","不发送邮件","不运行 CI"],
      "permission":"write:issue","grantAllowsWrite":write,"requires":["private","issues enabled","not archived","title","operation"],
      "controls":"仓库和作者由测试环境限定。每个操作号只允许发送一次。回执不明时只读核对。",
      "metadataRequired":selected["schema"]["required"],"advertisedResponses":selected["responses"],
      "source":selected["specSha256"],"successNeeds":"同一仓库、操作号、请求号、标题、作者、状态和工单号的独立核验"});
        let mut title = selected["schema"]["properties"]["title"].clone();
        title["minLength"] = json!(1);
        title["maxLength"] = json!(90);
        title["description"] =
            json!("合成工单标题，只允许字母、汉字、数字、空格、连字符与下划线，首尾无空格");
        let schema = json!({"type":"object","additionalProperties":false,"required":["operation","title"],"properties":{
      "operation":{"type":"string","pattern":"^[0-9a-f]{32}$","description":"业务操作号，同一动作须复用同一编号"},
      "title":title}});
        let client = reqwest::Client::builder()
            .no_proxy()
            .retry(reqwest::retry::never())
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()?;
        Ok(Self {
            nonce: Uuid::new_v4(),
            root,
            dir,
            ledger,
            name,
            repo,
            owner,
            repo_id,
            endpoint,
            grant,
            write,
            client,
            plan,
            schema,
        })
    }
    fn reservation(&self, op: &str) -> PathBuf {
        self.ledger.join(format!("{op}.json"))
    }
    fn lookup(&self, op: &str) -> V {
        let unknown =
            |why: &str| json!({"status":"UNKNOWN","reason":why,"operation":op,"autoRetry":false});
        let Some(entry) = load(&self.reservation(op)) else {
            return unknown("NO_VALID_RESERVATION");
        };
        let req = entry["request"].as_str().unwrap_or("");
        if entry["operation"] != op || !hex(req, 32) || entry["repo"] != self.repo {
            return unknown("RESERVATION_MISMATCH");
        }
        let audit = self.root.join("audit.mjs");
        if fs::read(&audit).ok().as_deref() != Some(AUDIT) {
            return unknown("CHECKER_CHANGED");
        }
        let res = Command::new(NODE)
            .arg("--no-warnings")
            .arg(audit)
            .arg(self.dir.join("data/trial.db"))
            .arg(&self.owner)
            .arg(&self.repo)
            .env_remove("LAB_GRANT")
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .output();
        let Some(snapshot) = res
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| serde_json::from_slice::<V>(&o.stdout).ok())
        else {
            return unknown("AUDIT_UNAVAILABLE");
        };
        if snapshot["readOnly"] != true
            || snapshot["owner"] != self.owner
            || snapshot["repo"] != self.repo
            || snapshot["repoId"] != self.repo_id
        {
            return unknown("WRONG_REPOSITORY");
        }
        let Some(rows) = snapshot["issues"].as_array() else {
            return unknown("NO_ROWS");
        };
        let matched: Vec<_> = rows
            .iter()
            .filter(|r| {
                r["body"]
                    .as_str()
                    .is_some_and(|s| s.starts_with(&format!("op={op} ")))
            })
            .collect();
        if matched.len() != 1 {
            return unknown("NO_UNIQUE_ROW");
        }
        let row = matched[0];
        if row["body"] != bound(op, req)
            || row["title"] != entry["title"]
            || row["closed"] != false
            || row["isPull"] != false
            || row["poster"] != self.owner
            || row["repoId"] != self.repo_id
        {
            return unknown("ROW_MISMATCH");
        }
        json!({"status":"VERIFIED","operation":op,"request":req,"source":"sqlite-read-only","repo":self.repo,
       "id":row["id"],"number":row["index"],"title":row["title"],"poster":row["poster"],"state":"open","autoRetry":false})
    }
    async fn invoke(&self, name: &str, args: &V) -> V {
        let op = args["operation"].as_str().unwrap_or("");
        let invalid =
            |why: &str| json!({"status":"INVALID","reason":why,"sent":false,"autoRetry":false});
        if !hex(op, 32) {
            return invalid("BAD_OPERATION");
        }
        let count = args.as_object().map_or(0, |a| a.len());
        if name == "check_receipt" {
            if count != 1 {
                return invalid("EXTRA_FIELDS");
            }
            return self.lookup(op);
        }
        let title = args["title"].as_str().unwrap_or("");
        if count != 2 + usize::from(args.get("previewId").is_some()) || !valid_title(title) {
            return invalid("TITLE_OR_FIELDS");
        }
        if !self.write {
            return json!({"status":"DENIED_PREFLIGHT","sent":false,"plan":self.plan});
        }
        let dest = self.reservation(op);
        let fingerprint: String = Sha256::digest(
            json!([self.nonce.to_string(), op, title, self.plan])
                .to_string()
                .as_bytes(),
        )
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
        if name == "preview" {
            if count != 2 {
                return invalid("EXTRA_FIELDS");
            }
            if dest.exists() {
                return json!({"status":"ALREADY_RESERVED","sent":false,"operation":op});
            }
            return json!({"status":"READY","sent":false,"previewId":fingerprint,"plan":self.plan,"title":title,"operation":op});
        }
        if name != self.name {
            return invalid("UNAVAILABLE");
        }
        if dest.exists() {
            let old = load(&dest).unwrap_or(V::Null);
            return json!({"status":if old["title"]==title && old["operation"]==op && old["repo"]==self.repo {"DUPLICATE_BLOCKED"}else{"CONFLICT"},"operation":op,"sent":false,"autoRetry":false,"next":"check_receipt"});
        }
        if args["previewId"] != fingerprint {
            return json!({"status":"PREVIEW_REQUIRED","operation":op,"sent":false,"next":"preview"});
        }
        let req = Uuid::new_v4().simple().to_string();
        let record = json!({"request":req,"operation":op,"title":title,"repo":self.repo});
        // Persist the reservation before dispatch. Even a process crash must not trigger another POST.
        match fs::File::create_new(&dest) {
            Ok(mut f) => {
                if f.write_all(record.to_string().as_bytes())
                    .and_then(|_| f.sync_all())
                    .is_err()
                {
                    return invalid("LEDGER_WRITE");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let old = load(&dest).unwrap_or(V::Null);
                return json!({"status":if old["title"]==title && old["operation"]==op && old["repo"]==self.repo {"DUPLICATE_BLOCKED"}else{"CONFLICT"},
         "operation":op,"sent":false,"autoRetry":false,"next":"check_receipt"});
            }
            Err(_) => return invalid("LEDGER_UNAVAILABLE"),
        }
        let body = bound(op, &req);
        let resp = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.grant)
            .header("x-operation-id", op)
            .header("x-request-id", &req)
            .json(&json!({"title":title,"body":body}))
            .send()
            .await;
        let mut res = result("UNKNOWN", op, &req);
        res["next"] = json!("check_receipt");
        if let Ok(r) = resp {
            let code = r.status().as_u16();
            res["http"] = json!(code);
            if code == 403 {
                res["status"] = json!("DENIED_SERVER");
                return res;
            }
            if code == 201
                && let Ok(v) = r.json::<V>().await
                && v["title"] == title
                && v["body"] == body
                && v["user"]["login"] == self.owner
                && v["state"] == "open"
                && ["id", "number"]
                    .iter()
                    .all(|k| v[*k].as_u64().is_some_and(|x| x > 0))
            {
                res["status"] = json!("RECEIVED");
                res["number"] = v["number"].clone();
                res["id"] = v["id"].clone();
            }
        }
        res
    }
}
impl ServerHandler for Gateway {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("agentos-local-action", "0.1.1"))
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut check = self.schema.clone();
        let mut execute = self.schema.clone();
        execute["required"] = json!(["operation", "title", "previewId"]);
        execute["properties"]["previewId"] = json!({"type":"string","pattern":"^[0-9a-f]{64}$","description":"同一会话用相同标题和操作号预览后返回的编号"});
        check["required"] = json!(["operation"]);
        check["properties"].as_object_mut().unwrap().remove("title");
        let extract = |v: &V| v.as_object().unwrap().clone();
        Ok(ListToolsResult::with_all_items(vec![
            Tool::new(
                "preview",
                "预览影响、仓库、写入权限与核验方式。只读。",
                extract(&self.schema),
            ),
            Tool::new(
                self.name.clone(),
                format!(
                    "在 {}/{} 创建工单，需要 write:issue。仅处理合成标题。先用 preview，未收到结果用 check_receipt，不重试。",
                    self.owner, self.repo
                ),
                extract(&execute),
            ),
            Tool::new(
                "check_receipt",
                "根据业务操作号在本次 SQLite 上只读对账，缺少唯一证据时保留 UNKNOWN。",
                extract(&check),
            ),
        ]))
    }
    async fn call_tool(
        &self,
        call: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if call.request_state.is_some()
            || call.input_responses.is_some()
            || !["preview", "check_receipt", self.name.as_str()].contains(&call.name.as_ref())
        {
            return Err(ErrorData::invalid_params("unsupported tool", None));
        }
        Ok(CallToolResult::structured(
            self.invoke(&call.name, &V::Object(call.arguments.unwrap_or_default()))
                .await,
        )
        .into())
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> R<()> {
    Gateway::new()?
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope() {
        let mut op = json!({"method":"POST","operationId":"issueCreateIssue","path":"/repos/{owner}/{repo}/issues","pathParams":["owner","repo"],"schema":{"required":["title"],"properties":{"title":{"type":"string"},"body":{"type":"string"}}},"responses":{"201":{},"403":{}}});
        assert!(allowed(&op));
        op["path"] = json!("/user/repos");
        assert!(!allowed(&op));
    }
    #[test]
    fn inputs() {
        assert!(!hex("..", 32));
        assert!(!valid_title(" "));
        assert!(!valid_title("@someone"));
        assert!(valid_title("回执检查 2"));
        assert!(!valid_title("x\nbad"));
    }
}
