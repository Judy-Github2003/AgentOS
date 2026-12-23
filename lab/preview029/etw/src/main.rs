//! Self-only ETW test. No external PIDs, GUIDs or trace files are accepted.
use serde_json::json;
use std::{
    fs,
    mem::{offset_of, size_of},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows::{
    core::{GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::GetLastError,
        System::{Com::CoCreateGuid, Diagnostics::Etw::*},
    },
};
type R<T> = Result<T, String>;
const LEVEL: u8 = TRACE_LEVEL_INFORMATION as u8;
const KEY: u64 = 1;
fn check(what: &str, code: u32) -> R<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("{what} Windows error {code}"))
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[repr(C)]
struct Props {
    p: EVENT_TRACE_PROPERTIES,
    name: [u16; 256],
    path: [u16; 1024],
}
impl Props {
    fn new(guid: GUID, path: &Path) -> R<Box<Self>> {
        let mut this: Box<Self> = Box::new(Self {
            p: Default::default(),
            name: [0; 256],
            path: [0; 1024],
        });
        let data: Vec<u16> = path.as_os_str().encode_wide().collect();
        if data.len() >= 1000 {
            return Err("Trace path too long".into());
        }
        this.path[..data.len()].copy_from_slice(&data);
        let p = &mut this.p;
        p.Wnode.BufferSize = size_of::<Self>() as u32;
        p.Wnode.Guid = guid;
        p.Wnode.ClientContext = 1;
        p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        p.BufferSize = 32;
        p.MinimumBuffers = 2;
        p.MaximumBuffers = 8;
        p.MaximumFileSize = 2;
        p.LogFileMode = EVENT_TRACE_PRIVATE_LOGGER_MODE
            | EVENT_TRACE_PRIVATE_IN_PROC
            | EVENT_TRACE_FILE_MODE_SEQUENTIAL
            | EVENT_TRACE_NO_PER_PROCESSOR_BUFFERING;
        p.LoggerNameOffset = offset_of!(Self, name) as u32;
        p.LogFileNameOffset = offset_of!(Self, path) as u32;
        Ok(this)
    }
}
struct Provider(REGHANDLE);
impl Drop for Provider {
    fn drop(&mut self) {
        unsafe {
            let _ = EventUnregister(self.0);
        }
    }
}
impl Provider {
    fn put(&self, value: &str) -> R<()> {
        let s = wide(value);
        check("EventWriteString", unsafe {
            EventWriteString(self.0, LEVEL, KEY, PCWSTR(s.as_ptr()))
        })
    }
    fn enabled(&self) -> bool {
        unsafe { EventProviderEnabled(self.0, LEVEL, KEY) }
    }
}
struct Session {
    h: CONTROLTRACE_HANDLE,
    props: Box<Props>,
    active: bool,
}
impl Session {
    fn set(&self, g: &GUID, on: bool) -> R<()> {
        let ctrl = if on {
            EVENT_CONTROL_CODE_ENABLE_PROVIDER
        } else {
            EVENT_CONTROL_CODE_DISABLE_PROVIDER
        };
        check(if on { "Enable" } else { "Disable" }, unsafe {
            EnableTraceEx2(self.h, g, ctrl.0, LEVEL, KEY, 0, 5000, None).0
        })
    }
    fn stop(&mut self) -> R<()> {
        if self.active {
            check("ControlTrace stop", unsafe {
                ControlTraceW(
                    self.h,
                    PCWSTR::null(),
                    &mut self.props.p,
                    EVENT_TRACE_CONTROL_STOP,
                )
                .0
            })?;
            self.active = false;
        }
        Ok(())
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
struct Reader {
    guid: GUID,
    events: Vec<String>,
    unexpected: usize,
}
unsafe extern "system" fn receive(p: *mut EVENT_RECORD) {
    let Some(row) = p.as_ref() else { return };
    let Some(ctx) = (row.UserContext as *mut Reader).as_mut() else {
        return;
    };
    // Ignore ETL headers. Only decode our own string events.
    if row.EventHeader.ProviderId != ctx.guid {
        return;
    }
    if row.EventHeader.ProcessId != std::process::id()
        || row.EventHeader.Flags as u32 & EVENT_HEADER_FLAG_STRING_ONLY == 0
        || row.UserData.is_null()
        || row.UserDataLength % 2 != 0
        || row.UserDataLength > 512
    {
        ctx.unexpected += 1;
        return;
    }
    let bytes = std::slice::from_raw_parts(row.UserData as *const u8, row.UserDataLength as usize);
    let words: Vec<_> = bytes
        .chunks_exact(2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .take_while(|v| *v != 0)
        .collect();
    if let Ok(s) = String::from_utf16(&words) {
        ctx.events.push(s)
    } else {
        ctx.unexpected += 1
    }
}
fn read(path: &Path, guid: GUID) -> R<Reader> {
    let mut file: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut ctx = Reader {
        guid,
        events: vec![],
        unexpected: 0,
    };
    let mut log = EVENT_TRACE_LOGFILEW::default();
    log.LogFileName = PWSTR(file.as_mut_ptr());
    log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD;
    log.Anonymous2.EventRecordCallback = Some(receive);
    log.Context = &mut ctx as *mut _ as *mut _;
    unsafe {
        let handle = OpenTraceW(&mut log);
        if handle.Value == u64::MAX {
            return Err(format!("OpenTraceW {}", GetLastError().0));
        }
        let seen = ProcessTrace(&[handle], None, None).0;
        let close = CloseTrace(handle).0;
        check("ProcessTrace", seen)?;
        check("CloseTrace", close)?;
    }
    Ok(ctx)
}
fn expected() -> Vec<String> {
    (1..=8)
        .flat_map(|id| [format!("op-{id:02}|begin"), format!("op-{id:02}|end")])
        .collect()
}
fn valid(events: &[String]) -> bool {
    events == expected().as_slice()
}
fn controls(events: &[String]) -> R<()> {
    if !valid(events) {
        return Err(format!(
            "Observed {} own events, did not match expected 8 pairs",
            events.len()
        ));
    }
    let mut lost = events.to_vec();
    lost.remove(5);
    let mut dup = events.to_vec();
    dup.insert(1, events[1].clone());
    let mut wrong = events.to_vec();
    wrong[1] = "op-02|end".into();
    let mut swap = events.to_vec();
    swap.swap(2, 3);
    if [lost, dup, wrong, swap].iter().any(|v| valid(v)) {
        return Err("Invalid replay accepted".into());
    }
    Ok(())
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        if let Ok(items) = fs::read_dir(&self.0) {
            for item in items.flatten() {
                if item.file_type().is_ok_and(|t| t.is_file())
                    && item.file_name().to_string_lossy().starts_with("private")
                {
                    let _ = fs::remove_file(item.path());
                }
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}
fn run() -> R<()> {
    let guid = unsafe { CoCreateGuid() }.map_err(|_| "CoCreateGuid")?;
    let name = format!("AgentOS-Synthetic-{guid:?}");
    let u = wide(&name);
    let root = std::env::current_dir().map_err(|_| "cwd")?.join(&name);
    fs::create_dir(&root).map_err(|_| "cannot create a fresh run directory")?;
    let tmp = Temp(root);
    let mut h = REGHANDLE::default();
    check("EventRegister", unsafe {
        EventRegister(&guid, None, None, &mut h)
    })?;
    let provider = Provider(h);
    let mut ses = Session {
        h: Default::default(),
        props: Props::new(guid, &tmp.0.join("private.etl"))?,
        active: false,
    };
    check("StartTraceW private in-process", unsafe {
        StartTraceW(&mut ses.h, PCWSTR(u.as_ptr()), &mut ses.props.p).0
    })?;
    ses.active = true;
    let before = provider.enabled();
    provider.put("negative:before")?;
    ses.set(&guid, true)?;
    let during = provider.enabled();
    for e in expected() {
        provider.put(&e)?;
    }
    ses.set(&guid, false)?;
    let after = provider.enabled();
    provider.put("negative:after")?;
    ses.stop()?;
    let p = &ses.props.p;
    if before || !during || after || p.EventsLost != 0 || p.LogBuffersLost != 0 {
        return Err(format!(
            "Invalid enabled states: {before}, {during}, {after}; lost={}, buffers lost={}",
            p.EventsLost, p.LogBuffersLost
        ));
    }
    let files: Vec<_> = fs::read_dir(&tmp.0)
        .map_err(|_| "missing run directory")?
        .flatten()
        .map(|x| x.path())
        .collect();
    if files.len() != 1
        || files[0]
            .file_name()
            .is_none_or(|x| !x.to_string_lossy().starts_with("private"))
    {
        return Err(format!("unexpected ETL count {}", files.len()));
    }
    let got = read(&files[0], guid)?;
    if got.unexpected != 0 {
        return Err("unexpected event in own provider".into());
    }
    controls(&got.events)?;
    println!("{}",serde_json::to_string_pretty(&json!({
  "source":"Windows private in-process ETW, EventWriteString -> ETL -> OpenTraceW/ProcessTrace",
  "provider":format!("{guid:?}"),"enabled_before_during_after":[before,during,after],
  "externalProviders":0,"wechatAccess":false,"kernelProviderEnabled":false,
  "ownEvents":got.events,"positiveCount":16,"matchedOperations":8,
  "negativeWritesBeforeAfter":[1,1],"observedNegativeEvents":0,
  "eventsLost":p.EventsLost,"buffersLost":p.LogBuffersLost,"buffersWritten":p.BuffersWritten,
  "offlineReplayRejected":["missing","duplicate","wrong operation","inverted begin and end"],
  "sessionStopped":!ses.active,"verified":true
 })).unwrap());
    Ok(())
}
fn main() {
    if let Err(err) = run() {
        eprintln!("{err}");
        std::process::exit(1)
    }
}
#[test]
fn checks() {
    assert!(controls(&expected()).is_ok());
    assert!(controls(&[]).is_err());
}
