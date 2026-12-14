//! Validated application settings (ТЗ §2.2 search engines, §3 UI accent,
//! §5.1 proxy flag). Invalid input is rejected — never silently clamped.

use crate::StorageError;
use byazen_core::search::SearchEngine;

/// Default accent (matches the current product's UI accent).
pub const DEFAULT_ACCENT: &str = "#7b61ff";

/// Application settings with validated setters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    search_engine: SearchEngine,
    accent: String,
    proxy_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            search_engine: SearchEngine::DuckDuckGo,
            accent: DEFAULT_ACCENT.to_string(),
            proxy_enabled: false, // privacy default: proxy off until enabled
        }
    }
}

impl Settings {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn search_engine(&self) -> SearchEngine {
        self.search_engine
    }

    /// Set search engine by key; unknown keys are rejected (ТЗ §2.2).
    pub fn set_search_engine(&mut self, key: &str) -> Result<(), StorageError> {
        self.search_engine = SearchEngine::from_key(key)
            .ok_or(StorageError::InvalidValue { field: "search_engine" })?;
        Ok(())
    }

    pub fn accent(&self) -> &str {
        &self.accent
    }

    /// Accent must be `#RGB` or `#RRGGBB` hex (ТЗ UI-настройки).
    pub fn set_accent(&mut self, color: &str) -> Result<(), StorageError> {
        let c = color.trim();
        let hex = c.strip_prefix('#').unwrap_or("");
        let valid_len = hex.len() == 3 || hex.len() == 6;
        if !valid_len || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(StorageError::InvalidValue { field: "accent" });
        }
        self.accent = format!("#{}", hex.to_ascii_uppercase());
        Ok(())
    }

    pub fn proxy_enabled(&self) -> bool {
        self.proxy_enabled
    }

    pub fn set_proxy_enabled(&mut self, on: bool) {
        self.proxy_enabled = on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let s = Settings::new();
        assert_eq!(s.search_engine(), SearchEngine::DuckDuckGo);
        assert!(!s.proxy_enabled()); // proxy off by default
        assert!(s.accent().starts_with('#'));
    }

    #[test]
    fn engine_key_validated() {
        let mut s = Settings::new();
        assert!(s.set_search_engine("yandex").is_ok());
        assert_eq!(s.search_engine(), SearchEngine::Yandex);
        assert!(matches!(
            s.set_search_engine("evil-engine"),
            Err(StorageError::InvalidValue { field: "search_engine" })
        ));
        // rejected value must not be applied
        assert_eq!(s.search_engine(), SearchEngine::Yandex);
    }

    #[test]
    fn accent_validated() {
        let mut s = Settings::new();
        assert!(s.set_accent("#a1b2c3").is_ok());
        assert_eq!(s.accent(), "#A1B2C3");
        assert!(s.set_accent("#f0a").is_ok());
        assert_eq!(s.accent(), "#F0A");
        assert!(s.set_accent("red").is_err());
        assert!(s.set_accent("#12345").is_err());
        assert!(s.set_accent("#gggggg").is_err());
        assert!(s.set_accent("").is_err());
    }

    #[test]
    fn proxy_flag_is_plain_bool() {
        let mut s = Settings::new();
        s.set_proxy_enabled(true);
        assert!(s.proxy_enabled());
    }
}
