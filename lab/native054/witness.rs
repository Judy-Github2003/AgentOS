//! Dedicated private file-only ETW run. Observe only AgentOS stages, never monitor other processes.
use std::{
    fs,
    io::Write,
    mem::{offset_of, size_of},
    os::windows::ffi::OsStrExt,
    ptr::null,
};
use windows_sys::{
    Win32::System::{Com::CoCreateGuid, Diagnostics::Etw::*},
    core::GUID,
};
const FILE: &str = "own.etl";
const LEVEL: u8 = 4;
const KEYWORD: u64 = 1;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn as_number(g: GUID) -> u128 {
    ((g.data1 as u128) << 96)
        | ((g.data2 as u128) << 80)
        | ((g.data3 as u128) << 64)
        | u64::from_be_bytes(g.data4) as u128
}
fn unique() -> Result<GUID> {
    let mut g = GUID::default();
    let result = unsafe { CoCreateGuid(&mut g) };
    if result < 0 {
        return Err(format!("CoCreateGuid HRESULT {result}").into());
    }
    Ok(g)
}
fn check(name: &str, status: u32) -> Result<()> {
    println!("{name} win32={status}");
    if status != 0 {
        return Err(format!(
            "{name} failed ({status}): {}",
            std::io::Error::from_raw_os_error(status as i32)
        )
        .into());
    }
    Ok(())
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn filename() -> Result<Vec<u16>> {
    Ok(std::env::current_dir()?
        .join(FILE)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect())
}
#[repr(C)]
struct Props {
    props: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
    path: [u16; 1024],
}
fn capture(run_worker: impl FnOnce(&dyn Fn(&str) -> Result<()>) -> Result<()>) -> Result<()> {
    if fs::exists(FILE)? || fs::exists("identity.txt")? {
        return Err("Use a fresh capture directory".into());
    }
    let provider = unique()?;
    let session = unique()?;
    let pid = std::process::id();
    let name = wide(&format!("OwnEvents-{:032x}", as_number(session)));
    let path = filename()?;
    let mut store = Props {
        props: Default::default(),
        name: [0; 128],
        path: [0; 1024],
    };
    if path.len() > store.path.len() {
        return Err("Path too long".into());
    }
    store.path[..path.len()].copy_from_slice(&path);
    let p = &mut store.props;
    p.Wnode.BufferSize = size_of::<Props>() as _;
    p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.Wnode.Guid = session;
    p.Wnode.ClientContext = 1;
    p.LogFileMode = EVENT_TRACE_PRIVATE_LOGGER_MODE
        | EVENT_TRACE_PRIVATE_IN_PROC
        | EVENT_TRACE_FILE_MODE_SEQUENTIAL;
    p.MaximumFileSize = 4;
    p.LoggerNameOffset = offset_of!(Props, name) as _;
    p.LogFileNameOffset = offset_of!(Props, path) as _;
    println!(
        "session={:032x} provider={:032x} pid={pid} flags={:#x}",
        as_number(session),
        as_number(provider),
        p.LogFileMode
    );
    fs::write(
        "identity.txt",
        format!("{:032x} {pid}\n", as_number(provider)),
    )?;
    // Pass a pointer derived from the full allocation, including both trailing strings.
    let allocation = std::ptr::from_mut(&mut store).cast::<EVENT_TRACE_PROPERTIES>();
    let mut reg = 0;
    let mut handle = CONTROLTRACE_HANDLE::default();
    // SAFETY: all buffers stay allocated until STOP returns. Only a successful
    // StartTraceW grants us a handle to stop, never an existing named session.
    unsafe {
        check(
            "EventRegister",
            EventRegister(&provider, None, null(), &mut reg),
        )?;
        let run = (|| -> Result<()> {
            check(
                "StartTraceW",
                StartTraceW(&mut handle, name.as_ptr(), allocation),
            )?;
            let emitted = (|| -> Result<()> {
                check(
                    "EnableTraceEx2",
                    EnableTraceEx2(
                        handle,
                        &provider,
                        EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                        LEVEL,
                        KEYWORD,
                        0,
                        5000,
                        null(),
                    ),
                )?;
                let enabled = EventProviderEnabled(reg, LEVEL, KEYWORD);
                println!("EventProviderEnabled={enabled}");
                if !enabled {
                    return Err("Our provider was not enabled".into());
                }
                run_worker(&|kind| {
                    let data = wide(kind);
                    check(
                        "witness event",
                        EventWriteString(reg, LEVEL, KEYWORD, data.as_ptr()),
                    )
                })
            })();
            let stopped = ControlTraceW(handle, null(), allocation, EVENT_TRACE_CONTROL_STOP);
            check("ControlTraceW(STOP)", stopped)?;
            let p = &*allocation;
            println!(
                "eventsLost={} buffersWritten={} logBuffersLost={}",
                p.EventsLost, p.BuffersWritten, p.LogBuffersLost
            );
            fs::write(
                "loss.json",
                serde_json::to_string(
                    &serde_json::json!({"eventsLost":p.EventsLost,"logBuffersLost":p.LogBuffersLost,"buffersWritten":p.BuffersWritten}),
                )?,
            )?;
            emitted?;
            if p.EventsLost != 0 || p.LogBuffersLost != 0 {
                return Err("ETW reported loss".into());
            }
            Ok(())
        })();
        let cleanup = check("EventUnregister", EventUnregister(reg));
        run?;
        cleanup?;
    }
    Ok(())
}
#[derive(Default)]
struct Reader {
    provider: u128,
    pid: u32,
    rows: Vec<(i64, u32, Vec<u8>)>,
}
unsafe extern "system" fn collect(ptr: *mut EVENT_RECORD) {
    // ProcessTrace calls synchronously on this thread. Copy event bytes before
    // returning from the callback. Ignore ETL session metadata and unrelated IDs.
    let Some(e) = (unsafe { ptr.as_ref() }) else {
        return;
    };
    let Some(state) = (unsafe { (e.UserContext as *mut Reader).as_mut() }) else {
        return;
    };
    let h = &e.EventHeader;
    if as_number(h.ProviderId) != state.provider || h.ProcessId != state.pid || e.UserData.is_null()
    {
        return;
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(e.UserData.cast::<u8>(), e.UserDataLength as usize) };
    state.rows.push((h.TimeStamp, h.ThreadId, bytes.to_vec()));
}
fn replay(negative: bool) -> Result<()> {
    let id = fs::read_to_string("identity.txt")?;
    let (g, pid) = id.trim().split_once(' ').ok_or("Bad identity")?;
    let mut state = Reader {
        provider: u128::from_str_radix(g, 16)?,
        pid: pid.parse()?,
        ..Default::default()
    };
    if negative {
        state.provider = as_number(unique()?);
    }
    let mut path = filename()?;
    let mut config = EVENT_TRACE_LOGFILEW {
        LogFileName: path.as_mut_ptr(),
        Context: (&mut state as *mut Reader).cast(),
        ..Default::default()
    };
    config.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD;
    config.Anonymous2.EventRecordCallback = Some(collect);
    unsafe {
        let handle = OpenTraceW(&mut config);
        if handle.Value == u64::MAX {
            return Err(std::io::Error::last_os_error().into());
        }
        let read = ProcessTrace(&handle, 1, null(), null());
        let closed = CloseTrace(handle);
        check("ProcessTrace", read)?;
        check("CloseTrace", closed)?;
    }
    println!(
        "provider={:032x} pid={} ownRecords={} negative={negative}",
        state.provider,
        state.pid,
        state.rows.len()
    );
    if negative {
        if !state.rows.is_empty() {
            return Err("Unrelated provider accepted".into());
        }
        return Ok(());
    }
    let mut raw = fs::File::create_new("raw.jsonl")?;
    let mut verified = String::new();
    for (i, (time, tid, bytes)) in state.rows.iter().enumerate() {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        writeln!(
            raw,
            r#"{{"provider":"{g}","pid":{},"tid":{tid},"filetime":{time},"payloadHex":"{hex}"}}"#,
            state.pid
        )?;
        let (pairs, tail) = bytes.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        if !tail.is_empty() || units.last() != Some(&0) {
            return Err("Invalid ETW string".into());
        }
        let line = String::from_utf16(&units[..units.len() - 1])?;
        let data: serde_json::Value = serde_json::from_str(&line)?;
        verified.push_str(&serde_json::to_string(
            &serde_json::json!({"seq":i+1,"time":time,"pid":state.pid,"tid":tid,"event":data}),
        )?);
        verified.push('\n');
    }
    fs::write("events.jsonl", verified)?;
    if state.rows.len() != 4 {
        return Err("expected four native stages".into());
    }
    Ok(())
}
// Adapted from AgentOS CE77 private ETW recorder. The recorder emits only its
// own milestones, supplied synchronously over stdin by the GUI workflow.
fn main() -> Result<()> {
    use std::io::BufRead;
    let mut input = std::io::stdin().lock().lines();
    capture(|write| {
        println!("READY");
        std::io::stdout().flush()?;
        let mut stable = None;
        for stage in ["bound", "path_verified", "invoke_requested", "app_exited"] {
            let raw = input.next().ok_or("incomplete stream")??;
            if raw.len() > 512 {
                return Err("unexpected frame size".into());
            }
            let data: serde_json::Value = serde_json::from_str(&raw)?;
            if data.as_object().map(|d| d.len()) != Some(4) || data["stage"] != stage {
                return Err("unexpected native stage".into());
            }
            for field in ["operation", "request"] {
                let s = data[field].as_str().ok_or("missing correlation id")?;
                if s.is_empty()
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
                {
                    return Err("invalid correlation id".into());
                }
            }
            let key = (
                data["operation"].clone(),
                data["request"].clone(),
                data["pid"].as_u64().ok_or("missing target pid")?,
            );
            if stable.get_or_insert(key.clone()) != &key {
                return Err("unexpected request change".into());
            }
            write(&raw)?;
            println!("ACK {stage}");
            std::io::stdout().flush()?;
        }
        Ok(())
    })?;
    replay(true)?;
    replay(false)?;
    Ok(())
}
