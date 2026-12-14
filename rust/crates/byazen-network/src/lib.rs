//! Network policy layer (ТЗ §5.1; closes audit risks A2 — open `/proxy`
//! SSRF — and A5 — missing timeouts).
//!
//! - `ssrf`: fail-closed target validation for any URL the **backend** fetches
//!   (proxy, weather, suggest). Blocks loopback, RFC1918, link-local/cloud
//!   metadata, multicast, unspecified/broadcast, IPv6 local ranges, numeric
//!   host obfuscations (`2130706433`), and internal hostnames.
//! - `proxy`: validated proxy configuration (off/system/custom).
//! - timeout/limit defaults so no backend request can hang forever (A5).
//!
//! **DNS rebinding**: hostname checks here are syntactic. The transport must
//! re-check the *resolved* IP before connecting (design note for Этап 3 —
//! cannot be executed offline).

pub mod proxy;
pub mod ssrf;

pub use proxy::{ProxyConfig, ProxyMode};
pub use ssrf::{check_proxy_target, host_is_blocked, NetworkError};

/// Default connect timeout for backend fetches (A5: never hang).
pub const CONNECT_TIMEOUT_MS: u64 = 10_000;
/// Default read/idle timeout.
pub const READ_TIMEOUT_MS: u64 = 30_000;
/// Hard cap on redirects followed by backend fetches.
pub const MAX_REDIRECTS: u8 = 5;
/// Hard cap on response body size for backend fetches.
pub const MAX_RESPONSE_BYTES: u64 = 5 * 1024 * 1024;
