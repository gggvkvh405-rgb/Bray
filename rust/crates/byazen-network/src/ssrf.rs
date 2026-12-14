//! Fail-closed SSRF guard for backend-initiated fetches (audit risk A2).
//!
//! The legacy `/proxy` endpoint fetched any URL with no restrictions. In the
//! Rust port **every** backend fetch (proxy, weather, suggest) must pass
//! `check_proxy_target` first. This module is syntactic and offline-safe;
//! the transport must additionally re-check the resolved IP (DNS rebinding —
//! see lib.rs note).

use byazen_core::url::normalize_nav_url;
use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkError {
    Blocked,
    InvalidUrl,
}

impl NetworkError {
    pub fn code(&self) -> &'static str {
        match self {
            NetworkError::Blocked => "NETWORK_BLOCKED",
            NetworkError::InvalidUrl => "NETWORK_INVALID_URL",
        }
    }

    pub fn safe_message(&self) -> String {
        match self {
            NetworkError::Blocked => {
                "Адрес недоступен из бэкенда (политика безопасности)".into()
            }
            NetworkError::InvalidUrl => "Некорректный адрес".into(),
        }
    }
}

impl std::fmt::Display for NetworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code(), self.safe_message())
    }
}

impl std::error::Error for NetworkError {}

/// Blocked IPv4 ranges: loopback, RFC1918, link-local (cloud metadata),
/// CGNAT, 0.0.0.0/8, multicast, broadcast, unspecified.
fn blocked_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    a.is_private()
        || a.is_loopback()
        || a.is_link_local()
        || a.is_broadcast()
        || a.is_multicast()
        || a.is_unspecified()
        || o[0] == 0 // 0.0.0.0/8 "this network"
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
}

/// Blocked IPv6 ranges: loopback, unspecified, multicast, unique-local
/// (fc00::/7), link-local (fe80::/10), deprecated site-local (fec0::/10),
/// plus IPv4-mapped/NAT64 addresses re-checked as IPv4.
fn blocked_v6(a: Ipv6Addr) -> bool {
    if a.is_loopback() || a.is_unspecified() || a.is_multicast() {
        return true;
    }
    let s = a.segments();
    // ::ffff:a.b.c.d — IPv4-mapped
    if s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0xffff {
        return blocked_v4(Ipv4Addr::new(
            (s[6] >> 8) as u8,
            s[6] as u8,
            (s[7] >> 8) as u8,
            s[7] as u8,
        ));
    }
    // 64:ff9b::/96 — NAT64
    if s[0] == 0x64 && s[1] == 0xff9b && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0 {
        return blocked_v4(Ipv4Addr::new(
            (s[6] >> 8) as u8,
            s[6] as u8,
            (s[7] >> 8) as u8,
            s[7] as u8,
        ));
    }
    if (s[0] & 0xfe00) == 0xfc00 {
        return true; // fc00::/7 unique local
    }
    if (s[0] & 0xffc0) == 0xfe80 {
        return true; // fe80::/10 link local
    }
    if (s[0] & 0xffc0) == 0xfec0 {
        return true; // fec0::/10 site local (deprecated)
    }
    false
}

/// Is this host blocked for backend fetches? Fail-closed on anything
/// ambiguous (empty, malformed-numeric, unparseable IPv6-literal).
pub fn host_is_blocked(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() {
        return true;
    }
    let bare = h
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&h);

    if let Ok(v4) = bare.parse::<Ipv4Addr>() {
        return blocked_v4(v4);
    }
    if let Ok(v6) = bare.parse::<Ipv6Addr>() {
        return blocked_v6(v6);
    }

    // Internal hostnames.
    if h == "localhost" || h.ends_with(".localhost") {
        return true;
    }
    if h == "local" || h.ends_with(".local") {
        return true;
    }
    if h == "metadata" || h.ends_with(".metadata") || h == "metadata.google.internal" {
        return true;
    }

    // Numeric obfuscations: `2130706433`, `0x7f000001`, `0177.0.0.1`,
    // `999.999.999.999` — none parse as Ipv4Addr, all look like addresses.
    if h.starts_with("0x") {
        return true;
    }
    if h.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return true;
    }

    false
}

