//! A recipe is data, never a macro or command line. It contains no runtime refs or typed values.
use super::*;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    name: String,
    id: String,
    identity: String,
    steps: Vec<Step>,
}
impl Recipe {
    fn summary(&self) -> Value {
        json!({"id":self.id,"name":self.name,"count":self.steps.len(),"inputs":self.steps.iter().filter(|s|s.text.is_some()).count()})
    }
}
fn store() -> R<PathBuf> {
    let p = dir()?.join("recipes");
    fs::create_dir_all(&p).map_err(|_| "storage")?;
    Ok(p)
}
fn read(link: &Link, id: &str) -> R<Recipe> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid".into());
    }
    let p = store()?.join(format!("{id}.json"));
    if !p
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() < 65536)
    {
        return Err("stale_recipe".into());
    }
    let r: Recipe =
        serde_json::from_slice(&fs::read(p).map_err(|_| "storage")?).map_err(|_| "stale_recipe")?;
    if r.identity != link.target.identity || r.id != id || !steps_ok(&r.steps) {
        return Err("stale_recipe".into());
    }
    Ok(r)
}
pub fn list(link: &Link) -> R<Value> {
    let mut items = Vec::new();
    for f in fs::read_dir(store()?).map_err(|_| "storage")?.flatten() {
        let p = f.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if let Some(id) = p.file_stem().and_then(|v| v.to_str()) {
            if let Ok(r) = read(link, id) {
                items.push(r.summary())
            }
        }
    }
    items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"items":items}))
}
pub fn forget(link: &Link, args: &Value) -> R<Value> {
    let r = read(link, args["id"].as_str().ok_or("invalid")?)?;
    fs::remove_file(store()?.join(format!("{}.json", r.id))).map_err(|_| "storage")?;
    Ok(json!({"removed":true}))
}
pub fn preview(view: &native::View, steps: &[Step]) -> R<Value> {
    if !steps_ok(steps) {
        return Err("invalid_plan".into());
    }
    let mut rows = vec![];
    let mut any_invoke = false;
    let mut future = std::collections::HashMap::new();
    for step in steps {
        let n = view.find(&step.id)?;
        valid(n, view, step)?;
        let previous = *future.entry(&step.id).or_insert(n.state);
        // Never use a read-only preview as an equality oracle for existing field values.
        let skip = step.desired.is_some() && previous == step.desired;
        future.insert(&step.id, step.desired);
        any_invoke |= n.action == "invoke";
        rows.push(json!({"label":n.label,"role":n.role,"action":n.action,"value":previous,
            "desired":step.desired,"expect":step.expect,"skip":skip,"textLength":step.text.as_ref().map(|v|v.chars().count())}));
    }
    Ok(json!({"ready":true,"steps":rows,"effect":if any_invoke{"invoke"}else{"controls"}}))
}
pub fn handle(
    action: &str,
    link: &Link,
    args: &Value,
    view: &native::View,
    external: bool,
) -> R<Value> {
    if action == "resolve" {
        let r = read(link, args["id"].as_str().ok_or("invalid")?)?;
        let mut steps = r.steps;
        if external {
            // Saved input is local. The caller supplies this run's parameters in step order.
            let values: Vec<String> =
                serde_json::from_value(args.get("values").cloned().unwrap_or(json!([])))
                    .map_err(|_| "invalid")?;
            if values.len() != steps.iter().filter(|s| s.text.is_some()).count() {
                return Err("provide_values".into());
            }
            for (step, text) in steps.iter_mut().filter(|s| s.text.is_some()).zip(values) {
                step.text = Some(text)
            }
        }
        for step in &mut steps {
            let mut matching = view.nodes.iter().filter(|n| n.selector == step.id);
            let n = matching.next().ok_or("stale_recipe")?;
            if n.duplicate || matching.next().is_some() {
                return Err("ambiguous".into());
            }
            step.id.clone_from(&n.id);
        }
        return Ok(json!({"steps":steps,"preview":preview(view,&steps)?}));
    }
    let mut steps: Vec<Step> =
        serde_json::from_value(args["steps"].clone()).map_err(|_| "invalid_plan")?;
    let plan = preview(view, &steps)?;
    if action == "preview" {
        return Ok(plan);
    }
    let name = args["name"].as_str().unwrap_or_default().trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("invalid_name".into());
    }
    for step in &mut steps {
        step.id = view.find(&step.id)?.selector.clone();
    }
    let r = Recipe {
        name: name.to_owned(),
        id: key()?,
        identity: link.target.identity.clone(),
        steps,
    };
    if !link.live() {
        return Err("session_changed".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(store()?.join(format!("{}.json", r.id)))
        .map_err(|_| "storage")?;
    file.write_all(json!(r).to_string().as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "storage")?;
    Ok(r.summary())
}
