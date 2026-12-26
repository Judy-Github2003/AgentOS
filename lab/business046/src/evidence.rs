//! This module is shared verbatim with Studio. Recalculate from the events,
//! never trust a verdict supplied by the input file or a system signal.
use serde_json::{Value as V, json};
use std::collections::{BTreeMap, BTreeSet};
type Result<T> = std::result::Result<T, String>;
fn text<'a>(v: &'a V, k: &str, id: bool) -> Result<&'a str> {
    let s = v[k].as_str().ok_or_else(|| format!("事件缺少 {k}"))?;
    if s.trim().is_empty()
        || s.len() > if id { 128 } else { 512 }
        || s.chars().any(char::is_control)
        || (id
            && !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)))
    {
        return Err(format!("事件字段 {k} 无效"));
    }
    Ok(s)
}
pub fn summarize(v: &V) -> Result<V> {
    if v["schema"] != "agentos.evidence.v1" {
        return Err("请选择联合核验记录。".into());
    }
    let events = v["events"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 20000)
        .ok_or("事件数量应为 1 至 20000 条")?;
    let mut groups = BTreeMap::<&str, Vec<&V>>::new();
    let mut owners = BTreeMap::<&str, BTreeSet<&str>>::new();
    for e in events {
        let op = text(e, "operation", true)?;
        let req = text(e, "request", true)?;
        let kind = text(e, "kind", true)?;
        let source = text(e, "source", true)?;
        if !matches!(
            source,
            "browser" | "api" | "app" | "desktop" | "kernel" | "etw" | "ledger"
        ) || !matches!(
            kind,
            "intent" | "effect" | "readback" | "verify" | "signal" | "reject" | "unknown"
        ) || (kind == "verify") != (source == "ledger")
            || (matches!(source, "kernel" | "etw") && kind != "signal")
        {
            return Err("事件类型与来源不匹配。".into());
        }
        text(e, "entity", false)?;
        text(e, "value", false)?;
        groups.entry(op).or_default().push(e);
        owners.entry(req).or_default().insert(op);
    }
    let mut rows = vec![];
    let mut counts = BTreeMap::<&str, usize>::new();
    for (op, items) in groups {
        let mut kinds = BTreeMap::<&str, usize>::new();
        let mut sources = BTreeSet::new();
        let mut requests = BTreeSet::new();
        let mut signals = 0;
        for e in &items {
            let kind = e["kind"].as_str().unwrap();
            if kind != "signal" {
                *kinds.entry(kind).or_default() += 1
            } else {
                signals += 1
            }
            requests.insert(e["request"].as_str().unwrap());
            sources.insert(e["source"].as_str().unwrap());
        }
        let has = |name: &str| kinds.contains_key(name);
        let intent = items
            .iter()
            .copied()
            .find(|e| e["kind"] == "intent")
            .unwrap_or(items[0]);
        let mut reasons = vec![];
        if requests.len() != 1 || requests.iter().any(|r| owners[r].len() != 1) {
            reasons.push("REQUEST_MISMATCH")
        }
        if kinds.values().any(|n| *n > 1) {
            reasons.push("DUPLICATE_EVENT")
        }
        if items.iter().any(|e| e["entity"] != intent["entity"]) {
            reasons.push("ENTITY_MISMATCH")
        }
        if items.iter().any(|e| {
            matches!(e["kind"].as_str(), Some("effect" | "readback" | "verify"))
                && e["value"] != intent["value"]
        }) {
            reasons.push("VALUE_MISMATCH")
        }
        if ["unknown", "reject", "effect"]
            .iter()
            .filter(|k| has(k))
            .count()
            > 1
            || (has("reject") && (has("verify") || has("readback")))
        {
            reasons.push("CONTRADICTORY_OUTCOME")
        }
        let status = if !reasons.is_empty() {
            "CONFLICT"
        } else if !has("intent") {
            reasons.push("NO_INTENT");
            "UNKNOWN"
        } else if has("reject") {
            "REJECTED"
        } else if has("unknown") && has("verify") {
            reasons.push("DISPATCH_UNKNOWN");
            "RECONCILED"
        } else if has("unknown") || !has("effect") {
            reasons.push("NO_CONFIRMED_EFFECT");
            "UNKNOWN"
        } else if has("readback") && has("verify") {
            "VERIFIED"
        } else {
            if !has("readback") {
                reasons.push("NO_READBACK")
            }
            if !has("verify") {
                reasons.push("NO_INDEPENDENT_RECORD")
            }
            "PARTIAL"
        };
        *counts.entry(status).or_default() += 1;
        rows.push(json!({"operation":op,"requests":requests,"entity":intent["entity"],"expected":intent["value"],"status":status,
    "sources":sources,"signals":signals,"kinds":kinds,"reasons":reasons,"originalUnknown":has("unknown"),"autoRetry":false}));
    }
    Ok(json!({"schema":"agentos.review.v1","eventCount":events.len(),"counts":counts,"rows":rows}))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(kind: &str, source: &str) -> V {
        json!({"operation":"o1","request":"r1","entity":"item","value":"5","kind":kind,"source":source})
    }
    fn set() -> V {
        json!({"schema":"agentos.evidence.v1","events":[row("intent","browser"),row("effect","api"),row("readback","browser"),row("verify","ledger")]})
    }
    fn check(v: &V, s: &str) {
        assert_eq!(summarize(v).unwrap()["rows"][0]["status"], s)
    }
    #[test]
    fn matched_or_missing() {
        let mut v = set();
        check(&v, "VERIFIED");
        let a = v["events"].as_array_mut().unwrap();
        a.pop();
        a.push(row("signal", "kernel"));
        check(&v, "PARTIAL");
        v["events"][1] = row("unknown", "api");
        check(&v, "UNKNOWN");
        v["events"][3] = row("verify", "ledger");
        check(&v, "RECONCILED");
        let r = summarize(&v).unwrap();
        assert_eq!(r["rows"][0]["originalUnknown"], true);
        assert_eq!(r["rows"][0]["autoRetry"], false)
    }
    #[test]
    fn conflicts() {
        for k in ["entity", "request", "value"] {
            let mut v = set();
            v["events"][3][k] = json!("different");
            check(&v, "CONFLICT")
        }
        let mut v = set();
        v["events"]
            .as_array_mut()
            .unwrap()
            .push(row("verify", "ledger"));
        check(&v, "CONFLICT");
        v = set();
        v["events"][3]["operation"] = json!("another");
        check(&v, "CONFLICT");
        v = set();
        v["events"][1] = row("reject", "api");
        check(&v, "CONFLICT");
    }
    #[test]
    fn signal_cannot_verify() {
        for source in ["kernel", "browser", "etw"] {
            let mut v = set();
            v["events"][3]["source"] = json!(source);
            assert!(summarize(&v).is_err())
        }
        let v = json!({"schema":"agentos.evidence.v1","events":[row("intent","desktop"),row("signal","etw")]});
        check(&v, "UNKNOWN")
    }
    #[test]
    fn explicit_refusal() {
        check(
            &json!({"schema":"agentos.evidence.v1","events":[row("intent","browser"),row("reject","api")]}),
            "REJECTED",
        )
    }
}
