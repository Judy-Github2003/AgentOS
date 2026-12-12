pub const PLAN: &str = include_str!("plan.json");

pub struct ExpectedOutcome<'a> {
    pub operation_reference: &'a str,
    pub target_build: &'a str,
    pub declared_checks: &'a [&'a str],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Observation {
    pub field: String,
    pub expected: String,
    pub observed: String,
    pub matches: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum VerificationError {
    NotImplemented,
    OutcomeUnavailable,
}

pub trait IndependentVerifier {
    // Implement using a read-only account or independent read path. The adapter
    // response identifies the operation and cannot establish the observed outcome.
    fn read_back(&self, expected: &ExpectedOutcome<'_>) -> Result<Vec<Observation>, VerificationError>;
}

pub struct DraftVerifier;

impl IndependentVerifier for DraftVerifier {
    fn read_back(&self, _expected: &ExpectedOutcome<'_>) -> Result<Vec<Observation>, VerificationError> {
        Err(VerificationError::NotImplemented)
    }
}
