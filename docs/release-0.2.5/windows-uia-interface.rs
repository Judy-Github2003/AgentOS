#![allow(dead_code)]
// Reserved interface. The 0.2.5 release does not dispatch Windows UI actions.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub process_start_100ns: u64,
    pub executable_sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowIdentity {
    pub process: ProcessIdentity,
    pub handle: usize,
    pub lifecycle_generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlIdentity {
    pub window: WindowIdentity,
    pub provider_session: u64,
    pub uia_runtime_id: Vec<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    pub identity: ControlIdentity,
    pub automation_id: Option<String>,
    pub accessible_name: Option<String>,
    pub control_type: u32,
    pub bounds: Option<Rect>,
    pub enabled: bool,
    pub focused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityState {
    NotChecked,
    Checked,
    PermissionRequired,
    Unsupported,
    ChangedIdentity,
}

pub trait WindowDiscoveryProvider {
    type Error;

    fn windows_for_owned_process(&self, process: &ProcessIdentity) -> Result<Vec<WindowIdentity>, Self::Error>;
}

pub trait AccessibilityTreeProvider {
    type Error;

    fn snapshot_owned_window(&self, window: &WindowIdentity, node_limit: u16) -> Result<Vec<Control>, Self::Error>;
}

pub trait WinEventObserver {
    type Error;

    fn next_for_owned_window(&mut self, window: &WindowIdentity) -> Result<Option<WindowEvent>, Self::Error>;
}

pub struct WindowEvent {
    pub identity: WindowIdentity,
    pub sequence: u64,
    pub provider_session: u64,
}

// Semantic actions, screenshots and coordinate fallback require their own explicit scopes.
// Stage 0.2.5 reserves discovery identities and capabilities only.
