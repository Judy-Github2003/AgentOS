//! Durable local receipts. A journal error cannot authorize another upstream write.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const SCHEMA: u32 = 2;
const MAX_RECORD_BYTES: u64 = 1024 * 1024;
const MAX_EVENTS: usize = 256;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    Running,
    Unknown,
    NeedsManualAction,
    Succeeded,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    sequence: u32,
    kind: String,
    observed_unix_ms: Option<u64>,
    clock_source: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    #[serde(default = "legacy_version")]
    schema_version: u32,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    events: Vec<Event>,
    pub evidence: Map<String, Value>,
    pub value: Option<Value>,
}

fn legacy_version() -> u32 {
    1
}

impl Record {
    fn write_event(&mut self, kind: &str) -> Result<(), String> {
        if self.schema_version == 1 {
            self.events = self
                .checkpoints
                .iter()
                .enumerate()
                .map(|(index, name)| Event {
                    sequence: index as u32 + 1,
                    kind: name.clone(),
                    observed_unix_ms: None,
                    clock_source: "legacy_unavailable".into(),
                })
                .collect();
            self.schema_version = SCHEMA;
        }
        if self.events.len() >= MAX_EVENTS {
            return Err("operation journal event limit reached".into());
        }
        self.events.push(Event {
            sequence: self.events.len() as u32 + 1,
            kind: kind.into(),
            observed_unix_ms: Some(wall_clock_ms()),
            clock_source: "agentos_wall_clock".into(),
        });
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
        self.record.write_event(phase)?;
        self.record.phase = phase.into();
        self.record.checkpoints.push(phase.into());
        save(&self.path, &self.record)
    }

    pub fn recovered(&mut self, phase: &str) {
        self.record.recovered_responses.push(phase.into());
    }

    pub fn unknown(mut self) -> Result<Record, String> {
        self.record.state = State::Unknown;
        self.record.write_event("outcome_unknown")?;
        save(&self.path, &self.record)?;
        Ok(self.record)
    }

    pub fn needs_manual_action(mut self, evidence: Value) -> Result<Record, String> {
        if self.record.evidence.get("recovery") != Some(&evidence) {
            self.record.evidence.insert("recovery".into(), evidence);
            self.record.state = State::NeedsManualAction;
            self.record.write_event("manual_recovery_readback")?;
            save(&self.path, &self.record)?;
        }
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
    let lock = try_operation_lock(&path)?.ok_or(
        "operation_busy: the same Mall operation is active; use the original key for readback",
    )?;
    if let Some(mut existing) = load_record(root, &path, actor, key)? {
        if existing.run_id != run {
            return Err("idempotency_conflict: the key belongs to a different run".into());
        }
        mark_stale_running(&path, &mut existing)?;
        return Ok(Start::Seen(existing));
    }

    let index = run_path(root, run);
    let owner_lock = open_lock(&index)?;
    owner_lock.lock().map_err(io_error)?;
    if let Some(owner) = load::<RunOwner>(&index)? {
        if owner.actor != actor || owner.idempotency_key != key {
            return Err("run_conflict: the run already belongs to an existing operation".into());
        }
        return Err("journal_record_missing: run ownership already exists; restore or reconcile with an operator".into());
    }
    if has_pending(&path)? || has_pending(&index)? {
        return Err(
            "journal_pending: an unfinished record exists; preserve it for forensic review".into(),
        );
    }
    save(
        &index,
        &RunOwner {
            actor: actor.into(),
            idempotency_key: key.into(),
        },
    )?;
    let mut record = Record {
        schema_version: SCHEMA,
        actor: actor.into(),
        run_id: run.into(),
        idempotency_key: key.into(),
        state: State::Running,
        phase: "initialized".into(),
        adapter_pid: Some(std::process::id()),
        checkpoints: vec!["initialized".into()],
        recovered_responses: Vec::new(),
        events: Vec::new(),
        evidence: Map::new(),
        value: None,
    };
    record.write_event("initialized")?;
    save(&path, &record)?;
    Ok(Start::Run(Lease {
        _lock: lock,
        path,
        record,
    }))
}

pub fn get(root: &Path, actor: &str, key: &str) -> Result<Option<Record>, String> {
    validate(key, 8, 80)?;
    let path = operation_path(root, actor, key);
    let Some(mut record) = load_record(root, &path, actor, key)? else {
        return Ok(None);
    };
    if record.state == State::Running
        && let Some(_exclusive) = try_operation_lock(&path)?
    {
        record = load_record(root, &path, actor, key)?.ok_or("operation record disappeared")?;
        mark_stale_running(&path, &mut record)?;
    }
    Ok(Some(record))
}

pub fn reconcile(root: &Path, actor: &str, key: &str) -> Result<Lease, String> {
    validate(key, 8, 80)?;
    let path = operation_path(root, actor, key);
    if !path.is_file() {
        return Err("operation unknown".into());
    }
    let lock = try_operation_lock(&path)?.ok_or(
        "operation_busy: the same Mall operation is active; use the original key for readback",
    )?;
    let mut record = load_record(root, &path, actor, key)?.ok_or("operation unknown")?;
    mark_stale_running(&path, &mut record)?;
    Ok(Lease {
        _lock: lock,
        path,
        record,
    })
}

fn mark_stale_running(path: &Path, record: &mut Record) -> Result<(), String> {
    if record.state == State::Running {
        record.state = State::Unknown;
        record.write_event("interrupted_adapter")?;
        save(path, record)?;
    }
    Ok(())
}

fn has_pending(path: &Path) -> Result<bool, String> {
    let prefix = format!(
        "{}.",
        path.file_stem()
            .and_then(|name| name.to_str())
            .ok_or("invalid journal file name")?
    );
    let directory = path.parent().ok_or("missing journal parent")?;
    for file in fs::read_dir(directory).map_err(io_error)? {
        let file = file.map_err(io_error)?;
        if file
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&prefix) && name.ends_with(".pending"))
        {
            return Ok(true);
        }
    }
    Ok(false)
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

