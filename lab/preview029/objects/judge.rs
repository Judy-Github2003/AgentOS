//! No dependency on the generator, no access to truth files. Accept one discovery run
//! or discovery followed by a fresh held-out run. Output is JSON on stdout.
#![forbid(unsafe_code)]
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
type Row = BTreeMap<String, String>;
fn n(r: &Row, key: &str) -> u32 {
    r[key].parse().expect("invalid integer")
}
fn qty(r: &Row, key: &str) -> i32 {
    r[key].parse().expect("invalid quantity")
}
fn shape(r: &Row, keys: &str) {
    assert!(
        r.len() == keys.split_whitespace().count()
            && keys.split_whitespace().all(|k| r.contains_key(k)),
        "missing or extra field"
    );
}
fn rows(text: &str) -> BTreeMap<String, Vec<Row>> {
    let mut result = BTreeMap::<String, Vec<Row>>::new();
    let mut unique = BTreeSet::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        assert!(
            unique.insert(line)
                && line.len() <= 100
                && line
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " _.|=,/+-".contains(c)),
            "bad or duplicate record"
        );
        let mut parts = line.split('|');
        let group = parts.next().unwrap();
        let mut row = Row::new();
        for entry in parts {
            let (key, value) = entry.split_once('=').unwrap();
            assert!(
                !value.is_empty()
                    && !value.contains('=')
                    && row.insert(key.to_owned(), value.to_owned()).is_none()
            );
        }
        result.entry(group.to_string()).or_default().push(row);
    }
    assert_eq!(result.len(), 9);
    for (code, count) in [
        ("META", 1),
        ("P01", 3),
        ("P02", 3),
        ("P03", 3),
        ("P04", 6),
        ("P05", 10),
        ("P06", 4),
        ("P07", 9),
        ("P08", 1),
    ] {
        assert_eq!(result[code].len(), count, "incomplete observation set");
    }
    result
}
fn transitions(r: &[Row], line: bool) -> Value {
    for (i, a) in r.iter().enumerate() {
        shape(
            a,
            if line {
                "t root line item qty"
            } else {
                "t root item gen qty"
            },
        );
        assert_eq!(n(a, "t") as usize, i);
        assert_eq!(a["root"], r[0]["root"]);
    }
    let actions = r
        .windows(2)
        .map(|w| {
            let (left, right) = (&w[0], &w[1]);
            let mut changed = vec![];
            if line && left["line"] != right["line"] {
                changed.push("line");
            }
            if left["item"] != right["item"] || (!line && left["gen"] != right["gen"]) {
                changed.push(if line { "item" } else { "target" });
            }
            if qty(left, "qty") != qty(right, "qty") {
                changed.push("field");
            }
            changed.join("+")
        })
        .collect::<Vec<_>>();
    json!({"result":actions,"root":r[0]["root"],"records":r})
}
fn binding(r: &[Row]) -> Value {
    let mut verdicts = vec![];
    let mut traces = vec![];
    for (i, lane) in r.chunks_exact(3).enumerate() {
        for (j, a) in lane.iter().enumerate() {
            shape(a, "lane t order cart x y");
            assert_eq!((n(a, "lane") as usize, n(a, "t") as usize), (i, j));
            assert_eq!(
                (&a["order"], &a["cart"]),
                (&lane[0]["order"], &lane[0]["cart"])
            );
        }
        let eq = |a: &Row| qty(a, "x") == qty(a, "y");
        let same = lane[0]["order"] == lane[0]["cart"];
        let delta = qty(&lane[2], "x") != qty(&lane[1], "x");
        let evidence = match (same, delta, eq(&lane[2])) {
            (true, true, true) => "shared",
            (false, true, false) if lane[1]["y"] == lane[2]["y"] => "independent",
            _ => "UNKNOWN",
        };
        let prefix = if lane[..2].iter().all(eq) {
            "UNKNOWN"
        } else {
            "distinct-values"
        };
        verdicts.push(evidence);
        traces.push(
            json!({"lane":i,"prefixValuesOnly":prefix,"sameObjectToken":same,"records":lane}),
        );
    }
    json!({"result":verdicts,"lanes":traces})
}
fn moves(r: &[Row]) -> Value {
    let mut sides = [BTreeMap::new(), BTreeMap::new()];
    let mut slots = BTreeSet::new();
    for a in r {
        shape(
            a,
            if a.contains_key("gen") {
                "t slot key gen item qty"
            } else {
                "t slot key qty"
            },
        );
        let t = n(a, "t") as usize;
        assert!(slots.insert((t, n(a, "slot"))));
        assert!(sides[t].insert(n(a, "key"), a).is_none());
    }
    let [before, after] = sides;
    assert_eq!(before.len(), 5);
    assert_eq!(after.len(), 5);
    let (mut retained, mut replaced, mut uncertain, mut released_key, mut wrong) =
        (0, 0, 0, None, 0);
    let mut changes = vec![];
    for (k, a) in before {
        let b = after[&k];
        let verdict = if !a.contains_key("gen") || !b.contains_key("gen") {
            uncertain += 1;
            "UNKNOWN"
        } else {
            let moved = a["slot"] != b["slot"];
            if moved {
                wrong += 1;
            }
            if n(b, "gen") > n(a, "gen") && b["item"] != a["item"] {
                replaced += 1;
                released_key = Some(k);
                "replaced"
            } else if b["gen"] == a["gen"] && b["item"] == a["item"] {
                retained += 1;
                if moved { "relocated" } else { "stable" }
            } else {
                uncertain += 1;
                "UNKNOWN"
            }
        };
        changes.push(json!({"key":k,"before":a,"after":b,"verdict":verdict}));
    }
    json!({"result":{"retained":retained,"replaced":replaced,"uncertain":uncertain,"releasedKey":released_key},
        "evidence":changes,"incorrectBySlot":wrong,"missedByKey":replaced})
}
fn fields(r: &[Row]) -> Value {
    let mut decoded = vec![];
    let mut skipped = vec![];
    for (i, a) in r.iter().enumerate() {
        assert_eq!(n(a, "t") as usize, i);
        let version = n(a, "layout");
        if !matches!(version, 1 | 2) {
            skipped.push(version);
            continue;
        }
        shape(a, "t layout item qty ids coupon");
        let (first, last) = a["ids"].split_once(',').unwrap();
        let optional = if a["coupon"] == "none" {
            None
        } else {
            Some(n(a, "coupon"))
        };
        decoded.push((
            version,
            [
                json!(n(a, "item")),
                json!(qty(a, "qty")),
                json!(first.parse::<u16>().unwrap()),
                json!(last.parse::<u16>().unwrap()),
                json!(optional),
            ],
        ));
    }
    let schema = [
        ("item", "token"),
        ("details.qty", "i32"),
        ("ids.0", "u16"),
        ("ids.1", "u16"),
        ("coupon", "optional u32"),
    ];
    let mut changes = vec![];
    let mut names = vec![];
    for d in decoded.windows(2) {
        for (i, (name, kind)) in schema.iter().enumerate() {
            if d[0].1[i] != d[1].1[i] || d[0].0 != d[1].0 {
                changes.push(json!({"path":name,"type":kind,"before":d[0].1[i],"after":d[1].1[i],"fromLayout":d[0].0,"toLayout":d[1].0}));
                if d[0].1[i] != d[1].1[i] {
                    names.push(name);
                }
            }
        }
    }
    json!({"result":{"fields":names,"unknown":skipped.first()},"changes":changes,"undecodedLayouts":skipped})
}
fn edges(r: &[Row]) -> Value {
    let mut links = BTreeMap::new();
    for a in &r[4..] {
        shape(a, "node next");
        assert!(
            links
                .insert(a["node"].as_str(), a["next"].as_str())
                .is_none()
        );
    }
    let mut out = vec![];
    let mut paths = vec![];
    for (i, h) in r[..4].iter().enumerate() {
        shape(h, "lane root");
        assert_eq!(n(h, "lane") as usize, i);
        let mut observed = BTreeSet::new();
        let mut path = vec![];
        let mut node = h["root"].as_str();
        let reason = loop {
            if !observed.insert(node) {
                break "cycle";
            }
            path.push(node);
            assert!(path.len() <= links.len() + 1);
            match links.get(node).copied() {
                None => break "missing",
                Some("null") => break "null",
                Some("expired") => break "released",
                Some(next) => node = next,
            }
        };
        paths.push(path);
        out.push(reason);
    }
    json!({"result":out,"visited":paths,"visitBound":links.len()+1})
}
fn analyze(input: &str) -> Value {
    let s = rows(input);
    let meta = &s["META"][0];
    shape(meta, "r session");
    let map = &s["P03"];
    let link = &map[2];
    shape(link, "root line item cart");
    for item in &map[..2] {
        shape(item, "slot key item qty");
    }
    let matched = map[..2]
        .iter()
        .filter(|i| i["item"] == link["item"])
        .collect::<Vec<_>>();
    assert_eq!(matched.len(), 1);
    let p = matched[0];
    let w = &s["P08"][0];
    shape(w, "path layout type key gen item v");
    let end = &s["P02"][2];
    for field in ["root", "line", "item"] {
        assert_eq!(end[field], link[field]);
    }
    assert_eq!(end["qty"], p["qty"]);
    assert_eq!(link["cart"], s["P01"][2]["item"]);
    assert_eq!(
        (&w["item"], &w["key"], &w["v"]),
        (&p["item"], &p["key"], &p["qty"])
    );
    let equal = map[..2]
        .iter()
        .filter(|i| i["qty"] == p["qty"])
        .map(|i| n(i, "key"))
        .collect::<Vec<_>>();
    json!({"session":meta["session"],"round":n(meta,"r"),
 "P01":transitions(&s["P01"],false),"P02":transitions(&s["P02"],true),
 "P03":{"result":n(p,"key"),"slot":n(p,"slot"),"quantityCandidates":equal,"candidates":&map[..2],"links":link},
 "P04":binding(&s["P04"]),"P05":moves(&s["P05"]),"P06":fields(&s["P06"]),"P07":edges(&s["P07"]),
 "P08":{"result":{"path":w["path"],"value":qty(w,"v")},"watch":w}})
}
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    assert!(
        (1..=2).contains(&args.len()),
        "usage: judge discovery.txt [holdout.txt]"
    );
    let mut results = vec![];
    for name in args {
        let text = std::fs::read_to_string(name).unwrap();
        assert!(text.len() <= 16384);
        let v = analyze(&text);
        assert_eq!(v["round"], results.len() + 1);
        results.push(v);
    }
    let mut report = json!({"rounds":results});
    if results.len() == 2 {
        let (a, b) = (&results[0], &results[1]);
        assert_ne!(a["session"], b["session"], "repeated session");
        let (x, y) = (&a["P03"], &b["P03"]);
        let slot_match = x["slot"] == y["slot"];
        let key_match = x["result"] == y["result"];
        let value_count = y["quantityCandidates"].as_array().unwrap().len();
        let (w, z) = (&a["P08"]["watch"], &b["P08"]["watch"]);
        let reusable = ["path", "layout", "type"]
            .iter()
            .all(|&field| w[field] == z[field]);
        report["heldOut"] = json!({"P03":{"numberOfHypotheses":3,"quantityOnly":if value_count==1{"unique"}else{"ambiguous"},
    "oldSlotWouldMisattribute":!slot_match,"orderPathSameKey":key_match,
    "retained":usize::from(slot_match)+usize::from(key_match)+usize::from(value_count==1),
    "rejectedReason":["equal quantities are not unique","allocation position changed"],"instanceTrackingAcrossRuns":false},
    "P08":{"reusableDescription":reusable,"previousInstanceExpired":true,"reason":"new session","freshValue":z["v"]}});
    }
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
