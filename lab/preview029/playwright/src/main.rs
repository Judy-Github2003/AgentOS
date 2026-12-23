use regex::Regex;
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
const URL: &str = "https://leetcode.cn/problems/two-sum/description/";
type R<T> = Result<T, Box<dyn std::error::Error>>;
struct Client {
    tx: ChildStdin,
    rx: BufReader<ChildStdout>,
    id: u32,
    events: Vec<Value>,
}
impl Client {
    fn send(&mut self, v: Value) -> R<()> {
        writeln!(self.tx, "{}", v)?;
        self.tx.flush()?;
        Ok(())
    }
    fn rpc(&mut self, m: &str, p: Value) -> R<Value> {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":m,"params":p}))?;
        loop {
            let mut s = String::new();
            if self.rx.read_line(&mut s)? == 0 {
                return Err("MCP EOF".into());
            }
            let mut data: Value = serde_json::from_str(&s)?;
            if data["id"] != self.id {
                continue;
            }
            if data.get("error").is_some() {
                return Err(format!("MCP error {}", data["error"]["code"]).into());
            }
            return Ok(data["result"].take());
        }
    }
    fn call(&mut self, name: &str, args: Value) -> R<String> {
        let v = self.rpc("tools/call", json!({"name":name,"arguments":args}))?;
        let mut msg = String::new();
        for x in v["content"].as_array().ok_or("no content")? {
            if x["type"] != "text" {
                return Err("Unexpected non-text".into());
            }
            msg.push_str(x["text"].as_str().unwrap_or(""));
        }
        let failed = v["isError"] == true;
        self.events
            .push(json!({"id":self.id,"tool":name,"args":args,"error":failed}));
        if failed {
            let kind=Regex::new(r"ERR_[A-Z_]+|Timeout|not visible|not found|intercepts pointer events|strict mode violation").unwrap().find(&msg).map(|s|s.as_str()).unwrap_or("tool failure");
            return Err(format!("{name} {kind}").into());
        }
        Ok(msg)
    }
    fn view(&mut self) -> R<String> {
        let s = self.call("browser_snapshot", json!({}))?;
        let link = s
            .lines()
            .find_map(|l| l.strip_prefix("- Page URL: "))
            .unwrap_or("");
        if !same_exercise(link) {
            return Err("Unexpected page URL".into());
        }
        self.events.last_mut().unwrap()["pagePath"] = json!(link.split(['?', '#']).next().unwrap());
        let filtered = controls(&s);
        println!("controls: {}", filtered.join(" | "));
        self.events.last_mut().unwrap()["visible_controls"] = json!(filtered);
        Ok(s)
    }
}
fn same_exercise(link: &str) -> bool {
    matches!(
        link.split(['?', '#'])
            .next()
            .unwrap_or("")
            .trim_end_matches('/'),
        "https://leetcode.cn/problems/two-sum/description" | "https://leetcode.cn/problems/two-sum"
    )
}
fn controls(s: &str) -> Vec<String> {
    let pat=Regex::new(r#"(?i)(?:button|combobox|menuitem|option|generic|tab|link|text|textbox|radio|listitem|checkbox|menuitemradio|paragraph)\s*:?\s*"?((?:C\+\+|C#|C|Java|Python3?|JavaScript|TypeScript|Rust|Go|Kotlin|Swift|Ruby|PHP|Scala|Dart|Racket|Elixir|Erlang|登录|提交|执行|运行|测试用例|测试结果|代码|代码编辑器|Editor content|题目描述|测试点 [123]|Case [123]|提交记录|调试|请登录))(?:"|$| \[)"#).unwrap();
    let id = Regex::new(r"\[ref=(e\d+)\]").unwrap();
    let mut out = vec![];
    for line in s.lines() {
        if let Some(c) = pat.captures(line) {
            let e = id
                .captures(line)
                .map(|r| r[1].to_string())
                .unwrap_or_default();
            out.push(format!("{}={}", e, &c[1]));
        }
    }
    out
}
fn reference(row: &str) -> Option<String> {
    let (_, rest) = row.split_once("[ref=")?;
    let (value, _) = rest.split_once(']')?;
    if !value.starts_with('e') || value.len() < 2 || !value[1..].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(value.to_string())
}
fn language_button(s: &str) -> R<(String, String)> {
    let rows: Vec<_> = s.lines().collect();
    let depth = |r: &str| r.len() - r.trim_start().len();
    let boxes: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("- textbox \"代码编辑器\""))
        .map(|(i, _)| i)
        .collect();
    if boxes.len() != 1 {
        return Err("Expected one code editor textbox".into());
    }
    let at = boxes[0];
    let parent = |pos: usize| {
        (0..pos)
            .rev()
            .find(|i| depth(rows[*i]) < depth(rows[pos]) && rows[*i].trim_start().starts_with("- "))
    };
    let code = parent(at).and_then(parent).ok_or("Missing code block")?;
    if !rows[code].trim_start().starts_with("- code ") {
        return Err("Editor code group missing".into());
    }
    let panel = parent(code).ok_or("Missing editor panel")?;
    let lang = Regex::new(
        r#"^\s*- button "(C\+\+|Python3|Python|Java|Rust|JavaScript|Go|TypeScript|C|C#)" "#,
    )?;
    let matches: Vec<_> = rows[panel..code]
        .iter()
        .filter_map(|row| Some((lang.captures(row)?[1].to_string(), reference(row)?)))
        .collect();
    if matches.len() != 1 {
        return Err("Ambiguous or missing language in editor panel".into());
    }
    Ok(matches[0].clone())
}
fn rust_entry(before: &str, opened: &str) -> R<String> {
    let clickable = Regex::new(
        r#"^\s*- (?:button|option|menuitem|menuitemradio|radio|generic|listitem) "Rust" "#,
    )?;
    let mut refs = vec![];
    for line in opened.lines() {
        if clickable.is_match(line) || line.ends_with(": Rust") || line.ends_with(": \"Rust\"") {
            if let Some(id) = reference(line) {
                if !before.contains(&format!("[ref={id}]")) {
                    refs.push(id)
                }
            }
        }
    }
    if refs.len() != 1 {
        return Err("Missing or ambiguous new Rust option".into());
    }
    Ok(refs.remove(0))
}
fn rust_template(s: &str) -> bool {
    s.lines().any(|l| {
        l.trim_start().starts_with("- textbox \"代码编辑器\"")
            && l.contains("impl Solution")
            && l.contains("pub fn ")
    })
}
fn experiment(c: &mut Client) -> R<()> {
    let init=c.rpc("initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"agentos-isolated-check","version":"0.1.0"},"capabilities":{}}))?;
    c.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let tools = c.rpc("tools/list", json!({}))?;
    let available = tools["tools"].as_array().ok_or("no tools")?;
    if ![
        "browser_navigate",
        "browser_snapshot",
        "browser_click",
        "browser_close",
    ]
    .iter()
    .all(|k| available.iter().any(|t| t["name"] == *k))
    {
        return Err("MCP tools missing".into());
    }
    c.events.push(json!({"server":init["serverInfo"],"protocol":init["protocolVersion"],"tools":available.len()}));
    c.call("browser_navigate", json!({"url":URL}))?;
    thread::sleep(Duration::from_secs(3));
    let s = c.view()?;
    let (initial, selector) = language_button(&s)?;
    if initial == "Rust" {
        return Err("Editor already set to Rust, no change observed".into());
    }
    c.events.last_mut().unwrap()["editor"] =
        json!({"language":initial,"ref":selector,"rustTemplate":rust_template(&s)});
    c.call(
        "browser_click",
        json!({"target":selector,"element":"editor language menu"}),
    )?;
    thread::sleep(Duration::from_millis(650));
    let m = c.view()?;
    let choice = rust_entry(&s, &m)?;
    c.events.last_mut().unwrap()["newOption"] = json!({"name":"Rust","ref":choice});
    c.call(
        "browser_click",
        json!({"target":choice,"element":"Rust language option"}),
    )?;
    thread::sleep(Duration::from_millis(1100));
    let end = c.view()?;
    let (lang, final_ref) = language_button(&end)?;
    let template = rust_template(&end);
    c.events.last_mut().unwrap()["editor"] =
        json!({"language":lang,"ref":final_ref,"rustTemplate":template});
    if lang != "Rust" || !template || rust_template(&s) {
        return Err("Both language and template must change".into());
    }
    c.events.push(json!({"from":initial,"to":"Rust","checked":["language in code panel","Rust syntax in editor template"]}));
    Ok(())
}
fn main() -> R<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .to_string();
    let tmp = env::current_dir()?.join("artifacts").join(&stamp);
    fs::create_dir_all(&tmp)?;
    let cli = env::var("PLAYWRIGHT_MCP_CLI")?;
    let mut child = Command::new("node")
        .arg(cli)
        .args([
            "--headless",
            "--browser",
            "chrome",
            "--isolated",
            "--block-service-workers",
            "--image-responses",
            "omit",
            "--codegen",
            "none",
            "--timeout-navigation",
            "25000",
            "--timeout-action",
            "5000",
            "--output-dir",
        ])
        .arg(&tmp)
        .current_dir(&tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut c = Client {
        tx: child.stdin.take().unwrap(),
        rx: BufReader::new(child.stdout.take().unwrap()),
        id: 0,
        events: vec![],
    };
    let result = experiment(&mut c);
    let closed = c.call("browser_close", json!({})).is_ok();
    drop(c.tx);
    for _ in 0..40 {
        if child.try_wait()?.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(125));
    }
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    child.wait()?;
    for f in fs::read_dir(&tmp)? {
        let f = f?;
        let n = f.file_name();
        let n = n.to_string_lossy();
        if f.file_type()?.is_file()
            && ((n.starts_with("page-") && n.ends_with(".yml"))
                || (n.starts_with("console-") && n.ends_with(".log")))
        {
            fs::remove_file(f.path())?;
        }
    }
    let verdict = match result {
        Ok(()) => "verified".to_owned(),
        Err(err) => format!("incomplete: {err}"),
    };
    let output = json!({"runUnixMs":stamp,"url":URL,"scope":"isolated guest / single editor / no submission","result":verdict,"closed":closed,"events":c.events});
    fs::write(
        format!("receipt-{stamp}.json"),
        serde_json::to_string_pretty(&output)?,
    )?;
    println!("run {stamp}: {verdict}, closed={closed}");
    if verdict != "verified" || !closed {
        return Err("Check incomplete, see the receipt".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    const VIEW: &str = r#"- generic [ref=e1]:
  - button "C++" [ref=e99]
  - generic [ref=e10]:
    - generic [ref=e11]:
      - button "C++" [ref=e12]
    - code [ref=e13]:
      - generic [ref=e14]:
        - textbox "代码编辑器" [ref=e15]: "placeholder""#;
    #[test]
    fn editor_scope() {
        assert_eq!(language_button(VIEW).unwrap(), ("C++".into(), "e12".into()));
    }
    #[test]
    fn reject_conflict() {
        let dup = VIEW.replace("    - code", "    - button \"Go\" [ref=e57]\n    - code");
        assert!(language_button(&dup).is_err());
    }
    #[test]
    fn reject_no_editor() {
        assert!(language_button("- button \"C++\" [ref=e99]").is_err());
    }
    #[test]
    fn reject_two_editors() {
        assert!(language_button(&format!("{VIEW}\n{VIEW}")).is_err());
    }
    #[test]
    fn canonical_urls() {
        assert!(same_exercise(URL));
        assert!(same_exercise("https://leetcode.cn/problems/two-sum/"));
    }
    #[test]
    fn other_paths() {
        for url in [
            "",
            "https://leetcode.cn/problems/other/",
            "https://leetcode.cn/problems/two-sum/solutions/",
            "https://leetcode.cn.invalid/problems/two-sum/",
        ] {
            assert!(!same_exercise(url))
        }
    }
    #[test]
    fn only_new_rust_option() {
        let old = "- button \"Rust\" [ref=e4]";
        assert!(rust_entry(old, old).is_err());
        assert_eq!(
            rust_entry(old, &format!("{old}\n- option \"Rust\" [ref=e102]")).unwrap(),
            "e102"
        );
    }
    #[test]
    fn two_rust_options() {
        assert!(rust_entry(
            VIEW,
            "- option \"Rust\" [ref=e20]\n- option \"Rust\" [ref=e21]"
        )
        .is_err());
    }
    #[test]
    fn label_is_not_template() {
        assert!(!rust_template(&VIEW.replace("C++", "Rust")));
        assert!(rust_template(
            &VIEW.replace("placeholder", "impl Solution { pub fn foo() {} }")
        ));
    }
    #[test]
    fn invalid_reference() {
        assert!(reference("button [ref=div]").is_none());
        assert!(reference("button [ref=e]").is_none());
    }
}