/// Extract the host from an authority (`user:pass@host:port`, `[v6]:port`).
/// Fail-closed on empty/malformed input (unbracketed multi-colon = bad IPv6).
pub(crate) fn host_from_authority(auth: &str) -> Result<&str, NetworkError> {
    // Strip userinfo first (credentials may contain colons).
    let auth = match auth.rfind('@') {
        Some(i) => &auth[i + 1..],
        None => auth,
    };
    if auth.is_empty() {
        return Err(NetworkError::Blocked);
    }
    if let Some(inner) = auth.strip_prefix('[') {
        // Bracketed IPv6 literal.
        let end = inner.find(']').ok_or(NetworkError::Blocked)?;
        return Ok(&inner[..end]);
    }
    // Unbracketed IPv6 (`fe80::1`) is malformed here — fail closed.
    if auth.matches(':').count() > 1 {
        return Err(NetworkError::Blocked);
    }
    // Strip `:port`.
    Ok(match auth.rfind(':') {
        Some(i) => &auth[..i],
        None => auth,
    })
}

/// Validate a URL the backend is about to fetch (ТЗ §5.1, threat A2).
/// Only `http`/`https` targets; internal pages and blocked hosts are denied.
pub fn check_proxy_target(raw: &str) -> Result<(), NetworkError> {
    let norm = normalize_nav_url(raw).map_err(|_| NetworkError::InvalidUrl)?;
    let (scheme, rest) = norm
        .split_once("://")
        .ok_or(NetworkError::InvalidUrl)?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(NetworkError::Blocked); // byazen://, or anything else
    }
    // Authority = up to path/query/fragment.
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_from_authority(auth)?;
    if host_is_blocked(host) {
        return Err(NetworkError::Blocked);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_and_local_hosts() {
        for h in [
            "localhost",
            "LOCALHOST",
            "localhost.",
            "app.localhost",
            "127.0.0.1",
            "127.1.2.3",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "172.20.10.5", // inside 172.16.0.0/12 — private, not public
            "192.168.1.1",
            "169.254.169.254", // cloud metadata
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "100.64.0.1", // CGNAT
            "0.0.0.1",
            "::1",
            "[::1]",
            "fe80::1",
            "[fe80::1]",
            "fc00::1",
            "[fc00::1]",
            "::",
            "[::ffff:127.0.0.1]",
            "[64:ff9b::7f00:1]",
            "2130706433", // 127.0.0.1 as integer
            "0x7f000001",
            "0177.0.0.1",
            "999.999.999.999",
            "metadata.google.internal",
            "printer.local",
            "",
        ] {
            assert!(host_is_blocked(h), "should block {h:?}");
        }
    }

    #[test]
    fn allows_public_hosts() {
        for h in [
            "example.com",
            "api.open-meteo.com",
            "8.8.8.8",
            "1.1.1.1",
            "172.15.0.1", // just below RFC1918 172.16/12
            "172.32.0.1", // just above
            "100.128.0.1", // above CGNAT block
            "93.184.216.34",
            "[2606:4700::1111]",
            "sub.example.org",
        ] {
            assert!(!host_is_blocked(h), "should allow {h:?}");
        }
    }

    #[test]
    fn proxy_target_checks() {
        assert!(check_proxy_target("https://example.com/data.json").is_ok());
        assert!(check_proxy_target("http://example.com").is_ok());
        // loopback via userinfo trick
        assert_eq!(
            check_proxy_target("http://evil@127.0.0.1:8080/x"),
            Err(NetworkError::Blocked)
        );
        assert_eq!(
            check_proxy_target("http://169.254.169.254/latest/meta-data/"),
            Err(NetworkError::Blocked)
        );
        assert_eq!(
            check_proxy_target("http://[::1]/"),
            Err(NetworkError::Blocked)
        );
        assert_eq!(
            check_proxy_target("http://fe80::1/"),
            Err(NetworkError::Blocked)
        );
        assert_eq!(
            check_proxy_target("http://2130706433/"),
            Err(NetworkError::Blocked)
        );
        // non-http schemes
        assert_eq!(
            check_proxy_target("byazen://newtab"),
            Err(NetworkError::Blocked)
        );
        assert_eq!(
            check_proxy_target("javascript:alert(1)"),
            Err(NetworkError::InvalidUrl)
        );
        assert_eq!(
            check_proxy_target("file:///etc/passwd"),
            Err(NetworkError::InvalidUrl)
        );
        // port stripping keeps the host check honest
        assert!(check_proxy_target("http://example.com:8080/p").is_ok());
        assert_eq!(
            check_proxy_target("http://10.0.0.5:6666/"),
            Err(NetworkError::Blocked)
        );
    }

    #[test]
    fn errors_never_leak_the_url() {
        let e = check_proxy_target("http://127.0.0.1/secret-path?token=x");
        let msg = e.unwrap_err().to_string();
        assert!(!msg.contains("127.0.0.1"));
        assert!(!msg.contains("secret-path"));
        assert!(!msg.contains("token"));
    }
}
