//! Durable local operation receipts for the isolated Mall connector.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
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
        save(&self.path, &self.record)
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
    let lock = lock(root)?;
    let path = operation_path(root, actor, key);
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
        && let Ok(_exclusive) = lock(root)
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
    let lock = lock(root)?;
    let path = operation_path(root, actor, key);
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

fn lock(root: &Path) -> Result<File, String> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("journal.lock"))
        .map_err(io_error)?;
    file.try_lock()
        .map_err(|_| "another Mall operation is active; retry with the same key")?;
    Ok(file)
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