fn run_path(root: &Path, run: &str) -> PathBuf {
    root.join(format!("run-{}.json", digest(run.as_bytes())))
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn wall_clock_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn validate_record(record: &Record, actor: &str, key: &str) -> Result<(), String> {
    if !matches!(record.schema_version, 1 | SCHEMA) {
        return Err("unsupported operation journal schema".into());
    }
    if record.actor != actor || record.idempotency_key != key {
        return Err("operation journal identity mismatch".into());
    }
    validate(&record.run_id, 8, 37)?;
    if record.checkpoints.is_empty()
        || record.checkpoints.len() > MAX_EVENTS
        || record.checkpoints.last() != Some(&record.phase)
        || (record.state == State::Succeeded) != record.value.is_some()
        || (record.state == State::NeedsManualAction) && !record.evidence.contains_key("recovery")
    {
        return Err("invalid operation journal state or checkpoints".into());
    }
    if record.schema_version == 1 {
        if !record.events.is_empty() || record.state == State::NeedsManualAction {
            return Err("unexpected fields in legacy operation journal".into());
        }
        return Ok(());
    }
    let mut pending = record.checkpoints.iter().peekable();
    if record.events.is_empty()
        || record.events.len() > MAX_EVENTS
        || record.events.iter().enumerate().any(|(index, event)| {
            if pending.peek().is_some_and(|name| *name == &event.kind) {
                pending.next();
            }
            event.sequence != index as u32 + 1
                || event.kind.is_empty()
                || !matches!(
                    (event.clock_source.as_str(), event.observed_unix_ms),
                    ("legacy_unavailable", None) | ("agentos_wall_clock", Some(_))
                )
        })
        || pending.next().is_some()
    {
        return Err("invalid operation journal event sequence".into());
    }
    Ok(())
}

fn verify_owner(root: &Path, record: &Record) -> Result<(), String> {
    let owner =
        load::<RunOwner>(&run_path(root, &record.run_id))?.ok_or("operation run owner missing")?;
    if owner.actor != record.actor || owner.idempotency_key != record.idempotency_key {
        return Err("operation run owner mismatch".into());
    }
    Ok(())
}

fn load_record(root: &Path, path: &Path, actor: &str, key: &str) -> Result<Option<Record>, String> {
    let Some(record) = load::<Record>(path)? else {
        return Ok(None);
    };
    validate_record(&record, actor, key)?;
    verify_owner(root, &record)?;
    Ok(Some(record))
}

pub fn restore_copy(
    root: &Path,
    actor: &str,
    run: &str,
    key: &str,
    backup: &Path,
    expected: &str,
) -> Result<Record, String> {
    validate(run, 8, 37)?;
    validate(key, 8, 80)?;
    if !backup.is_absolute()
        || expected.len() != 64
        || !expected.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("provide an absolute backup path and the independent SHA-256".into());
    }
    let bytes = read_bytes(backup)?.ok_or("backup file missing")?;
    if !digest(&bytes).eq_ignore_ascii_case(expected) {
        return Err("backup SHA-256 does not match".into());
    }
    let mut record: Record =
        serde_json::from_slice(&bytes).map_err(|_| "malformed backup journal")?;
    validate_record(&record, actor, key)?;
    if record.run_id != run {
        return Err("backup run identity mismatch".into());
    }
    verify_owner(root, &record)?;
    let path = operation_path(root, actor, key);
    let _lock =
        try_operation_lock(&path)?.ok_or("operation_busy: restore cannot replace a held record")?;
    if load_record(root, &path, actor, key).is_ok_and(|value| value.is_some()) {
        return Err("the operation journal is valid and does not need restore".into());
    }
    let current = read_bytes(&path)?;
    let current_sha = current.as_ref().map(|data| digest(data));
    if let Some((sha, data)) = current_sha.as_ref().zip(current.as_ref()) {
        let evidence = root.join(format!("forensic-{sha}.bin"));
        match OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&evidence)
        {
            Ok(mut file) => {
                file.write_all(data)
                    .and_then(|()| file.sync_all())
                    .map_err(io_error)?;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let prior = read_bytes(&evidence)?.ok_or("forensic copy missing")?;
                if digest(&prior) != *sha {
                    return Err("forensic copy does not match damaged journal".into());
                }
            }
            Err(error) => return Err(io_error(error)),
        }
    }
    record.state = State::Unknown;
    record.value = None;
    record.evidence.insert(
        "backup_restore".into(),
        serde_json::json!({
            "backup_sha256": expected.to_ascii_lowercase(),
            "damaged_sha256": current_sha,
            "requires_read_only_reconciliation": true,
        }),
    );
    record.write_event("verified_backup_restored_for_readback")?;
    save(&path, &record)?;
    Ok(record)
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(error)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err("operation journal exceeds the size limit".into());
    }
    Ok(Some(bytes))
}

