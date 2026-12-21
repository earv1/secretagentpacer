use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, redirect};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;
use url::Url;

use super::ProviderError;

pub const MAX_BODY_BYTES: usize = 1_048_576;
pub const DEFAULT_USER_AGENT: &str = "SecretAgentPacer/1.0";
const MAX_REDIRECTS: usize = 10;

const SENSITIVE_HEADER_FRAGMENTS: &[&str] = &[
    "authorization",
    "auth",
    "token",
    "secret",
    "key",
    "cookie",
];

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: HashMap<String, String>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: "GET".to_string(),
            url: url.into(),
            headers: HashMap::new(),
            body: None,
            timeout: Duration::from_secs(20),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn send(&self, req: HttpRequest) -> Result<HttpResponse, ProviderError>;
}

/// Strips credential-bearing headers when a redirect crosses origins (different host, port,
/// or scheme downgrade such as https -> http), matching `RedirectCredentialStripper` in `HTTP.swift`.
pub fn sanitized_redirect(original: &Url, redirect_location: &Url, headers: &HeaderMap) -> HeaderMap {
    let same_host = original
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        == redirect_location
            .host_str()
            .map(|h| h.to_ascii_lowercase());
    let same_port = original.port_or_known_default() == redirect_location.port_or_known_default();
    let scheme_downgrade =
        original.scheme().eq_ignore_ascii_case("https") && !redirect_location.scheme().eq_ignore_ascii_case("https");

    if same_host && same_port && !scheme_downgrade {
        return headers.clone();
    }

    let mut sanitized = HeaderMap::new();
    for (name, value) in headers.iter() {
        let lower = name.as_str().to_ascii_lowercase();
        let is_sensitive = SENSITIVE_HEADER_FRAGMENTS
            .iter()
            .any(|frag| lower.contains(frag));
        if !is_sensitive {
            sanitized.append(name.clone(), value.clone());
        }
    }
    sanitized
}

/// Short, token-free error text from a JSON error body (max 160 chars).
pub fn http_error_summary(data: &[u8]) -> String {
    let Ok(val) = serde_json::from_slice::<Value>(data) else {
        return String::new();
    };
    let msg = val
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .or_else(|| val.get("message").and_then(Value::as_str))
        .or_else(|| val.get("detail").and_then(Value::as_str));
    match msg {
        Some(m) => m.chars().take(160).collect(),
        None => String::new(),
    }
}

pub struct ReqwestTransport {
    client: reqwest::Client,
    max_body_bytes: usize,
}

impl Default for ReqwestTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestTransport {
    pub fn new() -> Self {
        Self::with_max_body_bytes(MAX_BODY_BYTES)
    }

    pub fn with_max_body_bytes(max_body_bytes: usize) -> Self {
        let client = reqwest::Client::builder()
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("reqwest client with rustls-tls-webpki-roots");
        Self {
            client,
            max_body_bytes,
        }
    }
}

