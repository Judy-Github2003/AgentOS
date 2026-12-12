//! Durable local operation receipts for the isolated Mall connector.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    Running,
    Unknown,
    Succeeded,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub actor: String,
    pub run_id: String,
    pub idempotency_key: String,
    pub state: State,
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter_pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checkpoints: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recovered_responses: Vec<String>,
    pub evidence: Map<String, Value>,
    pub value: Option<Value>,
}

#[derive(Serialize, Deserialize)]
struct RunOwner {
    actor: String,
    idempotency_key: String,
}

pub enum Start {
    Run(Lease),
    Seen(Record),
}

pub struct Lease {
    _lock: File,
    path: PathBuf,
    pub record: Record,
}

impl Lease {
    pub fn checkpoint(&mut self, phase: &str) -> Result<(), String> {
        self.record.phase = phase.into();
        self.record.checkpoints.push(phase.into());
        save(&self.path, &self.record)
    }

    pub fn recovered(&mut self, phase: &str) {
        self.record.recovered_responses.push(phase.into());
    }

    pub fn unknown(mut self) -> Result<Record, String> {
        self.record.state = State::Unknown;
        save(&self.path, &self.record)?;
        Ok(self.record)
    }

    pub fn success(mut self, value: Value) -> Result<Record, String> {
        self.record.value = Some(value);
        self.record.state = State::Succeeded;
        self.checkpoint("completed")?;
        Ok(self.record)
    }
}

pub fn validate(value: &str, min: usize, max: usize) -> Result<(), String> {
    if (min..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    {
        return Ok(());
    }
    Err(format!(
        "Use {min}–{max} ASCII letters, digits, hyphens or underscores."
    ))
}

pub fn begin(root: &Path, actor: &str, run: &str, key: &str) -> Result<Start, String> {
    validate(run, 8, 37)?;
    validate(key, 8, 80)?;
    fs::create_dir_all(root).map_err(io_error)?;
    let path = operation_path(root, actor, key);
    let lock = try_operation_lock(&path)?
        .ok_or("operation_busy: the same Mall operation is active; retry with the same key")?;
    if let Some(mut existing) = load::<Record>(&path)? {
        if existing.run_id != run {
            return Err("idempotency_conflict: the key belongs to a different run".into());
        }
        if existing.state == State::Running {
            existing.state = State::Unknown;
            save(&path, &existing)?;
        }
        return Ok(Start::Seen(existing));
    }
    let index = root.join(format!("run-{}.json", digest(run.as_bytes())));
    // Only the ownership reservation is serialized for a run. Independent
    // operations retain their own lock for the duration of upstream work.
    let owner_lock = open_lock(&index)?;
    owner_lock.lock().map_err(io_error)?;
    if let Some(owner) = load::<RunOwner>(&index)? {
        if owner.actor != actor || owner.idempotency_key != key {
            return Err("run_conflict: the run already belongs to an existing operation".into());
        }
    } else {
        save(
            &index,
            &RunOwner {
                actor: actor.into(),
                idempotency_key: key.into(),
            },
        )?;
    }
    leased(
        lock,
        path,
        Record {
            actor: actor.into(),
            run_id: run.into(),
            idempotency_key: key.into(),
            state: State::Running,
            phase: "initialized".into(),
            adapter_pid: Some(std::process::id()),
            checkpoints: vec!["initialized".into()],
            recovered_responses: Vec::new(),
            evidence: Map::new(),
            value: None,
        },
    )
    .map(Start::Run)
}

pub fn get(root: &Path, actor: &str, key: &str) -> Result<Option<Record>, String> {
    validate(key, 8, 80)?;
    let path = operation_path(root, actor, key);
    let Some(mut record) = load::<Record>(&path)? else {
        return Ok(None);
    };
    if record.state == State::Running
        && let Some(_exclusive) = try_operation_lock(&path)?
    {
        record = load(&path)?.ok_or("operation record disappeared")?;
        if record.state == State::Running {
            record.state = State::Unknown;
            save(&path, &record)?;
        }
    }
    Ok(Some(record))
}

pub fn reconcile(root: &Path, actor: &str, key: &str) -> Result<Lease, String> {
    validate(key, 8, 80)?;
    let path = operation_path(root, actor, key);
    if !path.is_file() {
        return Err("operation unknown".into());
    }
    let lock = try_operation_lock(&path)?
        .ok_or("operation_busy: the same Mall operation is active; retry with the same key")?;
    let mut existing = load::<Record>(&path)?.ok_or("operation unknown")?;
    if existing.state == State::Running {
        existing.state = State::Unknown;
    }
    Ok(Lease {
        _lock: lock,
        path,
        record: existing,
    })
}

fn leased(lock: File, path: PathBuf, record: Record) -> Result<Lease, String> {
    save(&path, &record)?;
    Ok(Lease {
        _lock: lock,
        path,
        record,
    })
}

fn open_lock(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(io_error)
}

fn try_operation_lock(path: &Path) -> Result<Option<File>, String> {
    let file = open_lock(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(io_error(error)),
    }
}

fn operation_path(root: &Path, actor: &str, key: &str) -> PathBuf {
    root.join(format!(
        "operation-{}.json",
        digest(format!("{actor}\0{key}").as_bytes())
    ))
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn load<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| "malformed operation journal".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(error)),
    }
}

fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|_| "cannot encode operation journal")?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pending = path.with_extension(format!("{}-{nonce}.pending", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&pending)
        .map_err(io_error)?;
    let result = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = result.and_then(|()| fs::rename(&pending, path)) {
        let _ = fs::remove_file(&pending);
        return Err(io_error(error));
    }
    Ok(())
}

fn io_error(error: io::Error) -> String {
    format!("operation journal I/O: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Barrier};

    struct TestRoot(PathBuf);
    impl TestRoot {
        fn new() -> Self {
            let suffix = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self(std::env::temp_dir().join(format!(
                "agentos-mall-journal-test-{}-{suffix}",
                std::process::id()
            )))
        }
    }
    impl Drop for TestRoot {
        fn drop(&mut self) {
            if self.0.is_dir() {
                fs::remove_dir_all(&self.0).unwrap();
            }
        }
    }

    #[test]
    fn replays_record_and_protects_run_across_hosts() {
        let root = TestRoot::new();
        let Start::Run(lease) = begin(&root.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap()
        else {
            panic!("new workflow did not acquire a lease");
        };
        lease.success(json!({"order_id": 123})).unwrap();
        let Start::Seen(record) = begin(&root.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap()
        else {
            panic!("a completed operation would be replayed");
        };
        assert_eq!(record.value.unwrap()["order_id"], 123);
        assert!(begin(&root.0, "codex", "MALL-RUN-02", "MALL-KEY-01").is_err());
        assert!(begin(&root.0, "deepseek", "MALL-RUN-01", "MALL-KEY-02").is_err());
        assert!(get(&root.0, "deepseek", "MALL-KEY-01").unwrap().is_none());
    }

    #[test]
    fn permits_independent_leases_and_excludes_same_key() {
        let root = TestRoot::new();
        let Start::Run(left) = begin(&root.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap() else {
            panic!("first lease missing");
        };
        let Start::Run(right) = begin(&root.0, "codex", "MALL-RUN-02", "MALL-KEY-02").unwrap() else {
            panic!("independent lease missing");
        };
        assert!(begin(&root.0, "codex", "MALL-RUN-01", "MALL-KEY-01").is_err());
        assert!(reconcile(&root.0, "codex", "MALL-KEY-01").is_err());
        assert!(get(&root.0, "codex", "MALL-KEY-01").unwrap().unwrap().state == State::Running);
        drop(left);
        assert!(get(&root.0, "codex", "MALL-KEY-01").unwrap().unwrap().state == State::Unknown);
        assert!(get(&root.0, "codex", "MALL-KEY-02").unwrap().unwrap().state == State::Running);
        right.success(json!({"order_id": 123})).unwrap();
    }

    #[test]
    fn cross_host_reservation_has_one_winner() {
        let root = TestRoot::new();
        let start = Arc::new(Barrier::new(2));
        let outcomes = std::thread::scope(|scope| {
            let attempts: Vec<_> = ["codex", "deepseek"].into_iter().map(|actor| {
                let signal = Arc::clone(&start);
                let path = &root.0;
                scope.spawn(move || {
                    signal.wait();
                    begin(path, actor, "MALL-RUN-01", "MALL-KEY-01")
                })
            }).collect();
            attempts.into_iter().map(|call| call.join().unwrap()).collect::<Vec<_>>()
        });
        assert_eq!(outcomes.iter().filter(|result| matches!(result, Ok(Start::Run(_)))).count(), 1);
        assert_eq!(outcomes.iter().filter(|result| result.as_ref().is_err_and(|error| error.starts_with("run_conflict"))).count(), 1);
    }

    #[test]
    fn corrupt_fixture_fails_closed_without_recreating_an_operation() {
        let fixture = TestRoot::new();
        fs::create_dir_all(&fixture.0).unwrap();
        let path = operation_path(&fixture.0, "codex", "MALL-KEY-01");
        fs::write(&path, b"{broken fixture").unwrap();
        assert!(begin(&fixture.0, "codex", "MALL-RUN-01", "MALL-KEY-01").is_err());
        assert!(get(&fixture.0, "codex", "MALL-KEY-01").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{broken fixture");
    }

    #[test]
    fn interrupted_run_requires_readback() {
        let root = TestRoot::new();
        let Start::Run(mut lease) = begin(&root.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap()
        else {
            panic!("new workflow did not acquire a lease");
        };
        lease.record.evidence.insert("order_id".into(), json!(123));
        lease.checkpoint("paying").unwrap();
        drop(lease);
        let receipt = get(&root.0, "codex", "MALL-KEY-01").unwrap().unwrap();
        assert!(receipt.state == State::Unknown);
        assert_eq!(receipt.evidence["order_id"], 123);
        let Start::Seen(next) = begin(&root.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap()
        else {
            panic!("an uncertain operation would be repeated");
        };
        assert!(next.state == State::Unknown);
    }
}
