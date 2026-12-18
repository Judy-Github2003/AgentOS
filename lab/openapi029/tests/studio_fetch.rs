//! Compile Studio's URL importer only in a Windows test target, never in the MCP.
#[cfg(windows)]
#[path = "../../../offline/studio/src/discovery_center.rs"]
mod studio;