pub async fn read_capped_response(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<(u16, Vec<u8>), ProviderError> {
    let status = resp.status().as_u16();
    if let Some(len) = resp.content_length() {
        if len as usize > max_bytes {
            return Err(ProviderError::Network(format!(
                "Response body exceeded {} bytes",
                max_bytes
            )));
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| ProviderError::Network(e.to_string()))?
    {
        if buf.len() + chunk.len() > max_bytes {
            return Err(ProviderError::Network(format!(
                "Response body exceeded {} bytes",
                max_bytes
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok((status, buf))
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn send(&self, req: HttpRequest) -> Result<HttpResponse, ProviderError> {
        let mut current_url = Url::parse(&req.url)
            .map_err(|e| ProviderError::NotConfigured(format!("Invalid URL \"{}\": {e}", req.url)))?;
        let mut current_method = Method::from_bytes(req.method.trim().to_ascii_uppercase().as_bytes())
            .map_err(|e| ProviderError::NotConfigured(format!("Invalid HTTP method \"{}\": {e}", req.method)))?;

        let mut headers = HeaderMap::new();
        for (k, v) in &req.headers {
            let name = HeaderName::from_bytes(k.trim().as_bytes())
                .map_err(|e| ProviderError::NotConfigured(format!("Invalid header name \"{k}\": {e}")))?;
            let val = HeaderValue::from_str(v)
                .map_err(|e| ProviderError::NotConfigured(format!("Invalid header value for \"{k}\": {e}")))?;
            headers.insert(name, val);
        }
        if !headers.contains_key(reqwest::header::USER_AGENT) {
            headers.insert(
                reqwest::header::USER_AGENT,
                HeaderValue::from_static(DEFAULT_USER_AGENT),
            );
        }
        if !headers.contains_key(reqwest::header::ACCEPT) {
            headers.insert(
                reqwest::header::ACCEPT,
                HeaderValue::from_static("application/json"),
            );
        }

        let mut current_body = req.body;

        for _ in 0..=MAX_REDIRECTS {
            let mut builder = self
                .client
                .request(current_method.clone(), current_url.clone())
                .headers(headers.clone())
                .timeout(req.timeout);
            if let Some(ref b) = current_body {
                builder = builder.body(b.clone());
            }

            let resp = builder
                .send()
                .await
                .map_err(|e| ProviderError::Network(e.to_string()))?;

            let status = resp.status();
            if status.is_redirection() {
                if let Some(loc) = resp.headers().get(reqwest::header::LOCATION) {
                    let loc_str = loc
                        .to_str()
                        .map_err(|e| ProviderError::Network(format!("Invalid redirect Location: {e}")))?;
                    let next_url = current_url
                        .join(loc_str)
                        .map_err(|e| ProviderError::Network(format!("Invalid redirect URL \"{loc_str}\": {e}")))?;
                    headers = sanitized_redirect(&current_url, &next_url, &headers);
                    if status == reqwest::StatusCode::SEE_OTHER
                        || ((status == reqwest::StatusCode::MOVED_PERMANENTLY
                            || status == reqwest::StatusCode::FOUND)
                            && current_method == Method::POST)
                    {
                        current_method = Method::GET;
                        current_body = None;
                    }
                    current_url = next_url;
                    continue;
                }
            }

            let (code, body) = read_capped_response(resp, self.max_body_bytes).await?;
            return Ok(HttpResponse { status: code, body });
        }

        Err(ProviderError::Network("Too many redirects".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{AUTHORIZATION, COOKIE, USER_AGENT};

    #[test]
    fn sanitized_redirect_keeps_headers_on_same_origin() {
        let orig = Url::parse("https://api.example.com/v1/usage").unwrap();
        let next = Url::parse("https://api.example.com/v2/usage").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer secret"));
        headers.insert(COOKIE, HeaderValue::from_static("sid=123"));
        headers.insert(USER_AGENT, HeaderValue::from_static("SecretAgentPacer/1.0"));

        let out = sanitized_redirect(&orig, &next, &headers);
        assert_eq!(out.get(AUTHORIZATION).unwrap(), "Bearer secret");
        assert_eq!(out.get(COOKIE).unwrap(), "sid=123");
        assert_eq!(out.get(USER_AGENT).unwrap(), "SecretAgentPacer/1.0");
    }

    #[test]
    fn sanitized_redirect_strips_credentials_on_cross_origin_and_downgrade() {
        let orig = Url::parse("https://api.example.com/v1/usage").unwrap();
        let cross = Url::parse("https://other.example.com/usage").unwrap();
        let downgrade = Url::parse("http://api.example.com/usage").unwrap();

        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer secret"));
        headers.insert(COOKIE, HeaderValue::from_static("sid=123"));
        headers.insert(
            HeaderName::from_static("proxy-authorization"),
            HeaderValue::from_static("Basic abc"),
        );
        headers.insert(
            HeaderName::from_static("x-api-key"),
            HeaderValue::from_static("k123"),
        );
        headers.insert(USER_AGENT, HeaderValue::from_static("SecretAgentPacer/1.0"));

        for target in [&cross, &downgrade] {
            let out = sanitized_redirect(&orig, target, &headers);
            assert!(out.get(AUTHORIZATION).is_none());
            assert!(out.get(COOKIE).is_none());
            assert!(out.get("proxy-authorization").is_none());
            assert!(out.get("x-api-key").is_none());
            assert_eq!(out.get(USER_AGENT).unwrap(), "SecretAgentPacer/1.0");
        }
    }

    #[test]
    fn error_summary_extracts_capped_message() {
        let long_msg = "x".repeat(200);
        let body = serde_json::json!({ "error": { "message": long_msg } });
        let summary = http_error_summary(body.to_string().as_bytes());
        assert_eq!(summary.len(), 160);
    }

    #[tokio::test]
    async fn reqwest_transport_caps_body_on_local_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 512];
                let _ = sock.read(&mut req_buf).await;
                let payload = "a".repeat(2048);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let transport = ReqwestTransport::with_max_body_bytes(512);
        let err = transport
            .send(HttpRequest::get(format!("http://{addr}/big")))
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::Network(_)));
    }
}
