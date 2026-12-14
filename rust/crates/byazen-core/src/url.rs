//! URL normalisation, scheme validation, and log redaction (ТЗ §5.1).
//! Pure, dependency-free, fully unit-tested.

use crate::error::ByazenError;

pub const MAX_URL_LEN: usize = 8192;

/// Schemes permitted for navigation (ТЗ §2.1 external links / §5.1).
pub fn is_allowed_scheme(scheme: &str) -> bool {
    matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "byazen")
}

fn split_scheme(raw: &str) -> Option<(&str, &str)> {
    let idx = raw.find("://")?;
    let scheme = &raw[..idx];
    let rest = &raw[idx + 3..];
    if scheme.is_empty() {
        return None;
    }
    Some((scheme, rest))
}

fn looks_like_host(raw: &str) -> bool {
    if raw.is_empty()
        || raw.contains("://")
        || raw.contains(' ')
        || raw.contains('\n')
        || raw.contains('/')
    {
        return false;
    }
    raw == "localhost" || raw.starts_with("localhost:") || raw.contains('.')
}

fn strip_userinfo(raw: &str) -> String {
    let (scheme, rest) = match split_scheme(raw) {
        Some(x) => x,
        None => return raw.to_string(),
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let clean = match authority.find('@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    format!("{}://{}{}", scheme, clean, path)
}

/// Normalise a navigation URL:
/// - reject over-length and CRLF/control injection
/// - reject unsupported schemes (e.g. `javascript:`, `file:`, `ftp:`)
/// - strip userinfo (credentials) — must never reach logs/navigation
/// - upgrade bare hosts to `https://`
/// - pass through internal `byazen://` scheme
pub fn normalize_nav_url(raw: &str) -> Result<String, ByazenError> {
    if raw.len() > MAX_URL_LEN {
        return Err(ByazenError::UrlTooLong(raw.len()));
    }
    if raw.chars().any(|c| c == '\n' || c == '\r') {
        return Err(ByazenError::InvalidUrl("CRLF in URL".into()));
    }
    if let Some(rest) = raw.strip_prefix("byazen://") {
        if rest.is_empty() {
            return Err(ByazenError::InvalidUrl("empty byazen url".into()));
        }
        return Ok(raw.to_string());
    }
    if let Some((scheme, rest)) = split_scheme(raw) {
        if !is_allowed_scheme(scheme) {
            return Err(ByazenError::UnsupportedScheme(scheme.to_string()));
        }
        let at = rest.find('@');
        let slash = rest.find('/');
        let has_userinfo = match (at, slash) {
            (Some(a), Some(s)) => a < s,
            (Some(_), None) => true,
            _ => false,
        };
        if has_userinfo {
            return Ok(strip_userinfo(raw));
        }
        return Ok(raw.to_string());
    }
    // Scheme WITHOUT `//` (e.g. `javascript:alert(1)`, `data:…`, `mailto:…`).
    // A trailing all-digit tail (`localhost:3000`) is a host:port, not a scheme.
    if let Some(idx) = raw.find(':') {
        let (head, tail) = (&raw[..idx], &raw[idx + 1..]);
        let scheme_like = head.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && head
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
        if scheme_like && !tail.is_empty() && !tail.chars().all(|c| c.is_ascii_digit()) {
            if !is_allowed_scheme(head) {
                return Err(ByazenError::UnsupportedScheme(head.to_string()));
            }
            // Allowed scheme without `//` — pass through unchanged.
            return Ok(raw.to_string());
        }
    }
    if looks_like_host(raw) {
        return Ok(format!("https://{}", raw));
    }
    Err(ByazenError::InvalidUrl(raw.to_string()))
}

/// Canonical dedup key for history/bookmarks: lowercases scheme+host, treats
/// `http` ≡ `https`, strips a root trailing slash. Used ONLY for dedup — never
/// for navigation, which must keep the exact URL the user asked for.
pub fn canonical_key(url: &str) -> String {
    let (scheme, rest) = match url.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => return url.to_ascii_lowercase(),
    };
    let (auth, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    // Strip leftover userinfo (defence in depth; normalisation already rejects it).
    let auth = match auth.rfind('@') {
        Some(i) => &auth[i + 1..],
        None => auth,
    };
    let scheme = if scheme == "http" || scheme == "https" {
        "web".to_string()
    } else {
        scheme
    };
    let path = if path == "/" { "" } else { path };
    format!("{scheme}://{}{path}", auth.to_ascii_lowercase())
}

/// Redact secret query parameters before logging (ТЗ §5: never log secrets).
pub fn redact_url_for_log(raw: &str) -> String {
    const SECRET_KEYS: &[&str] = &[
        "token",
        "secret",
        "password",
        "api_key",
        "apikey",
        "access_token",
        "auth",
        "sig",
        "signature",
    ];
    if !raw.starts_with("http://") && !raw.starts_with("https://") {
        return raw.to_string();
    }
    let (base, query) = match raw.split_once('?') {
        Some((b, q)) => (b, q),
        None => return raw.to_string(),
    };
    let mut out = String::with_capacity(base.len() + 1);
    out.push_str(base);
    let mut parts: Vec<String> = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if SECRET_KEYS.contains(&k.to_ascii_lowercase().as_str()) {
            parts.push(format!("{k}=***REDACTED***"));
        } else {
            parts.push(format!("{k}={v}"));
        }
    }
    if !parts.is_empty() {
        out.push('?');
        out.push_str(&parts.join("&"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_credentials() {
        assert_eq!(
            normalize_nav_url("http://user:pass@example.com/path").unwrap(),
            "http://example.com/path"
        );
        assert_eq!(
            normalize_nav_url("https://a:b@sub.example.com/").unwrap(),
            "https://sub.example.com/"
        );
    }

    #[test]
    fn bare_host_upgrades_to_https() {
        assert_eq!(normalize_nav_url("example.com").unwrap(), "https://example.com");
        assert_eq!(
            normalize_nav_url("localhost:3000").unwrap(),
            "https://localhost:3000"
        );
    }

    #[test]
    fn internal_scheme_passthrough() {
        assert_eq!(normalize_nav_url("byazen://newtab").unwrap(), "byazen://newtab");
        assert!(normalize_nav_url("byazen://").is_err());
    }

    #[test]
    fn rejects_unsafe_schemes() {
        assert!(matches!(
            normalize_nav_url("javascript:alert(1)"),
            Err(ByazenError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            normalize_nav_url("file:///etc/passwd"),
            Err(ByazenError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            normalize_nav_url("ftp://example.com"),
            Err(ByazenError::UnsupportedScheme(_))
        ));
    }

    #[test]
    fn rejects_crlf_and_overlength() {
        assert!(normalize_nav_url("https://example.com/a\nb").is_err());
        let long = "https://example.com/".to_string() + &"a".repeat(MAX_URL_LEN);
        assert!(matches!(
            normalize_nav_url(&long),
            Err(ByazenError::UrlTooLong(_))
        ));
    }

    #[test]
    fn redacts_secrets() {
        let u = "https://api.example.com/login?user=bob&token=abc123&scope=read";
        let r = redact_url_for_log(u);
        assert!(r.contains("token=***REDACTED***"));
        assert!(!r.contains("abc123"));
        assert!(r.contains("scope=read"));
    }

    #[test]
    fn redact_keeps_non_http_untouched() {
        assert_eq!(redact_url_for_log("byazen://newtab"), "byazen://newtab");
    }

    #[test]
    fn canonical_key_collapses_scheme_case_and_slash() {
        assert_eq!(
            canonical_key("https://Example.com"),
            canonical_key("http://example.com/")
        );
        assert_eq!(canonical_key("HTTP://A.com/x"), canonical_key("https://a.com/x"));
        assert_ne!(
            canonical_key("https://a.com/x"),
            canonical_key("https://a.com/y")
        );
        assert_ne!(
            canonical_key("byazen://newtab"),
            canonical_key("https://newtab")
        );
    }
}
