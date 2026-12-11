//! Offline attribution of a fixed, explicitly marked client preflight and an Odoo purchase read.
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
};

const NA: &str = "unavailable";
type R<T> = Result<T, String>;
fn must(value: bool, message: &str) -> R<()> {
    if value { Ok(()) } else { Err(message.into()) }
}
fn number(x: &Value) -> R<u64> {
    x.as_u64().ok_or("missing unsigned measurement".into())
}
fn string(x: &Value) -> R<&str> {
    x.as_str()
        .filter(|s| !s.is_empty())
        .ok_or("missing measured identifier".into())
}
fn array(x: &Value) -> R<&Vec<Value>> {
    x.as_array().ok_or("missing evidence array".into())
}
fn verify_window(domain: &str, other: &str, start: u64, t: u64, end: u64) -> R<()> {
    must(
        domain == other && domain != NA,
        "different or unknown clocks",
    )?;
    must(
        start <= t && t <= end,
        "event outside measured operation bracket",
    )
}
fn valid_op(op: &str) -> bool {
    let b = op.as_bytes();
    b.len() == 18
        && b.starts_with(b"p1c-")
        && b[4..14].iter().all(|x| x.is_ascii_hexdigit())
        && b[14] == b'-'
        && b[15..].iter().all(u8::is_ascii_digit)
}
fn proc_equal(a: &Value, b: &Value) -> bool {
    [
        "host",
        "boot",
        "pid_namespace",
        "pid",
        "process_start_time",
        "executable",
    ]
    .iter()
    .all(|&k| !a[k].is_null() && a[k] != NA && a[k] == b[k])
}

struct Timeline<'a> {
    op: &'a str,
    events: Vec<Value>,
}
impl Timeline<'_> {
    fn push(
        &mut self,
        source: &str,
        kind: &str,
        time: &Value,
        domain: &str,
        metadata: Value,
        ident: &Value,
        reference: String,
    ) {
        let mut e = json!({"event_id":format!("{}:{}",self.op,self.events.len()+1),"operation_id":self.op,"correlation_id":self.op,"source":source,"event_type":kind,"timestamp":time,"clock_domain":domain,"payload_metadata":metadata,"evidence_ref":reference});
        for k in [
            "host_id",
            "vm_id",
            "kernel_boot_id",
            "container_id",
            "cgroup_id",
            "pid_namespace",
            "pid",
            "process_start_time",
            "executable",
            "build_id",
            "browser_context_id",
            "page_id",
            "request_id",
            "window_id",
            "element_id",
        ] {
            e[k] = ident.get(k).cloned().unwrap_or_else(|| json!(NA));
        }
        self.events.push(e)
    }
}

