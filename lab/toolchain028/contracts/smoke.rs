mod quick;

fn main() {
    let port: u16 = std::env::args().nth(1).unwrap().parse().unwrap();
    let url = format!("http://127.0.0.1:{port}");
    let transport = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();
    let client = preview_sdk::Client::new_with_client(&url, transport);
    let request: preview_sdk::types::PreviewRequest =
        serde_json::from_str(include_str!("request.json")).unwrap();
    let response = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(client.preview_task(&request))
        .unwrap();
    let decoded: quick::PreviewResponse =
        serde_json::from_value(serde_json::to_value(response.into_inner()).unwrap()).unwrap();
    let expected: serde_json::Value = serde_json::from_str(include_str!("example.json")).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), expected);
    assert!(!decoded.will_write);
    println!("{}", serde_json::to_string(&decoded).unwrap());
}
