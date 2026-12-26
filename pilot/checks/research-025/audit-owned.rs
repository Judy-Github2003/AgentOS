//! Offline cross-check for the existing, fixed AgentOS owned-target experiment.
//! Compile: rustc --edition=2024 audit-owned.rs -o audit-owned
//! Usage: audit-owned <fresh experiment directory>
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::Path,
};

fn integer(field: &str, key: &str) -> Result<u64, String> {
    field
        .strip_prefix(key)
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("invalid {}", key))
}
fn validate(text: &str, threads: usize, expected_offset: &str) -> Result<usize, String> {
    let mut observed: BTreeMap<u64, Vec<(u64, Option<u64>)>> = BTreeMap::new();
    let mut writes = BTreeMap::new();
    let mut workers = BTreeMap::new();
    let mut identity = 0;
    let mut summary = 0;
    let mut cleanup = 0;
    let count = 12 * threads;
    let mut next: Vec<_> = (0..threads as u64).map(|s| s * 100).collect();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let cols: Vec<_> = line.split_whitespace().collect();
        let bad = || "unexpected, incomplete or duplicate record".to_string();
        if (identity == 0) != line.starts_with("identity ")
            || (summary == 1) != line.starts_with("cleanup ")
        {
            return Err(bad());
        }
        match cols.as_slice() {
            [
                "identity",
                pid,
                start,
                path,
                "symbol=agentos_probe_target",
                offset,
                pmu,
                bit,
            ] if integer(pid, "pid=")? > 0
                && integer(start, "start_ticks=")? > 0
                && path.starts_with("path=/")
                && path.ends_with("/agentos-probe-fixture")
                && offset.strip_prefix("offset=") == Some(expected_offset)
                && integer(pmu, "pmu=")? > 0
                && integer(bit, "retprobe_bit=")? < 64 =>
            {
                identity += 1
            }
            ["result", slot, input, value] => {
                let s = integer(slot, "")?;
                let x = integer(input, "")?;
                if s >= threads as u64
                    || x != next[s as usize]
                    || x >= 100 * s + 12
                    || writes.insert((s, x), integer(value, "")?).is_some()
                {
                    return Err(bad());
                }
                next[s as usize] += 1;
            }
            ["event", tid, seq, stamp, rest @ ..] => {
                let tid = integer(tid, "tid=")?;
                if tid == 0 {
                    return Err(bad());
                }
                let v = observed.entry(tid).or_default();
                let stamp = integer(stamp, "monotonic_ns=")?;
                if integer(seq, "seq=")? != v.len() as u64 + 1
                    || v.last().is_some_and(|e| e.0 >= stamp)
                {
                    return Err("event order".into());
                }
                let value = match rest {
                    ["entry"] if v.len() % 2 == 0 => None,
                    ["return", x] if v.len() % 2 == 1 => Some(integer(x, "ax=")?),
                    _ => return Err("unpaired event".into()),
                };
                v.push((stamp, value));
            }
            ["worker", slot, tid, "expected=12", "entry=12", "return=12"] => {
                if workers
                    .insert(integer(slot, "slot=")?, integer(tid, "tid=")?)
                    .is_some()
                {
                    return Err(bad());
                }
            }
            ["summary", n, e, r, "lost=0", "fixture_exit=0"]
                if integer(n, "threads=")? == threads as u64
                    && integer(e, "entry=")? == count as u64
                    && integer(r, "return=")? == count as u64 =>
            {
                summary += 1
            }
            [
                "cleanup",
                "inherited_children=0",
                "perf_fds=closed",
                "fixture_reaped=1",
            ] if lines.peek().is_none() => cleanup += 1,
            _ => return Err(bad()),
        }
    }
    if (identity, summary, cleanup) != (1, 1, 1)
        || writes.len() != count
        || observed.len() != threads
        || workers.len() != threads
        || workers.values().collect::<BTreeSet<_>>().len() != threads
    {
        return Err("incomplete or inconsistent trace".into());
    }
    for s in 0..threads as u64 {
        let tid = workers.get(&s).ok_or("missing worker")?;
        let events = observed.get(tid).ok_or("worker ID mismatch")?;
        if events.len() != 24 {
            return Err("unexpected count".into());
        }
        for i in 0..12 {
            let x = 100 * s + i;
            let expected = (x * 17) ^ 0xA05;
            if writes.get(&(s, x)) != Some(&expected)
                || events[2 * i as usize + 1].1 != Some(expected)
            {
                return Err("program result and observed return differ".into());
            }
        }
    }
    Ok(count)
}
fn audit(dir: &Path) -> Result<(), String> {
    let read =
        |name: &str| fs::read_to_string(dir.join(name)).map_err(|_| format!("missing {name}"));
    for name in ["uprobe.exit", "ebpf-array.exit"] {
        if read(name)?.trim() != "0" {
            return Err(format!("{name} did not record success"));
        }
    }
    let provenance = read("owned-elf-provenance.txt")?;
    let offsets: Vec<_> = provenance
        .lines()
        .filter_map(|l| l.strip_prefix("symbol_file_offset="))
        .collect();
    let [offset] = offsets.as_slice() else {
        return Err("missing or ambiguous symbol offset".into());
    };
    if !offset
        .strip_prefix("0x")
        .and_then(|v| u64::from_str_radix(v, 16).ok())
        .is_some_and(|v| v > 0)
    {
        return Err("invalid symbol offset".into());
    }
    let mut checks = 0;
    for (name, n) in [("serial", 1), ("parallel", 4)] {
        let text = read(&format!("uprobe-{name}.log"))?;
        let pairs = validate(&text, n, offset)?;
        let first = text
            .lines()
            .find(|l| l.starts_with("event "))
            .ok_or("no events")?;
        let mut swapped: Vec<_> = text.lines().collect();
        let idx = |x| {
            swapped
                .iter()
                .position(|l| l.starts_with(&format!("result 0 {x} ")))
                .ok_or("missing result")
        };
        let (a, b) = (idx(0)?, idx(1)?);
        swapped.swap(a, b);
        let mut misplaced: Vec<_> = text.lines().collect();
        misplaced.rotate_right(1);
        for broken in [
            text.replacen(&format!("{first}\n"), "", 1),
            text.replacen(first, &format!("{first}\n{first}"), 1),
            text.replacen("lost=0", "lost=1", 1),
            text.replacen("return ax=", "return ax=9999", 1),
            text.replacen("worker slot=0 tid=", "worker slot=0 tid=9999", 1),
            text.replacen("fixture_reaped=1", "fixture_reaped=0", 1),
            text.replacen("path=/", "path=relative/", 1),
            text.replacen(&format!("offset={offset}"), "offset=0x0", 1),
            text.replacen("pmu=", "pmu=none", 1),
            text.replacen("retprobe_bit=", "retprobe_bit=999", 1),
            swapped.join("\n"),
            misplaced.join("\n"),
        ] {
            if validate(&broken, n, offset).is_ok() {
                return Err("negative control accepted".into());
            }
            checks += 1;
        }
        println!("{name}: {pairs} matched pairs ({n} threads)");
    }
    println!("PASS: {checks} negative controls rejected; map exit 0");
    Ok(())
}
fn main() {
    let Some(dir) = env::args_os().nth(1) else {
        std::process::exit(2)
    };
    if let Err(e) = audit(Path::new(&dir)) {
        eprintln!("Unverified: {e}");
        std::process::exit(1)
    }
}
