use crate::{
    bundle::{Files, MANIFEST, Result, check_sums, error, hash, json, sums},
    draft,
};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const DOMAIN: &[u8] = b"AgentOS ACP qualified package v1\0";
const APPROVAL: &str = "approval.json";
const SIGNATURE: &str = "package.sig";
const PACKAGE_SUMS: &str = "PACKAGE-SHA256SUMS";
const CONTRACT: &str = "runtime/verification/contract.json";
const GATES: [&str; 8] = [
    "business-semantics",
    "data-scope",
    "permissions",
    "idempotency",
    "destructive-actions",
    "independent-verification",
    "license",
    "compatibility",
];

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Approval {
    pub reviewer: String,
    pub reviewed_at: String,
    pub draft_sha256: String,
    pub candidate_sha256: String,
    pub approvals: BTreeMap<String, String>,
    pub scope: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Contract {
    schema_version: String,
    target: String,
    target_builds: BTreeMap<String, String>,
    tool_schema_sha256: String,
    adapter_sha256: String,
    verifier_version: String,
    verifier_path: String,
    verifier_sha256: String,
    credential_reference: String,
    runs: Vec<Run>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Run {
    capability: String,
    status: String,
    operation_id: String,
    idempotency_key: String,
    run_id: String,
    order_sn: String,
    call_evidence: String,
    independent_evidence: String,
    required_checks: BTreeSet<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Qualified {
    pub id: String,
    pub version: String,
    pub candidate_sha256: String,
    pub draft_sha256: String,
    pub adapter_sha256: String,
    pub schema_sha256: String,
    pub verified_capabilities: Vec<String>,
    pub scope: String,
}

fn file<'a>(files: &'a Files, name: &str) -> Result<&'a [u8]> {
    files
        .get(name)
        .map(Vec::as_slice)
        .ok_or_else(|| error(format!("Missing package file: {name}")))
}

fn read<'a, T: Deserialize<'a>>(files: &'a Files, name: &str) -> Result<T> {
    Ok(serde_json::from_slice(file(files, name)?)?)
}

fn subdir(files: &Files, prefix: &str) -> Files {
    files
        .iter()
        .filter_map(|(name, bytes)| Some((name.strip_prefix(prefix)?.to_owned(), bytes.clone())))
        .collect()
}

fn names_and_schemas(value: &Value) -> Result<BTreeMap<&str, &Value>> {
    let mut result = BTreeMap::new();
    for tool in value
        .as_array()
        .ok_or_else(|| error("MCP tool schema list must be an array"))?
    {
        let name = tool["name"]
            .as_str()
            .ok_or_else(|| error("An MCP tool has no name"))?;
        let schema = &tool["inputSchema"];
        if !schema.is_object() || result.insert(name, schema).is_some() {
            return Err(error("Invalid or duplicate MCP tool schema"));
        }
    }
    if result.is_empty() {
        return Err(error("The runtime declares no tools"));
    }
    Ok(result)
}

fn independent(run: &Run, files: &Files, expected_principal: &str) -> Result<()> {
    if run.status != "VERIFIED"
        || run.operation_id.trim().is_empty()
        || run.run_id.trim().is_empty()
        || run.idempotency_key.trim().is_empty()
        || run.order_sn.trim().is_empty()
        || !run.call_evidence.starts_with("verification/call-")
        || !run.independent_evidence.starts_with("verification/sql-")
        || run.required_checks.is_empty()
    {
        return Err(error(
            "ACP requires a named operation and independent evidence for each VERIFIED capability",
        ));
    }
    let call: Value = read(files, &format!("runtime/{}", run.call_evidence))?;
    if call["tool"] != run.capability
        || call["operationId"] != run.operation_id
        || call["idempotencyKey"] != run.idempotency_key
        || call["runId"] != run.run_id
        || call["orderSn"] != run.order_sn
        || call["verifiedApiResult"] != true
        || !call["result"].is_object()
    {
        return Err(error(
            "MCP call evidence does not bind the operation and business identity",
        ));
    }
    let receipt: Value = read(files, &format!("runtime/{}", run.independent_evidence))?;
    let order = receipt["rows"]["order"]
        .as_array()
        .and_then(|rows| if rows.len() == 1 { rows.first() } else { None })
        .ok_or_else(|| error("Independent SQL did not find exactly one matching order"))?;
    let grants: BTreeSet<_> = receipt["account"]["privileges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if receipt["ok"] != true
        || receipt["phase"] != "final"
        || receipt["run_id"] != run.run_id
        || order["order_sn"] != run.order_sn
        || order["status"] != 3
        || receipt["expected"]["order_sn"] != run.order_sn
        || receipt["account"]["account"] != expected_principal
        || grants != BTreeSet::from(["USAGE on *.*", "SELECT on mall.*"])
        || receipt["isolation"]["distro"] != "AgentOS-Mall-Hardening-025"
        || receipt["isolation"]["project"] != "agentos-mall-hardening-025"
    {
        return Err(error(
            "Independent SQL did not confirm the pinned operation, expected order and SELECT-only identity",
        ));
    }
    let mut actual = BTreeSet::new();
    for check in receipt["checks"]
        .as_array()
        .ok_or_else(|| error("Missing independent field checks"))?
    {
        let field = check["field"]
            .as_str()
            .ok_or_else(|| error("Malformed independent field check"))?;
        if check["passed"] != true || !actual.insert(field.to_owned()) {
            return Err(error("Independent business checks failed or repeated"));
        }
    }
    if !run.required_checks.is_subset(&actual) || actual.len() < 24 {
        return Err(error(
            "Independent business checks have insufficient coverage",
        ));
    }
    Ok(())
}

fn qualify(candidate: &Files) -> Result<Qualified> {
    check_sums(candidate, MANIFEST)?;
    let draft = subdir(candidate, "draft/");
    let runtime = subdir(candidate, "runtime/");
    if candidate.len() != draft.len() + runtime.len() + 1 {
        return Err(error("Unexpected qualification files"));
    }
    draft::check_archived_draft(&draft)?;
    let spec = draft::identity(&draft)?;
    // The initial production verifier is deliberately scoped to the actual Mall reference lab.
    if spec.id != "macrozheng.mall"
        || spec.version != "0.2.5"
        || spec.target.product_version_range != "=1.0.0-SNAPSHOT"
    {
        return Err(error(
            "No production verifier for this exact release and compatibility policy",
        ));
    }
    let contract: Contract = read(candidate, CONTRACT)?;
    let manifest: Value = read(candidate, "runtime/manifest.json")?;
    let built_schema: Value = read(candidate, "runtime/tools.json")?;
    let draft_schema: Value = read(&draft, "tools.json")?;
    let schema_sha256 = hash(file(candidate, "runtime/tools.json")?);
    let binary = file(candidate, "runtime/agentos-mall-adapter.exe")?;
    let commits: BTreeMap<_, _> = spec
        .target
        .tested_builds
        .iter()
        .map(|build| (build.component.clone(), build.revision.clone()))
        .collect();
    let expected_commits = BTreeMap::from([
        (
            "backend".into(),
            "dcaa93b3150352e5044708d7211b5bed0af4509f".into(),
        ),
        (
            "admin".into(),
            "81fc17e5a19f452bd854b106a9d59fa1ed5c7eac".into(),
        ),
        (
            "storefront".into(),
            "b1eb3cde1d74fbf62e72195bafd9322c8149f4c8".into(),
        ),
    ]);
    if contract.schema_version != "agentos.acp.verification.v1"
        || contract.target != spec.id
        || commits != expected_commits
        || contract.target_builds != commits
        || manifest["targetCommits"] != serde_json::to_value(&commits)?
        || manifest["id"] != spec.id
        || manifest["version"] != spec.version
        || !binary.starts_with(b"MZ")
        || hash(binary) != contract.adapter_sha256
        || manifest["adapterSha256"] != contract.adapter_sha256
        || contract.verifier_path != "verification/mall-verify.mjs"
        || contract.verifier_sha256
            != hash(file(candidate, "runtime/verification/mall-verify.mjs")?)
        || contract.verifier_version != "0.2.5"
        || contract.tool_schema_sha256 != schema_sha256
        || contract.credential_reference != "wsl:AgentOS-Mall-Hardening-025/mysql/mall_audit@%"
        || names_and_schemas(&draft_schema)? != names_and_schemas(&built_schema)?
    {
        return Err(error(
            "ACP compatibility, independent verifier, adapter or schema does not match the pinned implementation",
        ));
    }
    let allowed = names_and_schemas(&built_schema)?;
    let mut verified = BTreeSet::new();
    for run in &contract.runs {
        independent(run, candidate, "mall_audit@%")?;
        if !allowed.contains_key(run.capability.as_str())
            || !verified.insert(run.capability.clone())
        {
            return Err(error("Unknown or duplicate verified capability"));
        }
    }
    let declared = manifest["tools"]
        .as_array()
        .ok_or_else(|| error("Missing runtime tool permissions"))?;
    let expected_permissions: BTreeMap<_, _> = draft_schema
        .as_array()
        .ok_or_else(|| error("Invalid draft tools"))?
        .iter()
        .filter_map(|tool| Some((tool["name"].as_str()?, tool["mutating"].as_bool()?)))
        .collect();
    let runtime_permissions: BTreeMap<_, _> = declared
        .iter()
        .filter_map(|tool| Some((tool["name"].as_str()?, tool["mutating"].as_bool()?)))
        .collect();
    if verified.len() != allowed.len()
        || runtime_permissions != expected_permissions
        || declared.len() != runtime_permissions.len()
    {
        return Err(error(
            "A tool is not independently VERIFIED or its write classification changed",
        ));
    }
    Ok(Qualified {
        id: spec.id,
        version: spec.version,
        candidate_sha256: hash(file(candidate, MANIFEST)?),
        draft_sha256: hash(file(&draft, MANIFEST)?),
        adapter_sha256: contract.adapter_sha256,
        schema_sha256,
        verified_capabilities: verified.into_iter().collect(),
        scope: "ISOLATED_LAB".into(),
    })
}

pub fn prepare(draft_files: &Files, runtime: Files) -> Result<Files> {
    draft::check_draft(draft_files)?;
    let mut result = Files::new();
    result.extend(
        draft_files
            .iter()
            .map(|(path, bytes)| (format!("draft/{path}"), bytes.clone())),
    );
    result.extend(
        runtime
            .into_iter()
            .map(|(path, bytes)| (format!("runtime/{path}"), bytes)),
    );
    result.insert(MANIFEST.into(), sums(&result));
    qualify(&result)?;
    Ok(result)
}

fn approval(approval: &Approval, qualified: &Qualified) -> Result<()> {
    if approval.reviewer.trim().is_empty()
        || approval.reviewed_at.trim().is_empty()
        || approval.scope != qualified.scope
        || approval.draft_sha256 != qualified.draft_sha256
        || approval.candidate_sha256 != qualified.candidate_sha256
        || approval.approvals.len() != GATES.len()
        || GATES.iter().any(|gate| {
            approval.approvals.get(*gate).is_none_or(|decision| {
                decision
                    .strip_prefix("APPROVED: ")
                    .is_none_or(|reason| reason.trim().is_empty())
            })
        })
    {
        return Err(error(
            "Named approval of all eight gates must bind the exact reviewed draft and candidate",
        ));
    }
    Ok(())
}

fn message(sums: &[u8]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(DOMAIN);
    digest.update(sums);
    digest.finalize().into()
}

pub fn sign(mut candidate: Files, review: &Approval, key: &SigningKey) -> Result<Files> {
    let qualified = qualify(&candidate)?;
    approval(review, &qualified)?;
    candidate.insert(APPROVAL.into(), json(review)?);
    let checksums = sums(&candidate);
    let signature = key.sign(&message(&checksums));
    candidate.insert(PACKAGE_SUMS.into(), checksums);
    candidate.insert(
        SIGNATURE.into(),
        format!("{}\n", hex::encode(signature.to_bytes())).into_bytes(),
    );
    Ok(candidate)
}

pub fn verify(package: &Files, key: &VerifyingKey) -> Result<Qualified> {
    let bytes = file(package, SIGNATURE)?;
    let signature = Signature::from_slice(&hex::decode(std::str::from_utf8(bytes)?.trim())?)?;
    let checksums = file(package, PACKAGE_SUMS)?;
    key.verify_strict(&message(checksums), &signature)
        .map_err(|_| {
            error("SIGNATURE_INVALID: qualified package does not verify with the trusted key")
        })?;
    let mut candidate = package.clone();
    candidate.remove(SIGNATURE);
    check_sums(&candidate, PACKAGE_SUMS)?;
    candidate.remove(PACKAGE_SUMS);
    let reviewed = candidate
        .remove(APPROVAL)
        .ok_or_else(|| error("Missing bound activation approval"))?;
    let qualified = qualify(&candidate)?;
    approval(&serde_json::from_slice(&reviewed)?, &qualified)?;
    Ok(qualified)
}

fn release_manifest_message(manifest: &[u8]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"AgentOS release checksums v1\0");
    digest.update(manifest);
    digest.finalize().into()
}

pub fn sign_manifest(manifest: &[u8], key: &SigningKey) -> String {
    format!(
        "{}\n",
        hex::encode(key.sign(&release_manifest_message(manifest)).to_bytes())
    )
}

pub fn verify_manifest(manifest: &[u8], signature: &[u8], key: &VerifyingKey) -> Result<()> {
    let signature = Signature::from_slice(&hex::decode(std::str::from_utf8(signature)?.trim())?)?;
    key.verify_strict(&release_manifest_message(manifest), &signature)
        .map_err(|_| error("SIGNATURE_INVALID: release checksums do not match trusted key"))?;
    Ok(())
}
