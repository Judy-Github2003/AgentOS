//! Bounded HTTP access to the two loopback-only lab applications.
use reqwest::{Client, Method, RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path, time::Duration};
use url::Url;

const MAX_RESPONSE: usize = 2 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub admin_base: String,
    pub store_base: String,
    pub admin_username: String,
    pub admin_password: String,
}

impl Config {
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes =
            fs::read(path).map_err(|_| "private Mall adapter configuration is unavailable")?;
        if bytes.len() > 16384 {
            return Err("Mall adapter configuration is too large".into());
        }
        let value: Self =
            serde_json::from_slice(&bytes).map_err(|_| "invalid Mall adapter configuration")?;
        if value.admin_username.trim().is_empty() || value.admin_password.is_empty() {
            return Err("provide a private synthetic Mall admin account".into());
        }
        Ok(value)
    }
}

pub struct Session {
    http: Client,
    base: Url,
    authorization: Option<String>,
}

impl Session {
    pub fn local(base: &str) -> Result<Self, String> {
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(7))
            .user_agent(concat!("agentos-mall/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| "cannot create the Mall HTTP client")?;
        let Ok(mut base) = Url::parse(base) else {
            return Err("bad Mall API base".into());
        };
        if base.scheme() != "http"
            || base.host_str() != Some("127.0.0.1")
            || base.port().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err("Mall API requires HTTP on 127.0.0.1 with an explicit port".into());
        }
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        Ok(Self {
            http,
            base,
            authorization: None,
        })
    }

    pub fn authenticate(&mut self, authorization: String) {
        self.authorization = Some(authorization);
    }

    pub async fn get(
        &self,
        action: &str,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, String> {
        let request = self.request(Method::GET, path)?;
        response(action, request.query(query).send().await).await
    }

    pub async fn post_json(
        &self,
        action: &str,
        path: &str,
        query: &[(&str, String)],
        value: &impl Serialize,
    ) -> Result<Value, String> {
        let request = self.request(Method::POST, path)?;
        response(action, request.query(query).json(value).send().await).await
    }

    pub async fn post_form(
        &self,
        action: &str,
        path: &str,
        form: &[(&str, String)],
    ) -> Result<Value, String> {
        let request = self.request(Method::POST, path)?;
        response(action, request.form(form).send().await).await
    }

    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, String> {
        let joined = self
            .base
            .join(path.trim_start_matches('/'))
            .map_err(|_| "invalid API route")?;
        if self.base.origin() != joined.origin() || !joined.path().starts_with(self.base.path()) {
            return Err("Mall route escaped the configured local API base".into());
        }
        let mut request = self.http.request(method, joined);
        if let Some(header) = &self.authorization {
            request = request.header("Authorization", header);
        }
        Ok(request)
    }
}

async fn response(
    action: &str,
    response: Result<Response, reqwest::Error>,
) -> Result<Value, String> {
    let mut response = response.map_err(|error| {
        if error.is_timeout() {
            format!("{action}: local request timed out")
        } else {
            format!("{action}: could not reach the local Mall service")
        }
    })?;
    if !response.status().is_success() {
        return Err(format!("{action}: HTTP {}", response.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| format!("{action}: incomplete response"))?
    {
        if body.len() + chunk.len() > MAX_RESPONSE {
            return Err(format!("{action}: response exceeds size limit"));
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| format!("{action}: invalid JSON response"))
}
