//! NFT metadata fetching with an explicit safety boundary.
//!
//! Only `https://`, a configured IPFS gateway and bounded `data:` URIs are
//! fetched. Redirects are followed at most twice and every hop is re-checked;
//! private, loopback, link-local and cloud-metadata addresses are refused.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::Value;

pub const MAX_BYTES: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct Fetched {
    pub uri: Option<String>,
    pub state: String,
    pub payload: Option<Value>,
    pub error: Option<String>,
}

impl Fetched {
    fn error(uri: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            uri: uri.map(str::to_string),
            state: "error".to_string(),
            payload: None,
            error: Some(message.into()),
        }
    }
}

pub fn is_private_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
}

fn is_private_v4(ip: &Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_documentation()
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        || (o[0] == 169 && o[1] == 254)
        || (o[0] == 0)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
}

fn is_private_v6(ip: &Ipv6Addr) -> bool {
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (ip.segments()[0] & 0xfe00) == 0xfc00
        || (ip.segments()[0] & 0xffc0) == 0xfe80
}

/// Validate a URL and resolve it, refusing any name that lands on a private
/// address. The DNS answer is checked again after a redirect.
async fn check_url(url: &reqwest::Url) -> Result<()> {
    let host = url.host_str().ok_or_else(|| anyhow!("URL has no host"))?;
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_ip(&ip) {
            return Err(anyhow!("refusing a private address: {host}"));
        }
        return Ok(());
    }
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| anyhow!("cannot resolve {host}: {e}"))?;
    let mut any = false;
    for addr in addrs {
        any = true;
        if is_private_ip(&addr.ip()) {
            return Err(anyhow!("{host} resolves to a private address"));
        }
    }
    if !any {
        return Err(anyhow!("{host} did not resolve"));
    }
    Ok(())
}

fn gateway() -> String {
    std::env::var("IPFS_GATEWAY")
        .ok()
        .filter(|g| !g.trim().is_empty())
        .unwrap_or_else(|| "https://ipfs.io/ipfs/".to_string())
}

fn to_http(uri: &str) -> Option<String> {
    if let Some(rest) = uri.strip_prefix("ipfs://") {
        let rest = rest.strip_prefix("ipfs/").unwrap_or(rest);
        return Some(format!("{}{}", gateway(), rest));
    }
    if uri.starts_with("https://") {
        return Some(uri.to_string());
    }
    if uri.starts_with("http://") {
        // Plain HTTP is refused outside the explicit fixture allowlist.
        return None;
    }
    None
}

