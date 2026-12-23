use crate::{
    bundle::{Files, MANIFEST, Result, check_sums, error, hash, json, sums},
    model::Specification,
};
use serde_json::json;

const SPEC: &str = "system.json";
const ADAPTER: &str = include_str!("../templates/adapter.rs");
const VERIFIER: &str = include_str!("../templates/verifier.rs");
const CONTRACT: &str = include_str!("../templates/contract.rs");

fn frozen_part(files: &Files) -> Files {
    files
        .iter()
        .filter_map(|(name, data)| {
            name.strip_prefix("evidence/")
                .map(|relative| (relative.to_owned(), data.clone()))
        })
        .collect()
}

pub fn intake(spec: &Specification, evidence: Files) -> Result<Files> {
    spec.validate(&evidence)?;
    let mut imported: Files = evidence
        .into_iter()
        .map(|(name, data)| (format!("evidence/{name}"), data))
        .collect();
    imported.insert(SPEC.into(), json(spec)?);
    imported.insert(MANIFEST.into(), sums(&imported));
    Ok(imported)
}

pub fn identity(files: &Files) -> Result<Specification> {
    let data = files
        .get(SPEC)
        .ok_or_else(|| error("Missing system.json"))?;
    Ok(serde_json::from_slice(data)?)
}

pub fn generate(imported: &Files) -> Result<Files> {
    check_sums(imported, MANIFEST)?;
    let spec = identity(imported)?;
    let evidence = frozen_part(imported);
    if imported.len() != evidence.len() + 2 {
        return Err(error("Unexpected files in the imported discovery bundle"));
    }
    assemble(&spec, evidence)
}

pub fn check_draft(draft: &Files) -> Result<()> {
    check_sums(draft, MANIFEST)?;
    let spec = identity(draft)?;
    if assemble(&spec, frozen_part(draft))? != *draft {
        return Err(error(
            "The draft differs from the reproducible generated artifacts",
        ));
    }
    Ok(())
}

pub fn check_archived_draft(draft: &Files) -> Result<()> {
    check_sums(draft, MANIFEST)?;
    let spec = identity(draft)?;
    spec.validate(&frozen_part(draft))?;
    let manifest: serde_json::Value = serde_json::from_slice(
        draft
            .get("manifest.yaml")
            .ok_or_else(|| error("Missing ACP manifest"))?,
    )?;
    let tool_schemas = draft
        .get("tools.json")
        .ok_or_else(|| error("Missing MCP tool schemas"))?;
    if manifest["apiVersion"] != "agentos.io/v1"
        || manifest["kind"] != "CapabilityPackage"
        || manifest["metadata"]["id"] != spec.id
        || manifest["metadata"]["version"] != spec.version
        || manifest["lifecycle"] != "DRAFT"
        || manifest["enabled"] != false
        || manifest["verification"]["status"] != "PENDING"
        || manifest["mcp"]["apiSchemaSha256"] != hash(tool_schemas)
    {
        return Err(error(
            "The archived draft manifest conflicts with the v1 package contract",
        ));
    }
    Ok(())
}

