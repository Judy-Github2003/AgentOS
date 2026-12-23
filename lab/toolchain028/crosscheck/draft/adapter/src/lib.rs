#[path = "../../verifier/mod.rs"]
pub mod verifier;

pub const TOOL_SCHEMAS: &str = include_str!("../../tools.json");

#[derive(Debug, PartialEq, Eq)]
pub enum AdapterError {
    NotImplemented,
}

pub struct Request<'a> {
    pub authenticated_actor: &'a str,
    pub tool: &'a str,
    pub arguments_json: &'a str,
    pub idempotency_key: Option<&'a str>,
}

pub trait Adapter {
    fn execute(&self, request: &Request<'_>) -> Result<String, AdapterError>;
}

pub struct DraftAdapter;

impl Adapter for DraftAdapter {
    fn execute(&self, _request: &Request<'_>) -> Result<String, AdapterError> {
        Err(AdapterError::NotImplemented)
    }
}

#[cfg(test)]
#[path = "../../tests/contract.rs"]
mod contract;
