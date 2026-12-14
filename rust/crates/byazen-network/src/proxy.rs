//! Proxy configuration (ТЗ §5.1: proxy is a privacy/security setting —
//! validated, explicit, and redacted in logs).

use crate::ssrf::NetworkError;
use byazen_core::url::redact_url_for_log;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyMode {
    /// Direct connections (default — privacy-first).
    Off,
    /// Use OS/system proxy settings.
    System,
    /// Explicit custom proxy URL (validated).
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyConfig {
    mode: ProxyMode,
    custom_url: Option<String>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        ProxyConfig {
            mode: ProxyMode::Off,
            custom_url: None,
        }
    }
}

impl ProxyConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mode(&self) -> ProxyMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: ProxyMode) -> Result<(), NetworkError> {
        // Custom without a validated URL must not activate (fail closed).
        if mode == ProxyMode::Custom && self.custom_url.is_none() {
            return Err(NetworkError::InvalidUrl);
        }
        self.mode = mode;
        Ok(())
    }

    /// Validate and store a custom proxy URL. Only `http`/`https` proxies;
    /// userinfo (credentials) is allowed here but redacted in logs.
    pub fn set_custom_url(&mut self, url: &str) -> Result<(), NetworkError> {
        let raw = url.trim();
        if raw.is_empty() || raw.len() > 2048 {
            return Err(NetworkError::InvalidUrl);
        }
        if raw.contains('\n') || raw.contains('\r') {
            return Err(NetworkError::InvalidUrl);
        }
        let rest = match raw.split_once("://") {
            Some((s, r)) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => r,
            _ => return Err(NetworkError::InvalidUrl),
        };
        let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
        // The proxy itself must not be a blocked target (no proxying "to"
        // localhost/metadata). Malformed authority → error (fail closed).
        let host = crate::ssrf::host_from_authority(auth)?;
        if crate::ssrf::host_is_blocked(host) {
            return Err(NetworkError::Blocked);
        }
        self.custom_url = Some(raw.to_string());
        Ok(())
    }

    /// Is proxying active? `Custom` without a URL is never active.
    pub fn is_enabled(&self) -> bool {
        match self.mode {
            ProxyMode::Off => false,
            ProxyMode::System => true,
            ProxyMode::Custom => self.custom_url.is_some(),
        }
    }

    /// The custom URL if mode is Custom and a URL is set.
    pub fn custom_url(&self) -> Option<&str> {
        if self.mode == ProxyMode::Custom {
            self.custom_url.as_deref()
        } else {
            None
        }
    }

    /// Log-safe representation (ТЗ §5: credentials redacted).
    pub fn log_line(&self) -> String {
        match self.mode {
            ProxyMode::Off => "proxy=off".into(),
            ProxyMode::System => "proxy=system".into(),
            ProxyMode::Custom => match &self.custom_url {
                Some(u) => format!("proxy=custom {}", redact_proxy_url(u)),
                None => "proxy=custom <unset>".into(),
            },
        }
    }
}

/// Redact proxy URL for logs: hide userinfo credentials AND secret query
/// params (`redact_url_for_log` only handles the latter).
fn redact_proxy_url(u: &str) -> String {
    let r = redact_url_for_log(u);
    if let Some(idx) = r.find("://") {
        let after = &r[idx + 3..];
        if let Some(at) = after.find('@') {
            return format!("{}://***@{}", &r[..idx], &after[at + 1..]);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_off() {
        let p = ProxyConfig::new();
        assert!(!p.is_enabled());
        assert_eq!(p.mode(), ProxyMode::Off);
    }

    #[test]
    fn custom_requires_url() {
        let mut p = ProxyConfig::new();
        assert!(matches!(
            p.set_mode(ProxyMode::Custom),
            Err(NetworkError::InvalidUrl)
        ));
        assert!(!p.is_enabled()); // still off — fail closed
        p.set_custom_url("http://proxy.example.com:3128").unwrap();
        p.set_mode(ProxyMode::Custom).unwrap();
        assert!(p.is_enabled());
        assert_eq!(p.custom_url(), Some("http://proxy.example.com:3128"));
    }

    #[test]
    fn custom_url_validated() {
        let mut p = ProxyConfig::new();
        assert!(p.set_custom_url("ftp://x").is_err());
        assert!(p.set_custom_url("javascript:alert(1)").is_err());
        assert!(p.set_custom_url("").is_err());
        assert!(p.set_custom_url("http://").is_err());
        assert!(p.set_custom_url("http://127.0.0.1:8080").is_err());
        assert!(p.set_custom_url("http://[::1]:8080").is_err());
        assert!(p.set_custom_url("http://proxy.local").is_err());
        assert!(p.set_custom_url("http://a\nb").is_err());
        // creds are allowed for proxies
        assert!(p.set_custom_url("http://user:pass@proxy.example.com:3128").is_ok());
    }

    #[test]
    fn switching_back_to_off_disables() {
        let mut p = ProxyConfig::new();
        p.set_custom_url("http://proxy.example.com:3128").unwrap();
        p.set_mode(ProxyMode::Custom).unwrap();
        p.set_mode(ProxyMode::Off).unwrap();
        assert!(!p.is_enabled());
        assert!(p.custom_url().is_none()); // not exposed while off
    }

    #[test]
    fn log_line_redacts_credentials() {
        let mut p = ProxyConfig::new();
        p.set_custom_url("http://user:secret@proxy.example.com:3128")
            .unwrap();
        p.set_mode(ProxyMode::Custom).unwrap();
        let line = p.log_line();
        assert!(!line.contains("secret"));
        assert!(line.contains("proxy.example.com"));
    }
}
