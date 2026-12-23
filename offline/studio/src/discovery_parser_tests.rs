use super::*;

#[test]
fn openapi_inheritance_and_body_contract() {
    let doc = json!({"openapi":"3.1.0","info":{"title":"订单","version":"1.1"},
    "security":[{"OAuth":["orders:read"]}],
    "components":{"schemas":{"Input":{"allOf":[
        {"properties":{"id":{"type":"integer","readOnly":true},"title":{"type":"string","example":"PRIVATE"}}},
        {"required":["title"],"properties":{"quantity":{"type":"integer"}}}
    ]}}},
    "paths":{"/orders/{id}":{
        "parameters":[{"in":"path","name":"id","schema":{"type":"integer"}},
            {"in":"query","name":"q","schema":{"type":"string"}}],
        "get":{"operationId":"fetch","responses":{"200":{"description":"PRIVATE"}}},
        "post":{"security":[],"parameters":[{"in":"query","name":"q","required":true,"schema":{"type":"integer"}}],
            "requestBody":{"required":true,"content":{"application/json":{"schema":{"$ref":"#/components/schemas/Input"}}}}}
    }}});
    let report = parse(&doc.to_string()).unwrap();
    let get = &report["operations"][0];
    let post = &report["operations"][1];
    assert_eq!(report["executionAllowed"], false);
    assert_eq!(get["auth"], json!(["OAuth (orders:read)"]));
    assert_eq!(get["responseCodes"], json!(["200"]));
    assert_eq!(get["params"][0]["required"], true);
    assert_eq!(post["authState"], "none");
    assert_eq!(post["bodyRequired"], true);
    assert_eq!(post["params"][1]["kind"], "integer");
    assert_eq!(post["params"].as_array().unwrap().len(), 4);
    assert_eq!(
        post["params"][3],
        json!({"name":"title","location":"body","kind":"string","required":true})
    );
    assert!(!report.to_string().contains("PRIVATE"));
}

#[test]
fn swagger_parameters_redaction_and_auth_alternatives() {
    let doc = json!({"swagger":"2.0","security":[{"session":[]},{}],
        "definitions":{"Book":{"properties":{"price":{"type":"number"}},"required":["price"]}},
        "paths":{"/book?key=PRIVATE":{"post":{
            "parameters":[{"in":"body","name":"input","schema":{"$ref":"#/definitions/Book"}}],
            "summary":"Bearer PRIVATE","description":"https://example.org/x?token=PRIVATE"},
            "delete":{"security":[{"user":[],"org":[]}]}}}});
    let report = parse(&doc.to_string()).unwrap();
    assert!(!report.to_string().contains("PRIVATE"));
    let rows = &report["operations"];
    assert_eq!(rows[0]["path"], "/book");
    assert_eq!(rows[0]["authState"], "optional");
    assert_eq!(rows[0]["params"][0]["name"], "price");
    assert_eq!(rows[1]["risk"], "delete");
    assert_eq!(rows[1]["auth"], json!(["org + user"]));
}

#[test]
fn external_and_cyclic_refs_are_not_dereferenced() {
    let doc = json!({"openapi":"3.0.3","components":{"parameters":{"Self":{"$ref":"#/components/parameters/Self"}}},
        "paths":{"/docs":{"get":{"parameters":[{"$ref":"#/components/parameters/Self"},{"$ref":"http://127.0.0.1:9/PRIVATE"}]}}}});
    let report = parse(&doc.to_string()).unwrap();
    assert_eq!(report["operations"][0]["params"], json!([]));
    assert_eq!(report["warnings"].as_array().unwrap().len(), 2);
    assert!(!report.to_string().contains("PRIVATE"));
    let cyclic = json!({"swagger":"2.0","definitions":{"Loop":{"allOf":[{"$ref":"#/definitions/Loop"}]}},
        "paths":{"/item":{"post":{"parameters":[{"name":"body","in":"body","schema":{"$ref":"#/definitions/Loop"}}]}}}});
    assert!(parse(&cyclic.to_string()).is_err());
}

#[test]
fn duplicate_ids_and_limits() {
    assert_eq!(text("/task-items", 100), "/task-items");
    assert_eq!(text("token sk-private", 100), "[已省略]");
    let duplicate = json!({"swagger":"2.0","paths":{"/items":{"get":{"operationId":"x"},"put":{"operationId":"x"}}}});
    assert!(parse(&duplicate.to_string()).unwrap_err().contains("重复"));
    assert!(parse(&" ".repeat(LIMIT + 1)).is_err());
    for bad in [
        "not json",
        r#"{"openapi":"2.0","paths":{}}"#,
        r#"{"swagger":"2.0","paths":{}}"#,
    ] {
        assert!(parse(bad).is_err());
    }
    let mut many = json!({"swagger":"2.0","paths":{}});
    for i in 0..=MAX_OPS {
        many["paths"][format!("/items/{i}")] = json!({"get":{}});
    }
    assert!(parse(&many.to_string()).unwrap_err().contains("2,000"));
}
