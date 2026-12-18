//! Pure, offline discovery. A match is a proposal, never permission to call it.
use serde_json::{Map, Value, json};

type Result<T> = std::result::Result<T, String>;

fn words(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut w = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let boundary = c.is_uppercase()
            && i > 0
            && (chars[i - 1].is_lowercase()
                || chars[i - 1].is_numeric()
                || chars.get(i + 1).is_some_and(|next| next.is_lowercase()));
        if (!c.is_alphanumeric() || boundary) && !w.is_empty() {
            out.push(std::mem::take(&mut w));
        }
        if c.is_alphanumeric() {
            w.extend(c.to_lowercase());
        }
    }
    if !w.is_empty() {
        out.push(w);
    }
    out
}

fn creation(w: &str) -> bool {
    matches!(
        w,
        "create"
            | "creates"
            | "creating"
            | "creation"
            | "add"
            | "adds"
            | "insert"
            | "inserts"
            | "register"
            | "registers"
    )
}

fn conflicting(w: &str) -> bool {
    matches!(
        w,
        "update"
            | "updates"
            | "replace"
            | "upsert"
            | "delete"
            | "remove"
            | "preview"
            | "validate"
            | "check"
            | "simulate"
            | "search"
            | "cancel"
            | "test"
            | "batch"
            | "bulk"
            | "many"
            | "multiple"
            | "not"
            | "never"
            | "without"
    )
}

fn subject(tokens: &[String]) -> Vec<&str> {
    tokens
        .iter()
        .map(String::as_str)
        .filter(|w| {
            !creation(w)
                && !matches!(
                    *w,
                    "a" | "an"
                        | "the"
                        | "new"
                        | "one"
                        | "single"
                        | "please"
                        | "to"
                        | "of"
                        | "for"
                        | "in"
                        | "with"
                        | "by"
                        | "on"
                        | "into"
                        | "post"
                        | "put"
                )
        })
        .collect()
}

fn same_word(a: &str, b: &str) -> bool {
    fn plural(s: &str, p: &str) -> bool {
        p.strip_suffix('s') == Some(s)
            || p.strip_suffix("es") == Some(s)
            || s.strip_suffix('y')
                .is_some_and(|stem| p.strip_suffix("ies") == Some(stem))
    }
    a == b || plural(a, b) || plural(b, a)
}

fn local<'a>(spec: &'a Value, r: &str) -> Result<&'a Value> {
    let pointer = r
        .strip_prefix('#')
        .filter(|p| p.starts_with('/'))
        .ok_or_else(|| format!("unsupported reference {r}"))?;
    spec.pointer(pointer)
        .ok_or_else(|| format!("missing reference {r}"))
}

fn follow<'a>(spec: &'a Value, mut v: &'a Value) -> Result<&'a Value> {
    for _ in 0..32 {
        match v["$ref"].as_str() {
            Some(r) => v = local(spec, r)?,
            None => return Ok(v),
        }
    }
    Err("cyclic or excessively deep reference".into())
}

// Bound work even for a graph with repeated allOf references. Leave property
// schemas intact so recursive object fields do not trigger infinite expansion.
fn merge_schema(spec: &Value, v: &Value, out: &mut Value, budget: &mut usize) -> Result<()> {
    *budget = budget
        .checked_sub(1)
        .ok_or("schema expansion limit exceeded")?;
    let obj = v.as_object().ok_or("expected a schema object")?;
    if let Some(r) = obj.get("$ref") {
        merge_schema(
            spec,
            local(spec, r.as_str().ok_or("invalid $ref")?)?,
            out,
            budget,
        )?;
    }
    if let Some(all) = obj.get("allOf") {
        for part in all.as_array().ok_or("invalid allOf")? {
            merge_schema(spec, part, out, budget)?;
        }
    }
    for (k, value) in obj {
        match k.as_str() {
            "$ref" | "allOf" => (),
            "oneOf" | "anyOf" | "if" | "not" => return Err("ambiguous request schema".into()),
            "required" => {
                let required = out["required"].as_array_mut().unwrap();
                for name in value.as_array().ok_or("invalid required list")? {
                    if !name.is_string() {
                        return Err("invalid required field".into());
                    }
                    if !required.contains(name) {
                        required.push(name.clone());
                    }
                }
            }
            "properties" => {
                for (name, prop) in value.as_object().ok_or("invalid properties")? {
                    let props = out["properties"].as_object_mut().unwrap();
                    if props.get(name).is_some_and(|prev| prev != prop) {
                        return Err(format!("conflicting allOf property {name}"));
                    }
                    props.insert(name.clone(), prop.clone());
                }
            }
            "description" | "title" | "example" | "examples" => out[k] = value.clone(),
            _ if !out[k].is_null() && &out[k] != value => {
                return Err(format!("conflicting allOf constraint {k}"));
            }
            _ => out[k] = value.clone(),
        }
    }
    Ok(())
}

