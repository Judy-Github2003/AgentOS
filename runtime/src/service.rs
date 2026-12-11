use crate::{
    contract::*,
    store::{Entry, Store},
};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File, OpenOptions},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::{Instant, sleep, timeout};

pub struct Runtime {
    pub instance: String,
    pub role: String,
    adapter: PathBuf,
    dir: PathBuf,
    store: Store,
    version: String,
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
        return Err(std::io::Error::other(
            "state directory must be private and owned by this UID",
        ));
    }
    Ok(())
}
fn db_error() -> Value {
    err(
        "ledger_unavailable",
        "Could not open or update the operation ledger.",
    )
}
impl Runtime {
    pub fn load() -> Result<Self, String> {
        let get = |k| env::var(k).map_err(|_| format!("required setting: {k}"));
        let instance = get("AGENTOS_P1_INSTANCE")?;
        let role = get("AGENTOS_P1_ROLE")?;
        if !["odoo-p1", "dolibarr-p1"].contains(&instance.as_str())
            || !["reader", "buyer", "approver"].contains(&role.as_str())
        {
            return Err("unknown lab binding".into());
        }
        let adapter = PathBuf::from(get("AGENTOS_P1_ADAPTER")?);
        if !adapter.is_absolute() || !adapter.is_file() {
            return Err("adapter must be an installed absolute executable".into());
        }
        let base = PathBuf::from(get("AGENTOS_P1_STATE")?);
        if !base.is_absolute() {
            return Err("absolute state directory required".into());
        }
        private_dir(&base).map_err(|e| e.to_string())?;
        let dir = base.join(&instance);
        private_dir(&dir).map_err(|e| e.to_string())?;
        let store = Store::new(&dir).map_err(|e| e.to_string())?;
        let version = if instance == "odoo-p1" {
            "19.0.20261203"
        } else {
            "24.0.4"
        }
        .into();
        Ok(Self {
            instance,
            role,
            adapter,
            dir,
            store,
            version,
        })
    }
    fn ctx(&self, req: &Request) -> Result<Value, Value> {
        let Some(mut map) = req.context.as_object().cloned() else {
            return Err(err("bad_context", "Object required"));
        };
        if map.keys().any(|k| {
            ![
                "role",
                "tenant_id",
                "erp_instance_id",
                "operation_id",
                "idempotency_key",
                "expected_state",
            ]
            .contains(&k.as_str())
        }) {
            return Err(err("bad_context", "Unexpected context field"));
        }
        for (k, v) in [
            ("role", self.role.as_str()),
            ("tenant_id", "lab"),
            ("erp_instance_id", self.instance.as_str()),
        ] {
            if map.get(k).is_some_and(|x| x != v) {
                return Err(err("forbidden", "Session binding mismatch"));
            }
            map.insert(k.into(), json!(v));
        }
        Ok(Value::Object(map))
    }
    async fn backend(&self, name: &str, args: &Value, ctx: &Value) -> Value {
        let perform = async {
            let mut child = Command::new(&self.adapter)
                .kill_on_drop(true)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let mut stdin = child.stdin.take()?;
            stdin
                .write_all(
                    json!({"tool":name,"arguments":args,"context":ctx})
                        .to_string()
                        .as_bytes(),
                )
                .await
                .ok()?;
            stdin.shutdown().await.ok()?;
            drop(stdin);
            let output = child.wait_with_output().await.ok()?;
            if !output.status.success() || output.stdout.len() > 4 * 1024 * 1024 {
                return None;
            }
            let v: Value = serde_json::from_slice(&output.stdout).ok()?;
            if !v["ok"].is_boolean()
                || (v["ok"] == true && !v["result"].is_object())
                || (v["ok"] == false && !v["code"].is_string())
            {
                return None;
            }
            if v["ok"] == true {
                let row = &v["result"];
                let observed = if WRITE.contains(&name) {
                    Some(row)
                } else if name == "operation.lookup" && row["found"] == true {
                    Some(&row["result"])
                } else {
                    None
                };
                if observed.is_some_and(|r| {
                    !(r["id"].is_number() || r["id"].is_string())
                        || !r["standard_id"].is_string()
                        || r["erp_instance_id"] != self.instance
                }) {
                    return None;
                }
            }
            Some(v)
        };
        match timeout(Duration::from_secs(25), perform).await {
            Ok(Some(v)) => v,
            _ => err(
                "unknown",
                "Adapter did not return a complete response; reconcile before another write.",
            ),
        }
    }
    async fn lock(&self, key: &str) -> Result<File, Value> {
        let name = format!("{}.lock", hash(key.as_bytes()));
        let f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join(name))
            .map_err(|_| db_error())?;
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            match f.try_lock() {
                Ok(()) => return Ok(f),
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < end => {
                    sleep(Duration::from_millis(25)).await
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err(err("in_progress", "Operation is held by a live worker."));
                }
                Err(_) => return Err(db_error()),
            }
        }
    }
    pub async fn run(&self, mut req: Request) -> Value {
        let claimed_id = identifier(&req.context["operation_id"]).map(str::to_owned);
        let name = req.tool.clone();
        let result = self.execute_request(&mut req).await;
        if result["ok"] == false && (WRITE.contains(&name.as_str()) || name == "workflow.execute") {
            if self
                .store
                .refusal(
                    &self.role,
                    &name,
                    claimed_id.as_deref(),
                    result["code"].as_str().unwrap_or("unknown"),
                )
                .is_err()
            {
                return db_error();
            }
        }
        result
    }
    async fn execute_request(&self, req: &mut Request) -> Value {
        let ctx = match self.ctx(req) {
            Ok(x) => x,
            Err(e) => return e,
        };
        if req.tool == "workflow.execute" {
            if !validate_args(&req.tool, &req.arguments, &self.instance) {
                return err("invalid_arguments", "Invalid workflow request");
            }
            let name = req.arguments["capability"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            if !READ.contains(&name.as_str()) && !WRITE.contains(&name.as_str()) {
                return err("unsupported", "Unknown workflow capability");
            }
            req.tool = name;
            req.arguments = req.arguments["input"].take()
        }
        let tool = req.tool.as_str();
        if !LOCAL.contains(&tool) && !READ.contains(&tool) && !WRITE.contains(&tool) {
            return err("unsupported", "Capability is not implemented");
        }
        if !validate_args(tool, &req.arguments, &self.instance) {
            return err(
                "invalid_arguments",
                "Missing, unexpected, or incorrectly typed business fields",
            );
        }
        if tool.starts_with("event.")
            || tool.starts_with("operation.")
            || tool.starts_with("workflow.")
        {
            if tool == "event.timeline" {
                return self.timeline(&req.arguments);
            }
            return self.operation(tool, &req.arguments).await;
        }
        if [
            "erp.capabilities",
            "system.capabilities",
            "system.discover",
            "system.map",
        ]
        .contains(&tool)
        {
            if tool == "system.discover" && !self.discovery_command("inventory", None).await {
                return err(
                    "discovery_unavailable",
                    "Could not refresh the bound lab inventory",
                );
            }
            let cap = self.backend("erp.capabilities", &json!({}), &ctx).await;
            if cap["ok"] != true {
                return cap;
            }
            let mut result = cap["result"].clone();
            if !result.is_object() {
                return err("adapter_protocol", "Invalid capability manifest");
            }
            result["contract"] = json!("agentos.p1.v1");
            result["tenant_id"] = json!("lab");
            result["erp_instance_id"] = json!(self.instance);
            result["runtime_tools"] = json!(LOCAL);
            result["production_approved"] = json!(false);
            if tool == "system.discover" && self.dir.join("registry.json").is_file() {
                self.discovery_command("check", None).await;
            }
            result["registry"] = self
                .snapshot("registry.json")
                .unwrap_or_else(|| json!({"status":"observed","production_approved":false}));
            if tool.starts_with("system.") {
                result["system_map"] = self
                    .snapshot("discovery.json")
                    .unwrap_or_else(|| json!("unavailable"));
            }
            return good(result);
        }
        if READ.contains(&tool) {
            let mut reply = self.backend(tool, &req.arguments, &ctx).await;
            if tool.ends_with(".verify") && reply["ok"] == true && reply["result"].is_object() {
                let result = &mut reply["result"];
                let reference = result["standard_id"].clone();
                let args_hash = hash(req.arguments.to_string().as_bytes());
                let at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                result["verification_result"] = json!({"entity":"VerificationResult",
                    "standard_id":format!("urn:agentos:lab:{}:VerificationResult:{tool}:{args_hash}:{at}", self.instance),
                    "raw_id":"unavailable","erp_type":self.instance.trim_end_matches("-p1"),
                    "erp_instance_id":self.instance,"erp_version":self.version,
                    "source_evidence":{"tool":tool,"target":reference,"arguments_sha256":args_hash},
                    "created_at":at,"updated_at":at,"clock_domain":"unix_ms","verification_status":"verified"});
            }
            return reply;
        }
        if self.role == "reader" || (tool == "purchase_order.confirm" && self.role != "approver") {
            return err(
                "forbidden",
                "Session role cannot perform this lab operation",
            );
        }
        if identifier(&ctx["idempotency_key"]).is_none()
            || identifier(&ctx["operation_id"]).is_none()
            || identifier(&ctx["expected_state"]).is_none()
        {
            return err(
                "missing_write_context",
                "Write requires operation_id, idempotency_key and expected_state",
            );
        }
        self.write(tool, &req.arguments, &ctx).await
    }
    fn snapshot(&self, name: &str) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.dir.join(name)).ok()?).ok()
    }
    async fn discovery_command(&self, mode: &str, tool: Option<&str>) -> bool {
        let script = env::var_os("AGENTOS_P1_DISCOVERY")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/p1-discovery.sh")
            });
        let mut cmd = Command::new("bash");
        if let Ok(exe) = std::env::current_exe() {
            cmd.env("AGENTOS_P1_RUNNING_BIN", exe);
        }
        cmd.arg(script)
            .args([mode, &self.instance])
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(t) = tool {
            cmd.arg(t);
        }
        matches!(timeout(Duration::from_secs(45),cmd.status()).await,Ok(Ok(status)) if status.success())
    }
    fn timeline(&self, args: &Value) -> Value {
        let Some(id) = identifier(&args["operation_id"]) else {
            return err("invalid_arguments", "Invalid operation_id");
        };
        let file = self.dir.join("timelines").join(format!("{id}.json"));
        let valid = fs::symlink_metadata(&file).ok().is_some_and(|m| {
            m.is_file()
                && m.uid() == unsafe { libc::geteuid() }
                && m.mode() & 0o077 == 0
                && m.len() <= 4 * 1024 * 1024
        });
        if valid
            && let Some(row) = fs::read(file)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            && row["operation_id"] == id
            && row["erp_instance_id"] == self.instance
            && row["role"] == self.role
            && row["events"].is_array()
        {
            return good(row);
        }
        err("not_found", "No published timeline in this session scope")
    }
    async fn write(&self, tool: &str, args: &Value, ctx: &Value) -> Value {
        let key = ctx["idempotency_key"].as_str().unwrap();
        let id = ctx["operation_id"].as_str().unwrap();
        let expected = ctx["expected_state"].as_str().unwrap();
        let digest = hash(
            json!([tool, args, expected, &self.role])
                .to_string()
                .as_bytes(),
        );
        let _guard = match self.lock(key).await {
            Ok(f) => f,
            Err(e) => return e,
        };
        match self.store.find(key, true) {
            Ok(Some(e)) => {
                if e.id != id {
                    return err(
                        "operation_conflict",
                        "Key is already bound to another operation ID",
                    );
                }
                if e.digest != digest {
                    return err(
                        "idempotency_conflict",
                        "Key already bound to a different request",
                    );
                }
                return self.recover_or_replay(&e, false).await;
            }
            Err(_) => return db_error(),
            Ok(None) => (),
        }
        if let Ok(Some(_)) = self.store.find(id, false) {
            return err("operation_conflict", "Operation ID already reserved");
        }
        let enrolling = env::var("AGENTOS_P1_ENROLLMENT").as_deref() == Ok("1")
            && !self.dir.join("registry.json").exists();
        if !enrolling && !self.discovery_command("check", Some(tool)).await {
            return err(
                "needs_revalidation",
                "The deployment or the regression evidence does not match its verified lab release",
            );
        }
        let cap = self.backend("erp.capabilities", &json!({}), ctx).await;
        if cap["ok"] != true {
            return cap;
        }
        let exact = cap["result"]["erp_version"].as_str().unwrap_or("");
        let ver_ok = exact == self.version;
        if !ver_ok {
            return err(
                "needs_revalidation",
                "Installed ERP version differs from the validated contract",
            );
        }
        if !cap["result"]["tools"]
            .as_array()
            .is_some_and(|xs| xs.iter().any(|x| x == tool))
        {
            return err(
                "unsupported",
                "Adapter did not advertise this business write",
            );
        }
        let e = Entry {
            id: id.into(),
            key: key.into(),
            tool: tool.into(),
            digest,
            args: retain_args(args),
            expected: expected.into(),
            role: self.role.clone(),
            state: "PENDING".into(),
            reply: Value::Null,
            created: String::new(),
            updated: String::new(),
        };
        if self.store.reserve(&e).is_err() {
            return err("operation_conflict", "Operation reservation failed");
        }
        if self.store.finish(&e, "EXECUTING", &Value::Null).is_err() {
            return db_error();
        }
        let mut reply = self.backend(tool, args, ctx).await;
        let code = reply["code"].as_str().unwrap_or("").to_ascii_lowercase();
        let state = if reply["ok"] == true {
            "CONFIRMED"
        } else if matches!(
            code.as_str(),
            "forbidden"
                | "permission_denied"
                | "invalid_argument"
                | "invalid_arguments"
                | "invalid_supplier"
                | "unsupported"
                | "not_found"
                | "invalid_input"
                | "validation"
                | "business_rule"
                | "invalid_state"
                | "state_conflict"
                | "business_rule_error"
                | "invalid_request"
                | "configuration"
        ) {
            "FAILED"
        } else {
            "UNKNOWN"
        };
        if state == "UNKNOWN" {
            reply = err("unknown", "Write outcome requires read-only reconciliation")
        }
        self.persist(&e, state, reply)
    }
    fn persist(&self, e: &Entry, state: &str, mut reply: Value) -> Value {
        reply["operation_id"] = json!(e.id);
        reply["state"] = json!(state);
        if self.store.finish(e, state, &reply).is_err() {
            return err("unknown", "Outcome was not durably recorded");
        }
        reply
    }
    async fn recover_or_replay(&self, e: &Entry, reconcile: bool) -> Value {
        if matches!(e.state.as_str(), "CONFIRMED" | "FAILED") {
            return e.reply.clone();
        }
        if !reconcile {
            return self.persist(e,"UNKNOWN",err("unknown","Previous worker ended before confirmation. Read-only reconciliation is required."));
        }
        let ctx = json!({"tenant_id":"lab","erp_instance_id":self.instance,"operation_id":e.id,"idempotency_key":e.key,"role":e.role,"expected_state":e.expected});
        let res = self
            .backend(
                "operation.lookup",
                &json!({"original_tool":e.tool,"original_arguments":e.args}),
                &ctx,
            )
            .await;
        if res["ok"] == true && res["result"]["found"] == true && !res["result"]["result"].is_null()
        {
            return self.persist(e, "CONFIRMED", good(res["result"]["result"].clone()));
        }
        self.persist(
            e,
            "UNKNOWN",
            err(
                "unknown",
                "Remote result is absent or inconclusive. No write was retried.",
            ),
        )
    }
    async fn operation(&self, tool: &str, args: &Value) -> Value {
        let Some(id) = identifier(&args["operation_id"]) else {
            return err("invalid_arguments", "Invalid operation_id");
        };
        let e = match self.store.find(id, false) {
            Ok(Some(e)) if e.role == self.role => e,
            Ok(_) => return err("not_found", "No operation in this session scope"),
            Err(_) => return db_error(),
        };
        if tool.starts_with("event.") {
            let after = args.get("after").and_then(Value::as_i64).unwrap_or(0);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(50)
                .clamp(1, 200) as u32;
            let end = Instant::now()
                + Duration::from_millis(
                    args.get("timeout_ms")
                        .and_then(Value::as_u64)
                        .unwrap_or(1000)
                        .min(5000),
                );
            loop {
                match self.store.events(id, after, limit) {
                    Ok(rows)
                        if tool != "event.wait" || !rows.is_empty() || Instant::now() >= end =>
                    {
                        return good(
                            json!({"operation_id":id,"next_cursor":rows.last().map(|v|v["sequence"].as_i64().unwrap()).unwrap_or(after),"events":rows}),
                        );
                    }
                    Ok(_) => sleep(Duration::from_millis(40)).await,
                    Err(_) => return db_error(),
                }
            }
        }
        if matches!(tool, "operation.status" | "workflow.status") {
            return good(e.public(&self.instance, &self.version));
        }
        let _guard = match self.lock(&e.key).await {
            Ok(f) => f,
            Err(e) => return e,
        };
        let e = match self.store.find(id, false) {
            Ok(Some(e)) => e,
            _ => return db_error(),
        };
        if tool == "workflow.verify" && e.state == "CONFIRMED" {
            let ctx = json!({"tenant_id":"lab","erp_instance_id":self.instance,"role":e.role,
                "operation_id":e.id,"idempotency_key":e.key,"expected_state":e.expected});
            let r = self
                .backend(
                    "operation.lookup",
                    &json!({"original_tool":e.tool,"original_arguments":e.args}),
                    &ctx,
                )
                .await;
            return if r["ok"] == true && r["result"]["found"] == true {
                good(r["result"].clone())
            } else {
                err("verification_failed", "Business postcondition not observed")
            };
        }
        self.recover_or_replay(&e, tool != "workflow.replay").await
    }
}