fn correlate(d: &Value, evidence: &str) -> R<Vec<Value>> {
    let j = &d["joint"];
    let rows = array(&j["rows"])?;
    let ui = array(&j["browser"])?;
    let raw = array(&j["kernel_events"])?;
    let receipts = array(&d["server_receipts"])?;
    must(
        rows.len() == 100 && ui.len() == rows.len() && receipts.len() == rows.len(),
        "incomplete or duplicate batch",
    )?;
    let p = &j["identity"];
    let c = &d["container"];
    let cp = &c["process"];
    must(
        !proc_equal(p, &j["negative_identity"]),
        "fixture and negative identity collide",
    )?;
    let boot = string(&p["boot"])?;
    let domain = format!("linux-monotonic-ns:{boot}");
    must(
        d["host"] == p["host"] && d["boot"] == p["boot"],
        "fixture outside collector host/boot scope",
    )?;
    for k in [
        "host",
        "boot",
        "pid",
        "pid_namespace",
        "process_start_time",
        "executable",
    ] {
        must(!p[k].is_null() && p[k] != NA, "incomplete process identity")?;
    }
    must(
        c["engine_pid"] == cp["pid"]
            && cp["nspid"].as_array().and_then(|v| v.last()) == Some(&c["inside_pid"])
            && c["inside_namespace"] == format!("pid:[{}]", number(&cp["pid_namespace"])?)
            && string(&cp["cgroup"])?.contains(string(&c["id"])?),
        "container namespace mapping mismatch",
    )?;
    let mut source_counts = HashMap::new();
    let mut kernel = HashMap::new();
    for row in raw {
        let kind = string(&row["kind"])?;
        must(
            ["file", "net", "entry", "exit"].contains(&kind),
            "unknown probe kind",
        )?;
        must(row["pid"] == p["pid"], "event from another process")?;
        if let Some(claim) = row.get("scope") {
            must(proc_equal(claim, p), "event process identity mismatch")?;
        }
        if let Some(clock) = row.get("clock_domain") {
            must(clock == &domain, "event from another clock domain")?;
        }
        *source_counts.entry(kind).or_insert(0u64) += 1;
        must(
            kernel.insert((number(&row["seq"])?, kind), row).is_none(),
            "duplicate kernel delivery",
        )?;
    }
    for kind in ["file", "net", "entry", "exit"] {
        must(
            source_counts.get(kind) == Some(&(rows.len() as u64))
                && number(&j["kernel_counts"][kind])? == rows.len() as u64,
            "missing or extra kernel delivery",
        )?;
    }
    let mut server = HashMap::new();
    for r in receipts {
        must(
            server.insert(string(&r["operation"])?, r).is_none(),
            "duplicate Web server receipt",
        )?;
    }
    let mut results = Vec::new();
    let mut used_requests = HashSet::new();
    let context = string(&d["browser_identity"]["context"])?;
    let page = string(&d["browser_identity"]["page"])?;
    for (idx, row) in rows.iter().enumerate() {
        let seq = idx as u64 + 1;
        let browser = &ui[idx];
        let op = string(&browser["op"])?;
        must(
            valid_op(op)
                && op == format!("{}-{seq:03}", string(&d["prefix"])?)
                && number(&row["seq"])? == seq,
            "operation identifier or sequence mismatch",
        )?;
        let srv = server
            .get(op)
            .ok_or("missing operation-tagged Odoo receipt")?;
        let req = &browser["request"];
        let res = &browser["response"];
        let request_id = string(&req["id"])?;
        must(
            req["id"] == res["id"] && used_requests.insert(request_id),
            "unpaired or reused CDP request ID",
        )?;
        let req_t = req["t"].as_f64().ok_or("missing CDP clock")?;
        let res_t = res["t"].as_f64().ok_or("missing CDP clock")?;
        must(
            res_t >= req_t
                && res["status"] == 200
                && srv["http_status"] == 200
                && srv["container_pid"] == c["inside_pid"],
            "response, status or mapped server PID mismatch",
        )?;
        must(
            browser["ok"] == true
                && browser["row"]
                    == json!({"id":1,"name":"P00001","state":"purchase","amount_total":28.75,"amount_tax":3.75,"amount_untaxed":25}),
            "business field mismatch",
        )?;
        let begin = number(&row["begin"])?;
        let end = number(&row["end"])?;
        let ld = array(&row["ld"])?;
        must(
            ld.len() == 1 && ld[0]["seq"] == seq,
            "missing, extra or misattributed fixture LD delivery",
        )?;
        let mut ordered = Vec::new();
        for (kind, source, typ) in [
            ("entry", "uprobe", "function.entry"),
            ("file", "eBPF", "file.openat"),
            ("net", "eBPF", "network.connect"),
            ("ld", "LD_PRELOAD", "function.private_marker"),
            ("exit", "uretprobe", "function.return"),
        ] {
            let e = if kind == "ld" {
                &ld[0]
            } else {
                *kernel.get(&(seq, kind)).ok_or("missing expected source")?
            };
            let t = number(&e["ts"])?;
            verify_window(&domain, &domain, begin, t, end)?;
            must(number(&e["recv"])? >= t, "delivery before source")?;
            if kind == "entry" {
                must(e["value"] == seq, "entry argument contradicts operation")?
            }
            if kind == "exit" {
                must(e["value"] == seq + 7, "return value contradicts operation")?
            }
            ordered.push((t, kind, source, typ, e));
        }
        must(
            ordered.windows(2).all(|v| v[0].0 <= v[1].0),
            "unexpected ordering inside fixed fixture",
        )?;
        must(row["value"] == seq + 7, "fixture result mismatch")?;
        let base = format!("{evidence}#/joint/rows/{idx}");
        let bref = format!("{evidence}#/joint/browser/{idx}");
        let mut timeline = Timeline { op, events: vec![] };
        let linux = json!({"host_id":d["host"],"kernel_boot_id":d["boot"],"vm_id":"fedora-wsl"});
        let client = json!({"host_id":d["host"],"kernel_boot_id":d["boot"],"vm_id":"fedora-wsl","pid_namespace":p["pid_namespace"],"pid":p["pid"],"process_start_time":p["process_start_time"],"executable":p["executable"],"build_id":d["fixture_build_id"]});
        let mut bident = json!({"browser_context_id":context,"page_id":page,"element_id":"read"});
        let bound = json!({"host_id":d["host"],"kernel_boot_id":d["boot"],"vm_id":"fedora-wsl","container_id":c["id"],"pid_namespace":cp["pid_namespace"],"pid":c["inside_pid"],"process_start_time":cp["process_start_time"],"executable":cp["executable"]});
        let s = number(&row["coordinator_start"])?;
        let f = number(&row["coordinator_end"])?;
        must(s <= begin && end <= f, "coordinator scope mismatch")?;
        timeline.push(
            "coordinator",
            "operation.start",
            &json!(s),
            &domain,
            json!({"sequence":seq}),
            &linux,
            base.clone(),
        );
        for (t, kind, source, typ, e) in ordered {
            let mut id = client.clone();
            if let Some(cg) = e.get("cgroup") {
                id["cgroup_id"] = cg.clone();
            }
            let reference = if kind == "ld" {
                format!("{base}/ld/0")
            } else {
                format!(
                    "{evidence}#/joint/kernel_events/{}",
                    raw.iter().position(|v| std::ptr::eq(v, e)).unwrap()
                )
            };
            timeline.push(source,typ,&json!(t),&domain,json!({"sequence":seq,"scope":"owned client preflight","value":e["value"].as_u64(),"received_monotonic_ns":e["recv"]}),&id,reference);
        }
        let node_clock = format!("windows-node-hrtime-ns:{context}");
        let cdp_clock = format!("chromium-network-monotonic-seconds:{context}");
        timeline.push(
            "Playwright",
            "browser.action",
            &browser["start_ns"],
            &node_clock,
            json!({"control":"Verify P00001","surface":"owned test UI"}),
            &bident,
            bref.clone(),
        );
        bident["request_id"] = json!(request_id);
        timeline.push(
            "CDP",
            "browser.request",
            &req["t"],
            &cdp_clock,
            json!({"model":"purchase.order","method":"read"}),
            &bident,
            bref.clone(),
        );
        timeline.push("Docker/Odoo","container.business_request",&srv["wall_text"],"odoo-log-wall:timezone-unavailable",json!({"status":200,"native_record":1,"engine_pid":c["engine_pid"],"namespace_mapping":cp["nspid"]}),&bound,format!("{evidence}#/server_receipts/{}",receipts.iter().position(|v|v==*srv).unwrap()));
        timeline.push(
            "CDP",
            "browser.response",
            &res["t"],
            &cdp_clock,
            json!({"status":200}),
            &bident,
            bref.clone(),
        );
        timeline.push(
            "Odoo/Playwright",
            "business.verify",
            &browser["end_ns"],
            &node_clock,
            browser["row"].clone(),
            &bident,
            bref,
        );
        timeline.push(
            "coordinator",
            "operation.complete",
            &json!(f),
            &domain,
            json!({"verified":true}),
            &linux,
            base,
        );
        results.push(json!({"operation_id":op,"erp_instance_id":"odoo-p1","role":"reader","events":timeline.events,"coverage":{"operation":"verified read","fixture":"correlated by deterministic step and same-boot bracket","odoo_handler":"matched unique operation tag and namespace mapping","db_change":NA,"erp_native_function":NA,"time_order":"semantic milestones; no cross-domain duration"}}));
    }
    Ok(results)
}

