//! Browser engine adapter boundary (ТЗ §0.1, §3.4).
//!
//! `BrowserEngine` is the capability-typed trait the real CEF adapter will
//! implement. `FakeEngine` is a deterministic, dependency-free stand-in used by
//! core/integration tests so the engine-agnostic logic can be validated without
//! any browser binary.
//!
//! Every capability is either `Implemented` or `Unsupported` and is reflected in
//! the UI/docs. A `Unsupported` capability must FAIL CLOSED — never silently
//! return success (ТЗ §3.4).

use crate::error::ByazenError;
use crate::ids::{ProfileId, TabId};
use crate::profile::ProfileKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Implemented,
    Unsupported,
}

/// Declared engine capabilities — must reflect reality.
#[derive(Debug, Clone)]
pub struct Capabilities {
    pub ephemeral_contexts: Capability,
    pub downloads: Capability,
    pub permissions: Capability,
    pub extensions: Capability,
    pub print: Capability,
    pub find_in_page: Capability,
    pub zoom: Capability,
    pub devtools: Capability,
    pub screenshot: Capability,
}

pub trait BrowserEngine {
    fn name(&self) -> &'static str;
    fn capabilities(&self) -> &Capabilities;

    /// Open a new web content in the given profile; returns an engine handle id.
    fn open_tab(&self, profile: ProfileId, url: &str) -> Result<TabId, ByazenError>;
    fn close_tab(&self, tab: TabId) -> Result<(), ByazenError>;
    fn navigate(&self, tab: TabId, url: &str) -> Result<(), ByazenError>;

    /// Create an isolated profile context (normal or ephemeral/private).
    fn create_profile(&self, kind: ProfileKind) -> Result<ProfileId, ByazenError>;

    /// Fail-closed capability gate used by higher layers.
    fn require_cap(&self, c: Capability, name: &'static str) -> Result<(), ByazenError> {
        match c {
            Capability::Implemented => Ok(()),
            Capability::Unsupported => Err(ByazenError::CapabilityUnsupported(name)),
        }
    }
}

/// Deterministic, dependency-free engine used by core/integration tests.
pub struct FakeEngine {
    caps: Capabilities,
}

impl FakeEngine {
    pub fn new() -> Self {
        FakeEngine {
            caps: Capabilities {
                ephemeral_contexts: Capability::Implemented,
                downloads: Capability::Implemented,
                permissions: Capability::Implemented,
                // CEF MV3 Service Workers may be partial — mirrors ADR 0001 caveat.
                extensions: Capability::Unsupported,
                print: Capability::Implemented,
                find_in_page: Capability::Implemented,
                zoom: Capability::Implemented,
                devtools: Capability::Implemented,
                screenshot: Capability::Implemented,
            },
        }
    }
}

impl Default for FakeEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserEngine for FakeEngine {
    fn name(&self) -> &'static str {
        "fake"
    }
    fn capabilities(&self) -> &Capabilities {
        &self.caps
    }
    fn open_tab(&self, _profile: ProfileId, _url: &str) -> Result<TabId, ByazenError> {
        Ok(TabId::new(1))
    }
    fn close_tab(&self, _tab: TabId) -> Result<(), ByazenError> {
        Ok(())
    }
    fn navigate(&self, _tab: TabId, _url: &str) -> Result<(), ByazenError> {
        Ok(())
    }
    fn create_profile(&self, _kind: ProfileKind) -> Result<ProfileId, ByazenError> {
        Ok(ProfileId::new(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_capability_fails_closed() {
        let e = FakeEngine::new();
        assert!(matches!(
            e.require_cap(e.capabilities().extensions, "extensions"),
            Err(ByazenError::CapabilityUnsupported("extensions"))
        ));
        assert!(e
            .require_cap(e.capabilities().downloads, "downloads")
            .is_ok());
    }

    #[test]
    fn fake_engine_basics() {
        let e = FakeEngine::new();
        assert_eq!(e.name(), "fake");
        let p = e.create_profile(ProfileKind::Ephemeral).unwrap();
        let t = e.open_tab(p, "https://x.com").unwrap();
        assert!(e.navigate(t, "https://y.com").is_ok());
        assert!(e.close_tab(t).is_ok());
    }
}
