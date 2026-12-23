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
    let p = (if agent::active() {
        agent::root()?
    } else {
        dir()?
    })
    .join("recipes");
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
    if action != "save" || external {
        return Err("not_allowed".into());
    }
    for step in &mut steps {
        step.id = view.find(&step.id)?.selector.clone();
    }
    save(link, args, steps)
}

// Preserve only pre-dispatch selectors and argument shapes, never typed values,
// transient refs, control names or the original verification labels.
pub(super) fn anchor(selector: &str, action: &str, step: &Step) -> Value {
    json!({"selector":selector,"action":action,"desired":step.desired,
           "expectDigest":step.expect.as_deref().map(hash)})
}

pub(super) fn template(digest: &str, anchors: Vec<Value>) -> Value {
    let checksum = hash(&json!([digest, anchors]).to_string());
    json!({"anchors":anchors,"checksum":checksum})
}

fn materialize(digest: &str, template: &Value, mut steps: Vec<Step>) -> R<Vec<Step>> {
    let anchors = template["anchors"].as_array().ok_or("not_verified")?;
    if anchors.len() != steps.len()
        || !steps_ok(&steps)
        || template["checksum"] != hash(&json!([digest, anchors]).to_string())
    {
        return Err("not_verified".into());
    }
    for (step, entry) in steps.iter_mut().zip(anchors) {
        let selector = entry["selector"].as_str().ok_or("not_verified")?;
        let action = entry["action"].as_str().ok_or("not_verified")?;
        let compatible = match action {
            "fill" => step.text.is_some(),
            "invoke" => step.expect.is_some(),
            "toggle" | "expand" => step.desired.is_some(),
            "select" => step.desired == Some(true),
            _ => false,
        };
        if !compatible || *entry != anchor(selector, action, step) {
            return Err("not_verified".into());
        }
        step.id = selector.to_owned();
        if step.text.is_some() {
            step.text = Some("{input}".into());
        }
    }
    if !steps_ok(&steps) {
        return Err("not_verified".into());
    }
    Ok(steps)
}

pub(super) fn learn(link: &Link, args: &Value, record: &Value, steps: Vec<Step>) -> R<Value> {
    let digest = hash(&json!([link.nonce, steps]).to_string());
    if !agent::active()
        || !link.write
        || record["digest"] != digest
        || record["receipt"]["status"] != "verified"
        || record["receipt"]["operation"] != args["operation"]
    {
        return Err("not_verified".into());
    }
    // The prior operation may have navigated away. Resolution against live UIA
    // belongs to desktop_resolve, when the original starting view is back.
    save(
        link,
        args,
        materialize(&digest, &record["template"], steps)?,
    )
}

fn save(link: &Link, args: &Value, steps: Vec<Step>) -> R<Value> {
    let name = args["name"].as_str().unwrap_or_default().trim();
    if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
        return Err("invalid_name".into());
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

#[cfg(test)]
mod learned_tests {
    use super::*;

    #[test]
    fn verified_selectors_survive_navigation_without_another_view() {
        let steps: Vec<Step> = serde_json::from_value(json!([
            {"ref":"1".repeat(64),"text":"synthetic entry"},
            {"ref":"2".repeat(64),"desired":true},
            {"ref":"3".repeat(64),"expect":"synthetic confirmation"}
        ]))
        .unwrap();
        let digest = hash(&json!(steps).to_string());
        let snapshot = template(
            &digest,
            vec![
                anchor(&"a".repeat(64), "fill", &steps[0]),
                anchor(&"b".repeat(64), "toggle", &steps[1]),
                anchor(&"c".repeat(64), "invoke", &steps[2]),
            ],
        );
        let wire = snapshot.to_string();
        assert!(!wire.contains("synthetic"));
        assert!(!wire.contains(&steps[0].id));
        let replay = materialize(&digest, &snapshot, steps).unwrap();
        assert_eq!(replay[0].id, "a".repeat(64));
        assert_eq!(replay[0].text.as_deref(), Some("{input}"));
        assert_eq!(replay[1].desired, Some(true));
        assert_eq!(replay[2].expect.as_deref(), Some("synthetic confirmation"));
        assert!(!json!(replay).to_string().contains("synthetic entry"));
    }

    #[test]
    fn refuse_damaged_missing_or_misbound_template() {
        let steps: Vec<Step> = serde_json::from_value(json!([
            {"ref":"1".repeat(64),"expect":"Done"}
        ]))
        .unwrap();
        let valid = anchor(&"a".repeat(64), "invoke", &steps[0]);
        let mut old = template("op", vec![valid]);
        assert!(materialize("other", &old, steps.clone()).is_err());
        assert!(materialize("op", &Value::Null, steps.clone()).is_err());
        let invalid = template("op", vec![anchor(&"a".repeat(64), "fill", &steps[0])]);
        assert!(materialize("op", &invalid, steps.clone()).is_err());
        old["anchors"][0]["selector"] = json!("b".repeat(64));
        assert!(materialize("op", &old, steps).is_err());
    }
}