fn request_schema(spec: &Value, item: &Value, op: &Value) -> Result<Value> {
    let raw = if spec["swagger"] == "2.0" {
        let mut bodies = Map::new();
        for scope in [item, op] {
            if let Some(params) = scope["parameters"].as_array() {
                for p in params {
                    let p = follow(spec, p)?;
                    if p["in"] == "body" {
                        let name = p["name"].as_str().ok_or("unnamed body parameter")?;
                        bodies.insert(name.to_owned(), p["schema"].clone());
                    }
                }
            }
        }
        if bodies.len() != 1 {
            return Err("expected one body parameter".into());
        }
        bodies.into_iter().next().unwrap().1
    } else {
        let body = follow(spec, &op["requestBody"])?;
        let content = body["content"].as_object().ok_or("no request content")?;
        let mut json_media = content.iter().filter(|(name, _)| {
            let mime = name
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            mime == "application/json" || mime.ends_with("+json")
        });
        let (_, media) = json_media.next().ok_or("no JSON request media type")?;
        if json_media.next().is_some() {
            return Err("ambiguous JSON request media type".into());
        }
        media["schema"].clone()
    };
    let mut schema = json!({"type":"object","properties":{},"required":[]});
    merge_schema(spec, &raw, &mut schema, &mut 96)?;
    let props = schema["properties"].as_object().unwrap();
    if props.is_empty() {
        return Err("no declared object fields".into());
    }
    for name in schema["required"].as_array().unwrap() {
        if !props.contains_key(name.as_str().unwrap()) {
            return Err(format!("undeclared required property {name}"));
        }
    }
    Ok(schema)
}

fn path_params(mut path: &str) -> Result<Vec<&str>> {
    let mut names = Vec::new();
    while let Some((head, tail)) = path.split_once('{') {
        let (name, rest) = tail.split_once('}').ok_or("invalid path template")?;
        if head.contains('}') || name.is_empty() || name.contains(['{', '/']) {
            return Err("invalid path template".into());
        }
        names.push(name);
        path = rest;
    }
    if path.contains('}') {
        return Err("invalid path template".into());
    }
    Ok(names)
}