fn decode_data_uri(uri: &str) -> Result<Fetched> {
    let rest = uri.strip_prefix("data:").ok_or_else(|| anyhow!("not a data URI"))?;
    let (meta, body) = rest
        .split_once(',')
        .ok_or_else(|| anyhow!("data URI has no comma"))?;
    if body.len() > MAX_BYTES * 2 {
        return Ok(Fetched::error(Some(uri), "data URI is too large"));
    }
    let is_base64 = meta.ends_with(";base64");
    let mime = meta.split(';').next().unwrap_or("");
    if !mime.is_empty() && !mime.contains("json") && !mime.starts_with("text/") {
        return Ok(Fetched::error(Some(uri), format!("unsupported data URI type {mime}")));
    }
    let raw: Vec<u8> = if is_base64 {
        match base64_decode(body) {
            Some(b) => b,
            None => return Ok(Fetched::error(Some(uri), "invalid base64 in data URI")),
        }
    } else {
        match percent_decode(body) {
            Some(b) => b,
            None => return Ok(Fetched::error(Some(uri), "invalid percent-encoding in data URI")),
        }
    };
    if raw.len() > MAX_BYTES {
        return Ok(Fetched::error(Some(uri), "data URI payload is too large"));
    }
    match serde_json::from_slice::<Value>(&raw) {
        Ok(v) => Ok(Fetched { uri: Some(uri.to_string()), state: "ok".into(), payload: Some(v), error: None }),
        Err(e) => Ok(Fetched::error(Some(uri), format!("metadata is not JSON: {e}"))),
    }
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = TABLE.iter().position(|t| *t == c)? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

fn percent_decode(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)? as u8;
            let lo = (bytes[i + 2] as char).to_digit(16)? as u8;
            out.push(hi << 4 | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

/// Fetch metadata for a token URI. Failures are returned as a state with a
/// reason; the caller caches them so a broken URI is not retried in a loop.
pub async fn fetch(uri: &str, client: &reqwest::Client) -> Fetched {
    if uri.len() > 4096 {
        return Fetched::error(Some(uri), "URI is too long");
    }
    if uri.starts_with("data:") {
        return match decode_data_uri(uri) {
            Ok(f) => f,
            Err(e) => Fetched::error(Some(uri), e.to_string()),
        };
    }
    let Some(target) = to_http(uri) else {
        return Fetched::error(
            Some(uri),
            "only https, ipfs and data URIs are fetched; other schemes are refused",
        );
    };

    let mut current = match reqwest::Url::parse(&target) {
        Ok(u) => u,
        Err(e) => return Fetched::error(Some(uri), format!("invalid URL: {e}")),
    };
    if current.scheme() != "https" {
        return Fetched::error(Some(uri), "only https is fetched");
    }

    for _ in 0..3 {
        if let Err(e) = check_url(&current).await {
            return Fetched::error(Some(uri), e.to_string());
        }
        let res = client
            .get(current.clone())
            .timeout(TIMEOUT)
            .header("accept", "application/json")
            .send()
            .await;
        let res = match res {
            Ok(r) => r,
            Err(e) => return Fetched::error(Some(uri), format!("request failed: {e}")),
        };

        if res.status().is_redirection() {
            if let Some(location) = res.headers().get("location").and_then(|l| l.to_str().ok()) {
                match current.join(location) {
                    Ok(next) if next.scheme() == "https" => {
                        current = next;
                        continue;
                    }
                    _ => return Fetched::error(Some(uri), "redirect to a non-https URL is refused"),
                }
            }
            return Fetched::error(Some(uri), "redirect without a usable location");
        }
        if !res.status().is_success() {
            return Fetched::error(Some(uri), format!("HTTP {}", res.status()));
        }
        let body = match res.bytes().await {
            Ok(b) => b,
            Err(e) => return Fetched::error(Some(uri), format!("reading the body: {e}")),
        };
        if body.len() > MAX_BYTES {
            return Fetched::error(Some(uri), "metadata response is too large");
        }
        return match serde_json::from_slice::<Value>(&body) {
            Ok(v) => Fetched {
                uri: Some(uri.to_string()),
                state: "ok".into(),
                payload: Some(v),
                error: None,
            },
            Err(e) => Fetched::error(Some(uri), format!("metadata is not JSON: {e}")),
        };
    }
    Fetched::error(Some(uri), "too many redirects")
}

pub fn metadata_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("evm-explorer-metadata/0.1")
        .build()?)
}

/// Fixture allowlist for the isolated test stack: a plain HTTP URL is only
/// fetched when the host is explicitly allowed (the fixture metadata server).
pub fn fixture_allowed(uri: &str) -> bool {
    std::env::var("METADATA_HTTP_ALLOWED_HOSTS")
        .ok()
        .map(|list| {
            list.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .any(|host| uri.contains(host))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_are_refused() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
        ] {
            let parsed: IpAddr = ip.parse().unwrap();
            assert!(is_private_ip(&parsed), "{ip} must be refused");
        }
        for ip in ["1.1.1.1", "8.8.8.8", "2606:4700::1111"] {
            let parsed: IpAddr = ip.parse().unwrap();
            assert!(!is_private_ip(&parsed), "{ip} must be allowed");
        }
    }

    #[test]
    fn data_uri_json_is_decoded_without_execution() {
        let uri = "data:application/json;base64,eyJuYW1lIjoiVG9rZW4gIzEifQ==";
        let fetched = futures::executor::block_on(fetch(uri, &metadata_client().unwrap()));
        assert_eq!(fetched.state, "ok");
        assert_eq!(fetched.payload.unwrap()["name"], "Token #1");
    }

    #[test]
    fn javascript_and_http_uris_are_refused() {
        let client = metadata_client().unwrap();
        let js = futures::executor::block_on(fetch("javascript:alert(1)", &client));
        assert_eq!(js.state, "error");
        let http = futures::executor::block_on(fetch("http://example.com/meta.json", &client));
        assert_eq!(http.state, "error");
    }

    #[test]
    fn base64_and_percent_decoding_are_bounded() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(percent_decode("hello%20world").unwrap(), b"hello world");
        assert!(base64_decode("!!!!").is_none());
    }
}