fn private_dir(p: &Path) -> R<()> {
    if !p.exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(p)
            .map_err(|e| e.to_string())?;
    }
    let m = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
    must(
        m.is_dir() && m.mode() & 0o077 == 0,
        "private directory required",
    )
}
fn save_private(base: &Path, row: &Value) -> R<()> {
    private_dir(base)?;
    let directory = base.join("odoo-p1");
    private_dir(&directory)?;
    let directory = directory.join("timelines");
    private_dir(&directory)?;
    let id = string(&row["operation_id"])?;
    must(valid_op(id), "invalid operation")?;
    let data = serde_json::to_vec(row).map_err(|e| e.to_string())?;
    must(data.len() <= 4 * 1024 * 1024, "timeline exceeds 4 MiB")?;
    let dest = directory.join(format!("{id}.json"));
    if dest.exists() {
        let m = fs::symlink_metadata(&dest).map_err(|e| e.to_string())?;
        must(
            m.is_file()
                && m.mode() & 0o077 == 0
                && fs::read(dest).map_err(|e| e.to_string())? == data,
            "conflicting existing timeline",
        )?;
        return Ok(());
    }
    let tmp = directory.join(format!(".{id}.{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let written = (|| {
        file.write_all(&data)?;
        file.sync_all()?;
        fs::hard_link(&tmp, &dest)
    })();
    fs::remove_file(tmp).map_err(|e| e.to_string())?;
    written.map_err(|e| e.to_string())
}
fn main() -> std::process::ExitCode {
    let run = || -> R<()> {
        let mut args = env::args().skip(1);
        let path = args
            .next()
            .ok_or("usage: agentos-p1-correlation RAW [--export]")?;
        let publish = match args.next().as_deref() {
            None => false,
            Some("--export") => true,
            _ => return Err("unknown option".into()),
        };
        must(args.next().is_none(), "unexpected argument")?;
        let m = fs::metadata(&path).map_err(|e| e.to_string())?;
        must(m.len() <= 32 * 1024 * 1024, "raw file exceeds limit")?;
        let evidence = if Path::new(&path).file_name().is_some_and(|x|x=="correlation-repeat-raw.json") {"correlation-repeat-raw.json"} else {"correlation-raw.json"};
        let data: Value = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let rows = correlate(&data, evidence)?;
        if publish {
            let root = env::var("AGENTOS_P1_STATE").map_err(|_| "AGENTOS_P1_STATE missing")?;
            for r in &rows {
                save_private(Path::new(&root), r)?;
            }
        }
        println!(
            "{}",
            json!({"verified":rows.len(),"events_per_operation":rows[0]["events"].as_array().unwrap().len(),"example":rows[0],"last":rows.last().unwrap()["operation_id"]})
        );
        Ok(())
    };
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cross_clock() {
        assert!(verify_window("linux:one", "linux:two", 1, 3, 5).is_err());
        assert!(verify_window("unavailable", "unavailable", 1, 3, 5).is_err());
    }
    #[test]
    fn reused_pid() {
        let p = json!({"host":"h","boot":"b","pid_namespace":3,"pid":1,"process_start_time":90,"executable":"fixture"});
        let mut q = p.clone();
        q["process_start_time"] = json!(91);
        assert!(!proc_equal(&p, &q));
        q = p.clone();
        q["pid_namespace"] = json!(4);
        assert!(!proc_equal(&p, &q));
    }
}
