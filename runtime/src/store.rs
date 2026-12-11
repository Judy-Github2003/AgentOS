use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Store(pub PathBuf);

#[derive(Debug)]
pub struct Entry {
    pub id: String,
    pub key: String,
    pub tool: String,
    pub digest: String,
    pub args: Value,
    pub expected: String,
    pub role: String,
    pub state: String,
    pub reply: Value,
    pub created: String,
    pub updated: String,
}

impl Entry {
    pub fn public(&self, instance: &str, version: &str) -> Value {
        json!({"operation_id":self.id,"state":self.state,"tool":self.tool,
            "reply":self.reply,"expected_state":self.expected,
            "object_type":"BusinessOperation","standard_id":format!("urn:agentos:lab:{instance}:BusinessOperation:{}",self.id),
            "raw_id":self.id,"erp_type":instance.trim_end_matches("-p1"),"erp_instance_id":instance,
            "erp_version":version,"source_evidence":{"store":"runtime.sqlite3","table":"operations"},
            "created_at":self.created,"updated_at":self.updated,"verification_status":self.state})
    }
}

type Db<T> = rusqlite::Result<T>;

impl Store {
    pub fn new(dir: &Path) -> Db<Self> {
        let s = Self(dir.join("runtime.sqlite3"));
        let c = s.open()?;
        c.execute_batch("PRAGMA journal_mode=WAL;
          CREATE TABLE IF NOT EXISTS ledger_identity(singleton INTEGER PRIMARY KEY CHECK(singleton=1),
            uuid TEXT NOT NULL UNIQUE);
          INSERT OR IGNORE INTO ledger_identity(singleton,uuid) VALUES(1,lower(hex(randomblob(16))));
          CREATE TABLE IF NOT EXISTS operations(
            id TEXT PRIMARY KEY, idem TEXT NOT NULL UNIQUE, tool TEXT NOT NULL, digest TEXT NOT NULL,
            args TEXT NOT NULL, expected TEXT NOT NULL, role TEXT NOT NULL, state TEXT NOT NULL,
            reply TEXT NOT NULL DEFAULT 'null', created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
          CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, op TEXT NOT NULL,
            kind TEXT NOT NULL, tool TEXT NOT NULL, ts TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')));
          CREATE INDEX IF NOT EXISTS events_op_seq ON events(op,seq);
          CREATE TABLE IF NOT EXISTS refusals(seq INTEGER PRIMARY KEY AUTOINCREMENT,
            role TEXT NOT NULL, tool TEXT NOT NULL, claimed_op TEXT, code TEXT NOT NULL,
            ts TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);")?;
        Ok(s)
    }
    pub fn open(&self) -> Db<Connection> {
        let c = Connection::open(&self.0)?;
        c.busy_timeout(Duration::from_secs(8))?;
        Ok(c)
    }
    pub fn find(&self, id: &str, by_key: bool) -> Db<Option<Entry>> {
        let column = if by_key { "idem" } else { "id" };
        let sql = format!(
            "SELECT id,idem,tool,digest,args,expected,role,state,reply,created,updated FROM operations WHERE {column}=?1"
        );
        self.open()?
            .query_row(&sql, [id], |r| {
                let parse = |i| -> Db<Value> {
                    serde_json::from_str(&r.get::<_, String>(i)?).map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            i,
                            rusqlite::types::Type::Text,
                            Box::new(e),
                        )
                    })
                };
                Ok(Entry {
                    id: r.get(0)?,
                    key: r.get(1)?,
                    tool: r.get(2)?,
                    digest: r.get(3)?,
                    args: parse(4)?,
                    expected: r.get(5)?,
                    role: r.get(6)?,
                    state: r.get(7)?,
                    reply: parse(8)?,
                    created: r.get(9)?,
                    updated: r.get(10)?,
                })
            })
            .optional()
    }
    pub fn reserve(&self, e: &Entry) -> Db<()> {
        let mut c = self.open()?;
        let t = c.transaction()?;
        t.execute(
            "INSERT INTO operations(id,idem,tool,digest,args,expected,role,state)
            VALUES(?,?,?,?,?,?,?,'PENDING')",
            params![
                e.id,
                e.key,
                e.tool,
                e.digest,
                e.args.to_string(),
                e.expected,
                e.role
            ],
        )?;
        for stage in ["CREATED", "PENDING"] {
            t.execute(
                "INSERT INTO events(op,kind,tool) VALUES(?,?,?)",
                params![e.id, stage, e.tool],
            )?;
        }
        t.commit()
    }
    pub fn finish(&self, e: &Entry, state: &str, reply: &Value) -> Db<()> {
        let mut c = self.open()?;
        let t = c.transaction()?;
        t.execute(
            "UPDATE operations SET state=?,reply=?,updated=CURRENT_TIMESTAMP WHERE id=?",
            params![state, reply.to_string(), e.id],
        )?;
        t.execute(
            "INSERT INTO events(op,kind,tool) VALUES(?,?,?)",
            params![e.id, state, e.tool],
        )?;
        t.commit()
    }
    pub fn events(&self, op: &str, after: i64, limit: u32) -> Db<Vec<Value>> {
        let c = self.open()?;
        let mut q = c.prepare(
            "SELECT seq,kind,ts,tool FROM events WHERE op=? AND seq>? ORDER BY seq LIMIT ?",
        )?;
        q.query_map(params![op,after,limit],|r|Ok(json!({"sequence":r.get::<_,i64>(0)?,
            "operation_id":op,"correlation_id":op,"event_type":r.get::<_,String>(1)?,
            "timestamp":r.get::<_,String>(2)?,"clock_domain":"runtime.utc","source":"business-runtime",
            "payload_metadata":{"tool":r.get::<_,String>(3)?}})))?.collect()
    }
    pub fn refusal(&self, role: &str, tool: &str, claimed: Option<&str>, code: &str) -> Db<()> {
        self.open()?.execute(
            "INSERT INTO refusals(role,tool,claimed_op,code) VALUES(?,?,?,?)",
            params![role, tool, claimed, code],
        )?;
        Ok(())
    }
}
