//! Only project display fields. The business server checks the full execution
//! contract (including target matching) against the pinned file when launched.
use super::{HashSet, Input, Result, Value, array, bundle, json, sensitive, strval, valid_name};
use serde::Deserialize;

const BAD: &str = "页面观察包的版本、证据摘要、步骤或入参无效，请核对生成的文件。";
const LOGIN: &str = "登录步骤只能引用隔离账号的环境变量。请移除包内的凭据和敏感字段后重新生成。";

fn contains_credentials(value: &Value) -> bool {
    match value {
        Value::Object(obj) => obj
            .iter()
            .any(|(k, v)| sensitive(k) || contains_credentials(v)),
        Value::Array(items) => items.iter().any(contains_credentials),
        _ => false,
    }
}

fn steps(value: &Value, login: bool) -> Result<usize> {
    let items = array(value)?;
    if items.is_empty() {
        return Err(BAD.into());
    }
    let mut user = false;
    let mut password = false;
    for step in items {
        let op = strval(&step["op"])?;
        if !matches!(
            op,
            "activate"
                | "fill"
                | "select"
                | "expect"
                | "read"
                | "home"
                | "reload"
                | "press"
                | "check"
        ) {
            return Err(BAD.into());
        }
        if login && op == "fill" {
            // An explicit slot is the only permitted source for login text.
            if step
                .as_object()
                .ok_or(BAD)?
                .keys()
                .any(|key| !matches!(key.as_str(), "op" | "target" | "credential"))
                || !step["target"].is_object()
                || contains_credentials(&step["target"])
            {
                return Err(LOGIN.into());
            }
            match step["credential"].as_str() {
                Some("user") => user = true,
                Some("password") => password = true,
                _ => return Err(LOGIN.into()),
            }
        } else if login && contains_credentials(step) {
            return Err(LOGIN.into());
        }
    }
    if login && !(user && password) {
        return Err(LOGIN.into());
    }
    Ok(items.len())
}

fn parameters(schema: &Value, write: bool) -> Result<Input> {
    let input = Input::deserialize(schema).map_err(|_| BAD)?;
    let fields = &input.properties;
    let required: HashSet<_> = input.required.iter().map(String::as_str).collect();
    if input.kind != "object"
        || schema["additionalProperties"] != false
        || fields.len() > 258
        || required.len() != input.required.len()
        || required.iter().any(|key| !fields.contains_key(*key))
        || fields.iter().any(|(key, field)| {
            !valid_name(key)
                || !matches!(
                    field.kind.as_str(),
                    "string" | "integer" | "boolean" | "number"
                )
                || field.description.len() > 4096
        })
    {
        return Err(BAD.into());
    }
    if write {
        if !required.contains("_operation")
            || required.contains("_execute")
            || fields["_operation"].kind != "string"
            || !fields.get("_execute").is_some_and(|p| p.kind == "boolean")
            || schema["properties"]["_execute"]["default"] != false
        {
            return Err(BAD.into());
        }
    } else if fields.contains_key("_execute") || fields.contains_key("_operation") {
        return Err(BAD.into());
    }
    Ok(input)
}

pub(super) fn preview(bytes: &[u8]) -> Result<Value> {
    let mut pack: Value = serde_json::from_slice(bytes).map_err(|_| BAD)?;
    let login_count = steps(&pack["login"].take(), true)?;
    if contains_credentials(&pack) {
        return Err(LOGIN.into());
    }
    let tools = array(&pack["tools"])?;
    let title = strval(&pack["title"])?;
    if pack["version"] != "0.5.0"
        || title.trim().is_empty()
        || title.len() > 512
        || !bundle::is_digest(strval(&pack["evidence_sha256"])?)
        || !(1..=64).contains(&tools.len())
    {
        return Err(BAD.into());
    }
    let mut seen = HashSet::new();
    let mut summaries = Vec::with_capacity(tools.len());
    for tool in tools {
        let name = strval(&tool["name"])?;
        let description = strval(&tool["description"])?;
        if !valid_name(name) || !seen.insert(name) || description.len() > 4096 {
            return Err(BAD.into());
        }
        let write = tool["write"].as_bool().ok_or(BAD)?;
        let input = parameters(&tool["inputSchema"], write)?;
        let count = steps(&tool["steps"], false)?;
        summaries.push(json!({
            "name": name, "description": description, "write": write,
            "inputSchema": input, "stepCount": count
        }));
    }
    Ok(json!({
        "schema": pack["schema"], "title": title, "version": pack["version"],
        "origin": pack["origin"], "evidence_sha256": pack["evidence_sha256"],
        "loginStepCount": login_count, "tools": summaries
    }))
}
