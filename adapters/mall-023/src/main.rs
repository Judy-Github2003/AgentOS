mod admin;
mod client;
mod journal;
mod storefront;
mod workflow;

use client::{Config, Session};
use journal::{Record, Start, State};
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, model::*, service::RequestContext};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::{env, path::PathBuf, sync::Arc};

const WORKFLOW: &str = "mall.workflow.complete";
const OPERATION: &str = "mall.operation.get";
const RECONCILE: &str = "mall.operation.reconcile";
const ORDER: &str = "mall.admin.order.get";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolSpec {
    name: &'static str,
    description: &'static str,
    mutating: bool,
    input_schema: Value,
}

fn specs() -> Vec<ToolSpec> {
    let id = |min, max| json!({"type":"string","pattern":"^[A-Za-z0-9_-]+$","minLength":min,"maxLength":max});
    let object = |properties, required| {
        json!({
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        })
    };
    let operation = object(
        json!({"idempotency_key":id(8,80)}),
        json!(["idempotency_key"]),
    );
    vec![
        ToolSpec {
            name: WORKFLOW,
            description: "Run the complete synthetic Mall purchase, simulated local payment, shipment and receipt inside the dedicated lab. Use the original idempotency key for readback after an uncertain result.",
            mutating: true,
            input_schema: object(
                json!({"run_id":id(8,37),"idempotency_key":id(8,80)}),
                json!(["run_id", "idempotency_key"]),
            ),
        },
        ToolSpec {
            name: OPERATION,
            description: "Read the authenticated Host's Mall workflow journal without repeating business operations.",
            mutating: false,
            input_schema: operation.clone(),
        },
        ToolSpec {
            name: RECONCILE,
            description: "Read back an uncertain Mall workflow. Matching unpaid orders return operator instructions with exact SKU lock evidence.",
            mutating: true,
            input_schema: operation,
        },
        ToolSpec {
            name: ORDER,
            description: "Read the final local Mall order fields for the authenticated Host's synthetic run.",
            mutating: false,
            input_schema: object(
                json!({"idempotency_key":id(8,80)}),
                json!(["idempotency_key"]),
            ),
        },
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunInput {
    run_id: String,
    idempotency_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperationInput {
    idempotency_key: String,
}

struct Adapter {
    actor: String,
    writable: bool,
    config: Config,
    journal: PathBuf,
}

impl Adapter {
    fn from_environment() -> Result<Self, String> {
        let actor =
            env::var("AGENTOS_MALL_ACTOR").map_err(|_| "Missing authenticated Mall Host")?;
        if !matches!(actor.as_str(), "codex" | "deepseek" | "studio" | "claude") {
            return Err("Unknown Mall Host".into());
        }
        let file = env::var_os("AGENTOS_MALL_CONFIG")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("Missing private Mall lab configuration")?;
        let root = file.parent().ok_or("Invalid private configuration path")?;
        let config = Config::read(&file)?;
        Session::local(&config.admin_base)?;
        Session::local(&config.store_base)?;
        Ok(Self {
            actor,
            config,
            journal: root.join("operations"),
            writable: env::var("AGENTOS_MALL_WRITE").as_deref() == Ok("1"),
        })
    }

    fn read_operation(&self, key: &str) -> Result<Record, String> {
        journal::get(&self.journal, &self.actor, key)?
            .ok_or("No operation for this Host and key".into())
    }

    async fn execute(&self, input: RunInput) -> Result<Value, String> {
        let mut lease = match journal::begin(
            &self.journal,
            &self.actor,
            &input.run_id,
            &input.idempotency_key,
        )? {
            Start::Seen(record) => return Ok(result(record, true)),
            Start::Run(lease) => lease,
        };
        match workflow::run(&self.config, &mut lease).await {
            Ok(value) => Ok(result(lease.success(value)?, false)),
            Err(error) => {
                let record = lease.unknown()?;
                Ok(json!({"ok":false,"code":"unknown_outcome","message":error,"result":record}))
            }
        }
    }

    async fn reconcile(&self, key: &str) -> Result<Value, String> {
        let mut lease = journal::reconcile(&self.journal, &self.actor, key)?;
        if lease.record.state == State::Succeeded {
            return Ok(result(lease.record, true));
        }
        let value = workflow::observe(&self.config, &mut lease.record).await;
        match value {
            Ok(Some(mut order)) if workflow::confirmed(&lease.record, &order) => {
                lease.checkpoint("reconciliation_observed")?;
                order["reconciled"] = json!(true);
                Ok(result(lease.success(order)?, false))
            }
            Ok(Some(order)) if let Some(recovery) = workflow::manual_recovery(&order) => {
                Ok(result(lease.needs_manual_action(recovery)?, false))
            }
            outcome => {
                if lease.record.state == State::NeedsManualAction {
                    let mut response = result(lease.record, false);
                    response["warning"] = json!(
                        "The latest readback did not confirm the prior finding; keep the operation on hold."
                    );
                    return Ok(response);
                }
                let record = lease.unknown()?;
                let reason = outcome.err().unwrap_or_else(|| {
                    "Independent upstream fields do not yet show a completed order".into()
                });
                Ok(json!({"ok":false,"code":"unknown_outcome","message":reason,"result":record}))
            }
        }
    }
}

fn result(record: Record, replayed: bool) -> Value {
    if record.state == State::Succeeded {
        json!({"ok":true,"result":record.value,"replayed":replayed})
    } else if record.state == State::NeedsManualAction {
        json!({"ok":false,"code":"needs_manual_action","result":record,"replayed":replayed})
    } else {
        json!({"ok":false,"code":"unknown_outcome","result":record,"replayed":replayed})
    }
}

fn input<T: DeserializeOwned>(arguments: Option<Map<String, Value>>) -> Result<T, ErrorData> {
    serde_json::from_value(Value::Object(arguments.unwrap_or_default())).map_err(|error| {
        ErrorData::invalid_params(format!("Invalid Mall arguments: {error}"), None)
    })
}

impl ServerHandler for Adapter {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = specs()
            .into_iter()
            .filter(|tool| !tool.mutating || self.writable)
            .map(|tool| {
                Tool::new(
                    tool.name,
                    tool.description,
                    Arc::new(tool.input_schema.as_object().unwrap().clone()),
                )
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let attempted = match request.name.as_ref() {
            WORKFLOW if self.writable => self.execute(input(request.arguments)?).await,
            RECONCILE if self.writable => {
                let params: OperationInput = input(request.arguments)?;
                self.reconcile(&params.idempotency_key).await
            }
            OPERATION => {
                let params: OperationInput = input(request.arguments)?;
                self.read_operation(&params.idempotency_key)
                    .map(|operation| json!({"ok":true,"result":operation}))
            }
            ORDER => {
                let params: OperationInput = input(request.arguments)?;
                match self.read_operation(&params.idempotency_key) {
                    Ok(record) => workflow::read_order(&self.config, &record)
                        .await
                        .map(|order| json!({"ok":true,"result":order})),
                    Err(error) => Err(error),
                }
            }
            _ => {
                return Err(ErrorData::invalid_params(
                    "Tool denied by Mall adapter",
                    None,
                ));
            }
        };
        let value = attempted.unwrap_or_else(|error| json!({"ok":false,"message":error}));
        let is_error = value["ok"] != true;
        let mut reply = CallToolResult::structured(value);
        reply.is_error = Some(is_error);
        Ok(reply.into())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [arg] if arg == "--schema" => println!("{}", serde_json::to_string_pretty(&specs())?),
        [arg] if arg == "--stdio" => {
            Adapter::from_environment()?
                .serve(rmcp::transport::stdio())
                .await?
                .waiting()
                .await?;
        }
        [arg, run_id, idempotency_key] if arg == "--direct-lab" => {
            let adapter = Adapter::from_environment()?;
            if !adapter.writable || adapter.actor != "studio" {
                return Err(
                    "The direct local baseline requires the dedicated studio test identity".into(),
                );
            }
            let result = adapter
                .execute(RunInput {
                    run_id: run_id.clone(),
                    idempotency_key: idempotency_key.clone(),
                })
                .await?;
            println!("{result}");
            if result["ok"] != true {
                std::process::exit(1);
            }
        }
        [arg, owner, run_id, key, backup, sha] if arg == "--restore-journal-copy" => {
            let adapter = Adapter::from_environment()?;
            if adapter.actor != "studio" || !adapter.writable {
                return Err("Verified backup restore requires the local studio operator identity".into());
            }
            if !matches!(owner.as_str(), "codex" | "deepseek" | "studio" | "claude") { return Err("Unknown backup owner".into()); }
            let record = journal::restore_copy(
                &adapter.journal, owner, run_id, key, std::path::Path::new(backup), sha,
            )?;
            println!("{}", json!({"ok":true,"state":record.state,"run_id":record.run_id}));
        }
        _ => return Err("Use --stdio, --schema, --direct-lab RUN_ID KEY, or --restore-journal-copy OWNER RUN_ID KEY PATH SHA256".into()),
    }
    Ok(())
}
