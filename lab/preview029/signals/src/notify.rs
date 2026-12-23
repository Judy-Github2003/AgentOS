use serde_json::{json, Value};
use std::{
    thread::sleep,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{Result as WinResult, HSTRING},
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{
        KnownNotificationBindings, Management::UserNotificationListener, NotificationKinds,
        ToastNotification, ToastNotificationManager,
    },
};
pub const APP: &str = "Local.AgentOS.LabSignals029";
fn hr(e: windows::core::Error) -> String {
    format!("0x{:08X}", e.code().0)
}
#[derive(Default)]
struct MatchInfo {
    found: bool,
    identifiers_failed: bool,
    read_error: bool,
    source_present: bool,
}
fn check(needle: &str) -> WinResult<MatchInfo> {
    let listener = UserNotificationListener::Current()?;
    if listener.GetAccessStatus()?.0 != 1 {
        return Err(windows::core::Error::from(windows::core::HRESULT(
            0x80070005u32 as i32,
        )));
    }
    let entries = listener
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .join()?;
    let mut result = MatchInfo::default();
    for i in 0..entries.Size()? {
        let Ok(entry) = entries.GetAt(i) else {
            result.identifiers_failed = true;
            continue;
        };
        let Ok(aumid) = entry.AppInfo().and_then(|info| info.AppUserModelId()) else {
            result.identifiers_failed = true;
            continue;
        };
        if aumid != APP {
            continue;
        }
        result.source_present = true;
        let fields = entry
            .Notification()
            .and_then(|n| n.Visual())
            .and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?))
            .and_then(|b| b.GetTextElements());
        let Ok(fields) = fields else {
            result.read_error = true;
            continue;
        };
        for j in 0..fields.Size()? {
            match fields.GetAt(j).and_then(|text| text.Text()) {
                Ok(t) => {
                    if t.to_string_lossy().contains(needle) {
                        result.found = true;
                        break;
                    }
                }
                Err(_) => result.read_error = true,
            }
        }
        if result.found {
            break;
        }
    }
    Ok(result)
}
fn summary(marker: &str) -> Value {
    match check(marker) {
        Ok(r) => {
            json!({"queried":true,"appPresent":r.source_present,"tokenMatched":r.found,"incompleteOriginMetadata":r.identifiers_failed,"sourceReadError":r.read_error})
        }
        Err(e) => json!({"queried":false,"error":hr(e)}),
    }
}
fn create(marker: &str, tag: &HSTRING, group: &HSTRING) -> WinResult<i32> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(format!("<toast><visual><binding template=\"ToastGeneric\"><text>AgentOS · 本地通知自检</text><text>{marker}</text></binding></visual><audio silent=\"true\"/></toast>")))?;
    let note = ToastNotification::CreateToastNotification(&doc)?;
    note.SetTag(tag)?;
    note.SetGroup(group)?;
    note.SetSuppressPopup(true)?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?;
    let setting = match notifier.Setting() {
        Ok(s) => s.0,
        Err(e) if e.code().0 as u32 == 0x80070490 => -1,
        Err(e) => return Err(e),
    };
    if setting <= 0 {
        notifier.Show(&note)?;
    }
    Ok(setting)
}
pub fn own_test() -> Value {
    let tag = HSTRING::from(format!(
        "{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_micros()
    ));
    let marker = format!("AOS-CHECK-{tag}");
    let group = HSTRING::from("Signal029");
    let mut out = json!({"mode":"own toast only","before":summary(&marker),"suppressPopup":true,"keptMessageText":false});
    if out["before"]["queried"] != true || out["before"]["tokenMatched"] == true {
        return out;
    }
    match create(&marker, &tag, &group) {
        Ok(s) => {
            out["setting"] = json!(s);
            if s > 0 {
                return out;
            }
        }
        Err(e) => {
            out["sendError"] = json!(hr(e));
            return out;
        }
    }
    for _ in 0..6 {
        sleep(Duration::from_millis(400));
        out["during"] = summary(&marker);
        if out["during"]["tokenMatched"] == true {
            break;
        }
    }
    out["wrongMarker"] = summary("AOS-NEVER-SENT-9aa6311d");
    match ToastNotificationManager::History()
        .and_then(|h| h.RemoveGroupedTagWithId(&tag, &group, &HSTRING::from(APP)))
    {
        Ok(_) => out["ownCleanupRequested"] = json!(true),
        Err(e) => out["cleanupError"] = json!(hr(e)),
    }
    sleep(Duration::from_millis(500));
    out["after"] = summary(&marker);
    out["verified"] = json!(
        out["before"]["tokenMatched"] == false
            && out["during"]["tokenMatched"] == true
            && out["wrongMarker"]["tokenMatched"] == false
            && out["after"]["tokenMatched"] == false
            && out["ownCleanupRequested"] == true
    );
    out
}
