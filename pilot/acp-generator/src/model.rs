use crate::bundle::{Files, Result, error};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Observed,
    Mapped,
    Implemented,
    Tested,
    Verified,
    Unsupported,
    Unknown,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Specification {
    pub schema_version: u32,
    pub id: String,
    pub version: String,
    pub target: Target,
    pub freeze: Freeze,
    pub entities: Vec<Entity>,
    pub workflows: Vec<Workflow>,
    pub operations: Vec<Operation>,
    pub independent_verifier: IndependentVerifier,
    pub licenses: Vec<License>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub product: String,
    pub product_version_range: String,
    pub tested_builds: Vec<Build>,
    pub required_modules: Vec<String>,
    pub known_limitations: Vec<String>,
    pub migration_notes: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Build {
    pub component: String,
    pub revision: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Freeze {
    pub manifest: String,
    pub manifest_sha256: String,
    pub redaction_reviewed: bool,
    pub observations: Vec<Observation>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Observation {
    pub id: String,
    pub kind: ObservationKind,
    pub path: String,
    pub observation: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ObservationKind {
    BrowserReport,
    AccessibilityTree,
    Dom,
    NetworkMetadata,
    Screenshot,
    IndependentReceipt,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entity {
    pub id: String,
    pub meaning: String,
    pub identity_fields: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Workflow {
    pub id: String,
    pub description: String,
    pub steps: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Operation {
    pub id: String,
    pub status: Status,
    pub tool: Option<Tool>,
    pub candidate_interface: Option<Interface>,
    pub observations: Vec<String>,
    pub transitions: Vec<String>,
    pub permissions: String,
    pub idempotency: String,
    pub verification: String,
    pub example: Option<Value>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub mutating: bool,
    pub input_schema: Value,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Interface {
    pub method: String,
    pub path: String,
    pub source_review: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IndependentVerifier {
    pub oracle: String,
    pub trust_boundary: String,
    pub checks: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct License {
    pub component: String,
    pub identifier: String,
    pub source: String,
}

fn unique_id(value: &str, seen: &mut BTreeSet<String>, kind: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 112
        || !value.as_bytes()[0].is_ascii_lowercase()
        || value.split('.').any(str::is_empty)
        || !value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        || !seen.insert(value.to_owned())
    {
        return Err(error(format!("Invalid or duplicate {kind}: {value}")));
    }
    Ok(())
}

fn require(value: &str, field: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(error(format!("Missing {field}")));
    }
    Ok(())
}

fn check_refs(schema: &Value) -> Result<()> {
    match schema {
        Value::Object(object) => {
            for (key, value) in object {
                if matches!(key.as_str(), "$ref" | "$dynamicRef" | "$recursiveRef")
                    && !value.as_str().is_some_and(|href| href.starts_with('#'))
                {
                    return Err(error("Remote schema references are not permitted"));
                }
                check_refs(value)?;
            }
        }
        Value::Array(items) => items.iter().try_for_each(check_refs)?,
        _ => {}
    }
    Ok(())
}

fn validate_tool(tool: &Tool, example: Option<&Value>, seen: &mut BTreeSet<String>) -> Result<()> {
    unique_id(&tool.name, seen, "MCP tool name")?;
    require(&tool.description, "MCP tool description")?;
    let schema = &tool.input_schema;
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return Err(error(format!(
            "MCP tool input schema must be an object: {}",
            tool.name
        )));
    }
    check_refs(schema)?;
    let properties = schema
        .get("properties")
        .map(|value| {
            value
                .as_object()
                .ok_or_else(|| error("Invalid schema properties"))
        })
        .transpose()?;
    let mut required_names = BTreeSet::new();
    if let Some(required) = schema.get("required") {
        let required = required
            .as_array()
            .ok_or_else(|| error("Invalid schema required names"))?;
        for name in required {
            let name = name
                .as_str()
                .ok_or_else(|| error("Required schema entry must be a string"))?;
            if !required_names.insert(name) {
                return Err(error(format!("Duplicate required schema entry: {name}")));
            }
        }
    }
    if let Some(example) = example {
        let fixture = example
            .as_object()
            .ok_or_else(|| error("Tool examples must be JSON objects"))?;
        if required_names
            .iter()
            .any(|name| !fixture.contains_key(*name))
            || (schema.get("additionalProperties").and_then(Value::as_bool) == Some(false)
                && fixture
                    .keys()
                    .any(|key| properties.is_none_or(|map| !map.contains_key(key))))
        {
            return Err(error(format!(
                "Example conflicts with tool input schema: {}",
                tool.name
            )));
        }
    }
    Ok(())
}

impl Specification {
    pub fn validate(&self, evidence: &Files) -> Result<()> {
        use crate::bundle::{check_sums, hash};
        if self.schema_version != 1 {
            return Err(error("Only evidence specification version 1 is supported"));
        }
        unique_id(&self.id, &mut BTreeSet::new(), "ACP id")?;
        Version::parse(&self.version)?;
        VersionReq::parse(&self.target.product_version_range)?;
        if !self.freeze.redaction_reviewed {
            return Err(error(
                "Evidence must be redacted and reviewed before import",
            ));
        }
        check_sums(evidence, &self.freeze.manifest)?;
        if !hash(&evidence[&self.freeze.manifest])
            .eq_ignore_ascii_case(&self.freeze.manifest_sha256)
        {
            return Err(error(
                "The freeze manifest differs from the expected digest",
            ));
        }

        require(&self.target.product, "target product")?;
        if self.target.tested_builds.is_empty()
            || self.freeze.observations.is_empty()
            || self.entities.is_empty()
            || self.operations.is_empty()
            || self.workflows.is_empty()
            || self.independent_verifier.checks.is_empty()
            || self.licenses.is_empty()
        {
            return Err(error(
                "Target builds, observations, entities, operations, workflows, verifier checks, and licenses are required",
            ));
        }

        let mut build_ids = BTreeSet::new();
        for build in &self.target.tested_builds {
            unique_id(&build.component, &mut build_ids, "target component")?;
            require(&build.revision, "target revision")?;
        }
        let mut observation_ids = BTreeSet::new();
        for observation in &self.freeze.observations {
            unique_id(&observation.id, &mut observation_ids, "observation id")?;
            require(&observation.observation, "observation description")?;
            if observation.path == self.freeze.manifest || !evidence.contains_key(&observation.path)
            {
                return Err(error(format!(
                    "Missing referenced evidence: {}",
                    observation.path
                )));
            }
        }
        let mut entity_ids = BTreeSet::new();
        for entity in &self.entities {
            unique_id(&entity.id, &mut entity_ids, "entity id")?;
            require(&entity.meaning, "entity description")?;
            if entity.identity_fields.is_empty() {
                return Err(error(format!("Missing identity fields: {}", entity.id)));
            }
        }
        let mut operation_ids = BTreeSet::new();
        let mut tool_names = BTreeSet::new();
        for operation in &self.operations {
            unique_id(&operation.id, &mut operation_ids, "operation id")?;
            if operation
                .observations
                .iter()
                .any(|id| !observation_ids.contains(id))
                || (operation.observations.is_empty()
                    && !matches!(operation.status, Status::Unknown | Status::Unsupported))
            {
                return Err(error(format!(
                    "Operation has incomplete evidence references: {}",
                    operation.id
                )));
            }
            if operation.status == Status::Verified
                && !self.freeze.observations.iter().any(|entry| {
                    matches!(entry.kind, ObservationKind::IndependentReceipt)
                        && operation.observations.contains(&entry.id)
                })
            {
                return Err(error(format!(
                    "VERIFIED operation needs a frozen independent receipt: {}",
                    operation.id
                )));
            }
            if let Some(interface) = &operation.candidate_interface {
                require(&interface.method, "candidate method")?;
                require(&interface.path, "candidate path")?;
                require(&interface.source_review, "authorized source reference")?;
            }
            if let Some(tool) = &operation.tool {
                if matches!(operation.status, Status::Unsupported | Status::Unknown) {
                    return Err(error(format!(
                        "Unconfirmed operation declares a tool: {}",
                        operation.id
                    )));
                }
                require(&operation.permissions, "tool permission scope")?;
                require(&operation.verification, "tool verification plan")?;
                if tool.mutating {
                    require(&operation.idempotency, "mutating tool idempotency plan")?;
                }
                validate_tool(tool, operation.example.as_ref(), &mut tool_names)?;
            } else if operation.example.is_some() {
                return Err(error(format!("Tool example has no tool: {}", operation.id)));
            }
        }
        let mut workflow_ids = BTreeSet::new();
        for workflow in &self.workflows {
            unique_id(&workflow.id, &mut workflow_ids, "workflow id")?;
            require(&workflow.description, "workflow description")?;
            if workflow.steps.is_empty()
                || workflow.steps.iter().any(|id| !operation_ids.contains(id))
            {
                return Err(error(format!(
                    "Workflow has an invalid step reference: {}",
                    workflow.id
                )));
            }
        }
        require(
            &self.independent_verifier.oracle,
            "independent verifier oracle",
        )?;
        require(
            &self.independent_verifier.trust_boundary,
            "independent verifier boundary",
        )?;
        for license in &self.licenses {
            require(&license.component, "license component")?;
            require(&license.identifier, "license identifier")?;
            require(&license.source, "license source")?;
        }
        Ok(())
    }
}
