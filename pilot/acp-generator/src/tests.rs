use super::{bundle, draft, model, review};
use ed25519_dalek::SigningKey;
use serde_json::{Value, json};
use std::fs;

const EXAMPLE: &str = include_str!("../examples/mall-023.system.json");

fn fixture() -> (model::Specification, bundle::Files) {
    let mut spec: Value = serde_json::from_str(EXAMPLE).unwrap();
    let mut evidence = bundle::Files::new();
    for obs in spec["freeze"]["observations"].as_array().unwrap() {
        let name = obs["path"].as_str().unwrap();
        evidence.insert(
            name.into(),
            format!("Frozen fixture for {name}\n").into_bytes(),
        );
    }
    let index = bundle::sums(&evidence);
    spec["freeze"]["manifestSha256"] = json!(bundle::hash(&index));
    evidence.insert("SHA256SUMS.txt".into(), index);
    (serde_json::from_value(spec).unwrap(), evidence)
}

fn generated() -> bundle::Files {
    let (spec, evidence) = fixture();
    draft::generate(&draft::intake(&spec, evidence).unwrap()).unwrap()
}

fn reviewed(draft: &bundle::Files, mutator_approved: bool) -> review::Review {
    let decision = |approved| json!({"decision": if approved { "approved" } else { "rejected" }, "rationale": "Synthetic policy fixture."});
    serde_json::from_value(json!({
        "reviewer":"fixture reviewer",
        "reviewedAt":"2026-12-12T00:00:00Z",
        "draftSha256":bundle::hash(&draft[bundle::MANIFEST]),
        "decisions":{
            "business-semantics":decision(true),
            "permissions":decision(true),
            "idempotency":decision(mutator_approved),
            "data-scope":decision(true),
            "destructive-actions":decision(true),
            "independent-verification":decision(true)
        }
    }))
    .unwrap()
}

#[test]
fn corrupt_unlisted_and_resealed_evidence_are_rejected() {
    let (spec, mut evidence) = fixture();
    evidence.insert("unlisted.txt".into(), b"extra".to_vec());
    assert!(spec.validate(&evidence).is_err());
    evidence.remove("unlisted.txt");
    evidence.insert("BROWSER-DISCOVERY.md".into(), b"tampered".to_vec());
    assert!(
        spec.validate(&evidence)
            .unwrap_err()
            .to_string()
            .contains("SHA-256 mismatch")
    );
    evidence.remove("SHA256SUMS.txt");
    evidence.insert("SHA256SUMS.txt".into(), bundle::sums(&evidence));
    assert!(
        spec.validate(&evidence)
            .unwrap_err()
            .to_string()
            .contains("expected digest")
    );
}

#[test]
fn checksum_paths_cannot_escape_bundle() {
    let mut files = bundle::Files::from([("../escape".into(), b"payload".to_vec())]);
    files.insert(bundle::MANIFEST.into(), bundle::sums(&files));
    assert!(bundle::check_sums(&files, bundle::MANIFEST).is_err());
    let mut files = bundle::Files::from([("entry:altstream".into(), b"payload".to_vec())]);
    files.insert(bundle::MANIFEST.into(), bundle::sums(&files));
    assert!(bundle::check_sums(&files, bundle::MANIFEST).is_err());
}

#[test]
fn draft_is_deterministic_and_unverified_with_recognizable_statuses() {
    let first = generated();
    assert_eq!(first, generated());
    draft::check_draft(&first).unwrap();
    let manifest: Value = serde_json::from_slice(&first["manifest.yaml"]).unwrap();
    assert_eq!(manifest["enabled"], false);
    assert_eq!(manifest["verification"]["status"], "PENDING");
    assert!(
        manifest["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["referenceStatus"] == "UNSUPPORTED")
    );
    let tools: Vec<Value> = serde_json::from_slice(&first["tools.json"]).unwrap();
    assert_eq!(tools.len(), 4);
    assert_eq!(tools[0]["name"], "mall.workflow.complete");
}

#[test]
fn edited_draft_cannot_reseal_as_generated_or_receive_review() {
    let mut original = generated();
    let decision = reviewed(&original, true);
    original.insert("tools.json".into(), b"[]\n".to_vec());
    original.remove(bundle::MANIFEST);
    original.insert(bundle::MANIFEST.into(), bundle::sums(&original));
    assert!(draft::check_draft(&original).is_err());
    assert!(review::record(&original, &decision).is_err());
}

#[test]
fn rejected_gate_or_wrong_review_digest_blocks_signing() {
    let draft = generated();
    let key = SigningKey::from_bytes(&[10; 32]);
    assert!(review::record(&draft, &reviewed(&draft, false)).is_ok());
    assert!(review::build(&draft, &reviewed(&draft, false), &key).is_err());
    let mut changed = serde_json::to_value(reviewed(&draft, true)).unwrap();
    changed["draftSha256"] = json!("0".repeat(64));
    let changed = serde_json::from_value(changed).unwrap();
    assert!(review::build(&draft, &changed, &key).is_err());
}

#[test]
fn verification_rejects_wrong_key_and_payload_replacement() {
    let draft = generated();
    let key = SigningKey::from_bytes(&[10; 32]);
    let wrong_key = SigningKey::from_bytes(&[30; 32]);
    let review = reviewed(&draft, true);
    let mut payload = review::build(&draft, &review, &key).unwrap();
    assert_eq!(payload, review::build(&draft, &review, &key).unwrap());
    review::verify(payload.clone(), &key.verifying_key()).unwrap();
    assert!(review::verify(payload.clone(), &wrong_key.verifying_key()).is_err());
    payload.insert("payload/manifest.yaml".into(), b"replaced\n".to_vec());
    assert!(review::verify(payload, &key.verifying_key()).is_err());
}

#[test]
fn verification_rejects_remote_schema_refs_and_unsubstantiated_verified_state() {
    let (mut spec, evidence) = fixture();
    let operation = spec
        .operations
        .iter_mut()
        .find(|item| item.tool.is_some())
        .unwrap();
    operation.tool.as_mut().unwrap().input_schema["$ref"] = json!("https://example.invalid/schema");
    assert!(
        spec.validate(&evidence)
            .unwrap_err()
            .to_string()
            .contains("Remote schema")
    );
    let (mut spec, evidence) = fixture();
    spec.operations[0].status = model::Status::Verified;
    assert!(
        spec.validate(&evidence)
            .unwrap_err()
            .to_string()
            .contains("independent receipt")
    );
}

#[test]
fn nested_output_preserves_original_input() {
    let temp = std::env::temp_dir().join(format!(
        "agentos-acp-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&temp).unwrap();
    let forbidden = temp.join("inside");
    let decision = crate::bundle::reject_nested_output(&temp, &forbidden);
    fs::remove_dir(&temp).unwrap();
    assert!(decision.is_err());
}