/// Match a single English create intent against operation metadata. Paths stay
/// relative to the documented base. No network, examples, response data or
/// preconfigured vocabulary of business objects is needed to pick a resource.
pub fn discover(spec: &Value, intent: &str) -> Result<Value> {
    if spec["swagger"] != "2.0"
        && !spec["openapi"]
            .as_str()
            .is_some_and(|s| s.starts_with("3."))
    {
        return Err("expected Swagger 2 or OpenAPI 3".into());
    }
    let intent = words(intent);
    let wanted = subject(&intent);
    if wanted.is_empty()
        || !intent.iter().any(|w| creation(w))
        || intent
            .iter()
            .any(|w| conflicting(w) || matches!(w.as_str(), "or" | "and"))
    {
        return Err("expected a single unambiguous create intent".into());
    }
    let mut choices = Vec::new();
    for (path, item) in spec["paths"].as_object().ok_or("missing paths")? {
        if !path.starts_with('/') {
            continue;
        }
        let item = follow(spec, item)?;
        let leaf = words(
            path.rsplit('/')
                .find(|s| !s.is_empty() && !s.contains('{'))
                .unwrap_or(""),
        );
        for method in ["post", "put"] {
            let op = &item[method];
            if !op.is_object() || op["deprecated"] == true {
                continue;
            }
            let id = words(op["operationId"].as_str().unwrap_or(""));
            let summary = words(op["summary"].as_str().unwrap_or(""));
            let signals = summary.iter().chain(&id);
            if !signals.clone().any(|w| creation(w)) || signals.chain(&leaf).any(|w| conflicting(w))
            {
                continue;
            }
            let mut score = 0;
            let mut reasons = vec!["explicit creation verb".to_string()];
            let mut exact = false;
            for (origin, tokens, weight) in [
                ("summary", &summary, 5),
                ("operationId", &id, 5),
                ("path leaf", &leaf, 4),
            ] {
                let terms = subject(tokens);
                if terms
                    .windows(wanted.len())
                    .any(|part| part.iter().zip(&wanted).all(|(a, b)| same_word(a, b)))
                {
                    let full = terms.len() == wanted.len();
                    exact |= full;
                    score += if full { weight * 2 } else { weight };
                    reasons.push(format!(
                        "{origin} {} match",
                        if full { "exact" } else { "phrase" }
                    ));
                }
            }
            // Partial matches alone can describe a related but different resource.
            if !exact {
                continue;
            }
            let schema = request_schema(spec, item, op);
            if let Ok(s) = &schema {
                let title = words(s["title"].as_str().unwrap_or(""));
                let tags = op["tags"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str);
                for (name, matches) in [
                    ("schema title", subject(&title) == wanted),
                    ("tag", tags.map(words).any(|w| subject(&w) == wanted)),
                ] {
                    if matches {
                        score += 1;
                        reasons.push(format!("{name} match"));
                    }
                }
            }
            let metadata = json!({"method":method.to_uppercase(), "path":path,
                "operationId":op["operationId"], "summary":op["summary"],
                "score":score,"reasons":reasons});
            choices.push((score, metadata, op, path, schema));
        }
    }
    choices.sort_by(|a, b| b.0.cmp(&a.0));
    let (score, _, _, _, _) = choices
        .first()
        .ok_or("no matching single-resource create operation")?;
    if choices.get(1).is_some_and(|other| other.0 == *score) {
        return Err("ambiguous create operation: tied best matches".into());
    }
    let candidates: Vec<_> = choices.iter().map(|c| c.1.clone()).collect();
    let (_, mut result, op, path, schema) = choices.remove(0);
    result["pathParams"] = json!(path_params(path)?);
    result["schema"] = schema?;
    result["security"] = op
        .get("security")
        .or_else(|| spec.get("security"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    result["responses"] = op["responses"].clone();
    result["candidates"] = Value::Array(candidates);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swagger_inheritance_and_template_order() {
        let api = json!({"swagger":"2.0","basePath":"/v1","security":[{"key":[]}],
            "paths":{"/{zone}/groups/{group}/bookings":{"post":{
                "operationId":"createBooking", "summary":"Add a booking",
                "parameters":[{"in":"body","name":"payload","schema":{"$ref":"#/definitions/New"}}],
                "responses":{"201":{"description":"ok"}}}}},
            "definitions":{
                "Base":{"properties":{"start":{"type":"string","description":"UTC"}},"required":["start"]},
                "New":{"allOf":[{"$ref":"#/definitions/Base"},
                    {"properties":{"end":{"type":"string"}},"required":["end"]}]}}});
        let op = discover(&api, "create a booking").unwrap();
        assert_eq!(op["path"], "/{zone}/groups/{group}/bookings");
        assert_eq!(op["pathParams"], json!(["zone", "group"]));
        assert_eq!(op["schema"]["required"], json!(["start", "end"]));
        assert_eq!(op["schema"]["properties"]["start"]["description"], "UTC");
        assert_eq!(op["security"], api["security"]);
        assert!(discover(&api, "create a group").is_err());
    }

    #[test]
    fn camel_case_put_and_tie() {
        let mut api = json!({"openapi":"3.0.3","security":[{"token":[]}],
            "components":{"schemas":{"Input":{"type":"object","properties":{"n":{"type":"integer"}}}}},
            "paths":{"/x":{"put":{"operationId":"addBlueWidget","security":[],
                "requestBody":{"content":{"application/json":{"schema":{"$ref":"#/components/schemas/Input"}}}},
                "responses":{"201":{"description":"ok"}}}}}});
        let picked = discover(&api, "create blue widget").unwrap();
        assert_eq!(picked["method"], "PUT");
        assert_eq!(picked["security"], json!([]));
        assert!(discover(&api, "create widget").is_err());
        api["paths"]["/y"] = api["paths"]["/x"].clone();
        api["paths"]["/y"]["put"]["operationId"] = json!("createBlueWidget");
        assert!(
            discover(&api, "create blue widget")
                .unwrap_err()
                .contains("ambiguous")
        );
    }
}