fn assemble(spec: &Specification, evidence: Files) -> Result<Files> {
    spec.validate(&evidence)?;
    let tools: Vec<_> = spec
        .operations
        .iter()
        .filter_map(|operation| operation.tool.as_ref())
        .collect();
    let tool_bytes = json(&tools)?;
    let tool_digest = hash(&tool_bytes);
    let schema_set: std::collections::BTreeMap<_, _> = tools
        .iter()
        .map(|tool| (&tool.name, &tool.input_schema))
        .collect();
    let statuses: Vec<_> = spec
        .operations
        .iter()
        .map(|operation| {
            json!({
                "id": operation.id,
                "referenceStatus": operation.status,
                "generatedStatus": "SKELETON_ONLY",
                "evidence": operation.observations
            })
        })
        .collect();
    let candidate_inputs: Vec<_> = spec
        .operations
        .iter()
        .filter_map(|operation| {
            let tool = operation.tool.as_ref()?;
            let example = operation.example.as_ref()?;
            Some(json!({
                "tool": tool.name,
                "input": example,
                "referencedEvidence": operation.observations,
                "requiredIndependentVerification": operation.verification
            }))
        })
        .collect();
    let version = &spec.version;
    let manifest = json!({
        "apiVersion": "agentos.io/v1",
        "kind": "CapabilityPackage",
        "metadata": {"id": spec.id, "version": version},
        "target": spec.target,
        "lifecycle": "DRAFT",
        "enabled": false,
        "runtime": {"language": "rust", "artifact": "adapter/", "implementation": "skeleton"},
        "capabilities": statuses,
        "mcp": {"tools": "tools.json", "apiSchemaSha256": tool_digest},
        "provenance": {
            "system": SPEC,
            "freezeIndex": format!("evidence/{}", spec.freeze.manifest),
            "freezeSha256": spec.freeze.manifest_sha256
        },
        "verification": {
            "status": "PENDING",
            "independentPlan": "verifier/plan.json"
        }
    });
    let compatibility = json!({
        "product": spec.target.product,
        "productVersionRange": spec.target.product_version_range,
        "adapterVersion": version,
        "apiSchemaSha256": tool_digest,
        "testedReferenceBuilds": spec.target.tested_builds,
        "requiredModules": spec.target.required_modules,
        "knownLimitations": spec.target.known_limitations,
        "upgradeMigrationNotes": spec.target.migration_notes,
        "generatedAdapterCompatibility": "UNVERIFIED"
    });
    let cargo = format!(
        "[package]\nname = \"generated-acp-adapter\"\nversion = \"{version}\"\nedition = \"2024\"\npublish = false\n"
    );
    let lock = format!(
        "version = 4\n\n[[package]]\nname = \"generated-acp-adapter\"\nversion = \"{version}\"\n"
    );
    let workflow = json!({
        "entities": spec.entities,
        "workflows": spec.workflows,
        "observations": spec.freeze.observations,
        "operations": spec.operations
    });
    let sbom = json!({
        "format": "agentos-acp-inventory-v1",
        "scope": "Generated draft and declared reference components; no target dependency resolution",
        "generator": {"name": "agentos-acp-generator", "version": env!("CARGO_PKG_VERSION")},
        "generatedAdapter": {"language": "rust", "version": version, "directDependencies": []},
        "referenceComponents": spec.licenses
    });
    // JSON is a YAML 1.2 subset. Use one serializer for canonical, deterministic manifests.
    let mut draft = Files::from([
        (SPEC.into(), json(spec)?),
        ("manifest.yaml".into(), json(&manifest)?),
        ("tools.json".into(), tool_bytes),
        ("schemas/tool-inputs.json".into(), json(&schema_set)?),
        ("workflows/observations.json".into(), json(&workflow)?),
        ("compatibility.json".into(), json(&compatibility)?),
        ("adapter/Cargo.toml".into(), cargo.into_bytes()),
        ("adapter/Cargo.lock".into(), lock.into_bytes()),
        ("adapter/src/lib.rs".into(), ADAPTER.as_bytes().to_vec()),
        ("tests/contract.rs".into(), CONTRACT.as_bytes().to_vec()),
        (
            "tests/frozen-fixtures.json".into(),
            json(&candidate_inputs)?,
        ),
        ("verifier/mod.rs".into(), VERIFIER.as_bytes().to_vec()),
        (
            "verifier/plan.json".into(),
            json(&spec.independent_verifier)?,
        ),
        ("LICENSES/declarations.json".into(), json(&spec.licenses)?),
        ("SBOM/inventory.json".into(), json(&sbom)?),
    ]);
    draft.extend(
        evidence
            .into_iter()
            .map(|(name, bytes)| (format!("evidence/{name}"), bytes)),
    );
    draft.insert(MANIFEST.into(), sums(&draft));
    Ok(draft)
}
