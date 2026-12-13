use super::{Adapter, AdapterError, DraftAdapter, Request, TOOL_SCHEMAS, verifier};
use verifier::{DraftVerifier, ExpectedOutcome, IndependentVerifier, VerificationError};

#[test]
fn frozen_fixtures_and_mcp_tools_are_present() {
    let examples = include_str!("frozen-fixtures.json");
    assert!(examples.trim_start().starts_with('['));
    assert!(TOOL_SCHEMAS.trim_start().starts_with('['));
    assert!(verifier::PLAN.contains("trustBoundary"));
}

#[test]
fn skeleton_cannot_report_a_successful_side_effect_or_readback() {
    let request = Request {
        authenticated_actor: "fixture",
        tool: "unimplemented",
        arguments_json: "{}",
        idempotency_key: Some("fixture-run"),
    };
    assert_eq!(DraftAdapter.execute(&request), Err(AdapterError::NotImplemented));
    let expected = ExpectedOutcome {
        operation_reference: "fixture-run",
        target_build: "fixture-build",
        declared_checks: &["final state"],
    };
    assert_eq!(DraftVerifier.read_back(&expected), Err(VerificationError::NotImplemented));
}