fn load<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>, String> {
    read_bytes(path)?
        .map(|bytes| {
            serde_json::from_slice(&bytes).map_err(|_| "malformed operation journal".into())
        })
        .transpose()
}

fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    save_with(path, value, File::sync_all, |pending, final_path| {
        fs::rename(pending, final_path)
    })
}

fn save_with<T: Serialize>(
    path: &Path,
    value: &T,
    sync: impl FnOnce(&File) -> io::Result<()>,
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|_| "cannot encode operation journal")?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err("operation journal exceeds the size limit".into());
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pending = path.with_extension(format!("{}-{nonce}.pending", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&pending)
        .map_err(|error| format!("create journal staging: {error}"))?;
    let outcome = match file.write_all(&bytes) {
        Ok(()) => sync(&file).map_err(|error| format!("sync journal staging: {error}")),
        Err(error) => Err(format!(
            "write journal staging (persisted {} of {} bytes): {error}",
            file.metadata().map(|item| item.len()).unwrap_or(0),
            bytes.len()
        )),
    };
    drop(file);
    if let Err(error) = outcome.and_then(|()| {
        publish(&pending, path).map_err(|error| format!("publish journal staging: {error}"))
    }) {
        let _ = fs::remove_file(&pending);
        return Err(error);
    }
    #[cfg(unix)]
    File::open(path.parent().ok_or("missing journal parent")?)
        .and_then(|directory| directory.sync_all())
        .map_err(io_error)?;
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
        let Start::Run(left) = begin(&root.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap()
        else {
            panic!("first lease missing");
        };
        let Start::Run(right) = begin(&root.0, "codex", "MALL-RUN-02", "MALL-KEY-02").unwrap()
        else {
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
            let attempts: Vec<_> = ["codex", "deepseek"]
                .into_iter()
                .map(|actor| {
                    let signal = Arc::clone(&start);
                    let path = &root.0;
                    scope.spawn(move || {
                        signal.wait();
                        begin(path, actor, "MALL-RUN-01", "MALL-KEY-01")
                    })
                })
                .collect();
            attempts
                .into_iter()
                .map(|call| call.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            outcomes
                .iter()
                .filter(|result| matches!(result, Ok(Start::Run(_))))
                .count(),
            1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|result| result
                    .as_ref()
                    .is_err_and(|error| error.starts_with("run_conflict")))
                .count(),
            1
        );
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

    #[test]
    fn rejects_wire_corruption_and_restores_verified_backup_to_unknown() {
        let fixture = TestRoot::new();
        let actor = "codex";
        let run = "MALL-RUN-01";
        let key = "MALL-KEY-01";
        let Start::Run(mut lease) = begin(&fixture.0, actor, run, key).unwrap() else {
            panic!("lease")
        };
        lease.checkpoint("creating_order").unwrap();
        drop(lease);
        let path = operation_path(&fixture.0, actor, key);
        let canonical = get(&fixture.0, actor, key).unwrap().unwrap();
        let backup = fixture.0.join("trusted-backup.json");
        let original = fs::read(&path).unwrap();
        fs::write(&backup, &original).unwrap();
        let expected = digest(&original);
        let change = |field: &str, value: Value| {
            let mut item = serde_json::to_value(&canonical).unwrap();
            item[field] = value;
            serde_json::to_vec(&item).unwrap()
        };
        let mut missing = serde_json::to_value(&canonical).unwrap();
        missing.as_object_mut().unwrap().remove("phase");
        for (case, damaged) in [
            ("truncated_json", b"{\"actor\":".to_vec()),
            ("invalid_utf8", vec![0xff, 0x00, 0xff]),
            ("unknown_schema", change("schema_version", json!(65535))),
            (
                "required_field_absent",
                serde_json::to_vec(&missing).unwrap(),
            ),
            ("actor_mismatch", change("actor", json!("deepseek"))),
            ("run_index_mismatch", change("run_id", json!("MALL-RUN-02"))),
            (
                "key_mismatch",
                change("idempotency_key", json!("MALL-OTHER-KEY")),
            ),
            (
                "forged_event_sequence",
                change(
                    "events",
                    json!([{
                        "sequence": 7, "kind":"initialized", "observed_unix_ms":1,
                        "clock_source":"agentos_wall_clock"
                    }]),
                ),
            ),
        ] {
            fs::write(&path, &damaged).unwrap();
            assert!(begin(&fixture.0, actor, run, key).is_err(), "{case}");
            assert!(get(&fixture.0, actor, key).is_err(), "{case}");
            assert!(reconcile(&fixture.0, actor, key).is_err(), "{case}");
            assert_eq!(fs::read(&path).unwrap(), damaged);
            assert!(restore_copy(&fixture.0, actor, run, key, &backup, &"0".repeat(64)).is_err());
            assert_eq!(fs::read(&path).unwrap(), damaged);
            let restored = restore_copy(&fixture.0, actor, run, key, &backup, &expected).unwrap();
            assert_eq!(restored.state, State::Unknown);
            assert!(restored.value.is_none());
            assert_eq!(
                fs::read(fixture.0.join(format!("forensic-{}.bin", digest(&damaged)))).unwrap(),
                damaged
            );
            assert!(
                matches!(begin(&fixture.0, actor, run, key).unwrap(), Start::Seen(record) if record.state == State::Unknown)
            );
            println!(
                "{case}: rejected, original SHA-256 {}, restored to UNKNOWN with backup {}",
                digest(&damaged),
                expected
            );
        }
    }

    #[test]
    fn pending_and_orphaned_reservation_cannot_authorize_work() {
        let fixture = TestRoot::new();
        fs::create_dir_all(&fixture.0).unwrap();
        let path = operation_path(&fixture.0, "codex", "MALL-KEY-01");
        let pending = path.with_extension("test.pending");
        fs::write(&pending, b"partial").unwrap();
        assert!(
            begin(&fixture.0, "codex", "MALL-RUN-01", "MALL-KEY-01")
                .err()
                .unwrap()
                .starts_with("journal_pending")
        );
        assert_eq!(fs::read(&pending).unwrap(), b"partial");
        fs::remove_file(pending).unwrap();
        let Start::Run(lease) = begin(&fixture.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap()
        else {
            panic!("lease")
        };
        assert!(path.with_extension("lock").is_file());
        assert!(
            reconcile(&fixture.0, "codex", "MALL-KEY-01")
                .err()
                .unwrap()
                .starts_with("operation_busy")
        );
        drop(lease);
        assert!(path.with_extension("lock").is_file());
        assert_eq!(
            get(&fixture.0, "codex", "MALL-KEY-01")
                .unwrap()
                .unwrap()
                .state,
            State::Unknown
        );
        fs::remove_file(&path).unwrap();
        assert!(
            begin(&fixture.0, "codex", "MALL-RUN-01", "MALL-KEY-01")
                .err()
                .unwrap()
                .starts_with("journal_record_missing")
        );
    }

    #[test]
    fn migrates_legacy_checkpoints_without_inventing_historical_timestamps() {
        let fixture = TestRoot::new();
        let Start::Run(lease) = begin(&fixture.0, "codex", "MALL-RUN-01", "MALL-KEY-01").unwrap()
        else {
            panic!("lease")
        };
        let path = operation_path(&fixture.0, "codex", "MALL-KEY-01");
        let mut prior = serde_json::to_value(&lease.record).unwrap();
        prior.as_object_mut().unwrap().remove("schema_version");
        prior.as_object_mut().unwrap().remove("events");
        drop(lease);
        fs::write(&path, serde_json::to_vec(&prior).unwrap()).unwrap();
        let current = get(&fixture.0, "codex", "MALL-KEY-01").unwrap().unwrap();
        assert_eq!(current.schema_version, 2);
        assert_eq!(current.events[0].clock_source, "legacy_unavailable");
        assert_eq!(current.events[0].observed_unix_ms, None);
        assert_eq!(current.events[1].sequence, 2);
        assert_eq!(current.events[1].kind, "interrupted_adapter");
    }

    #[test]
    fn simulated_sync_and_rename_failures_preserve_last_published_record() {
        let fixture = TestRoot::new();
        fs::create_dir_all(&fixture.0).unwrap();
        let path = fixture.0.join("journal.json");
        save(&path, &json!({"checkpoint":1})).unwrap();
        let before = fs::read(&path).unwrap();
        let next = json!({"checkpoint":2});
        let error = save_with(
            &path,
            &next,
            |_| Err(io::Error::other("injected sync error")),
            |_, _| panic!("failed sync cannot publish"),
        )
        .unwrap_err();
        assert!(error.starts_with("sync journal staging"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), before);
        let error = save_with(&path, &next, File::sync_all, |_, _| {
            Err(io::Error::other("injected rename error"))
        })
        .unwrap_err();
        assert!(error.starts_with("publish journal staging"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(!has_pending(&path).unwrap());
        println!("simulated_sync_and_rename: {} preserved", digest(&before));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires the bounded tmpfs fixture mounted by mall-journal-disk-025.ps1"]
    fn real_disk_exhaustion_preserves_last_published_record() {
        let root =
            Path::new(r"\\wsl.localhost\AgentOS-Mall-Hardening-025\mnt\agentos-mall-disk-025");
        assert_eq!(
            fs::read_to_string(root.join(".owned")).unwrap().trim(),
            "agentos-mall-disk-025"
        );
        let path = root.join("journal-fixture.json");
        assert!(!path.exists(), "use a fresh bounded volume");
        save(&path, &json!({"checkpoint":1})).unwrap();
        let before = fs::read(&path).unwrap();
        let new_value = json!({"checkpoint":2, "fixture":"x".repeat(24 * 1024)});

        let mut inodes = Vec::new();
        for i in 0..32 {
            let file = root.join(format!("inode-fixture-{i}"));
            match File::create_new(&file) {
                Ok(_) => inodes.push(file),
                Err(_) => break,
            }
        }
        assert!(!inodes.is_empty() && inodes.len() < 32);
        let error = save(&path, &new_value).unwrap_err();
        assert!(error.starts_with("create journal staging"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), before);
        println!(
            "actual exhausted inodes: {error}, baseline {}",
            digest(&before)
        );
        for file in inodes {
            fs::remove_file(file).unwrap();
        }

        let filler = root.join("block-fixture.bin");
        let mut file = File::create_new(&filler).unwrap();
        let mut blocks_written = 0;
        for _ in 0..32 {
            match file.write_all(&[0x41; 4096]) {
                Ok(()) => blocks_written += 1,
                Err(_) => break,
            }
        }
        assert!((2..32).contains(&blocks_written));
        file.set_len((blocks_written - 1) * 4096).unwrap();
        drop(file);
        let error = save(&path, &new_value).unwrap_err();
        assert!(
            error.starts_with("write journal staging (persisted "),
            "{error}"
        );
        assert!(!error.contains("persisted 0 of "), "{error}");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(!has_pending(&path).unwrap());
        println!(
            "actual partial staging write: {error}, baseline {}",
            digest(&before)
        );
        fs::remove_file(filler).unwrap();
        save(&path, &new_value).unwrap();
        assert_eq!(load::<Value>(&path).unwrap().unwrap(), new_value);
        println!(
            "space restored: committed checkpoint 2, SHA-256 {}",
            digest(&fs::read(&path).unwrap())
        );
    }
}
