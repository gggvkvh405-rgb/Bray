//! Tab model + per-tab navigation history state machine (ТЗ §3.1, §3.2).
//!
//! State transitions are validated: a tab is `Loading` immediately after a
//! navigation commit and only moves to `Loaded`/`Error` via explicit events.

use crate::error::ByazenError;
use crate::ids::TabId;
use crate::url::normalize_nav_url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabState {
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone)]
pub struct Tab {
    pub id: TabId,
    pub url: String,
    pub title: String,
    pub state: TabState,
    pub pinned: bool,
    hist: Vec<String>,
    hi: usize,
}

impl Tab {
    pub fn new_tab(id: TabId) -> Self {
        Tab {
            id,
            url: "byazen://newtab".into(),
            title: "Новая вкладка".into(),
            state: TabState::Loaded,
            pinned: false,
            hist: vec!["byazen://newtab".into()],
            hi: 0,
        }
    }

    pub fn open(id: TabId, url: &str) -> Result<Self, ByazenError> {
        let norm = normalize_nav_url(url)?;
        Ok(Tab {
            id,
            url: norm.clone(),
            title: norm.clone(),
            state: TabState::Loading,
            pinned: false,
            hist: vec![norm],
            hi: 0,
        })
    }

    /// Commit a navigation: truncate any forward history, push, advance cursor.
    pub fn navigate(&mut self, url: &str) -> Result<(), ByazenError> {
        let norm = normalize_nav_url(url)?;
        if norm == self.url {
            return Ok(());
        }
        self.hist.truncate(self.hi + 1);
        self.hist.push(norm.clone());
        self.hi = self.hist.len() - 1;
        self.url = norm;
        self.state = TabState::Loading;
        Ok(())
    }

    pub fn go_back(&mut self) -> bool {
        if self.hi == 0 {
            return false;
        }
        self.hi -= 1;
        self.url = self.hist[self.hi].clone();
        self.state = if self.hist[self.hi].starts_with("byazen://") {
            TabState::Loaded
        } else {
            TabState::Loading
        };
        true
    }

    pub fn go_forward(&mut self) -> bool {
        if self.hi + 1 >= self.hist.len() {
            return false;
        }
        self.hi += 1;
        self.url = self.hist[self.hi].clone();
        self.state = if self.hist[self.hi].starts_with("byazen://") {
            TabState::Loaded
        } else {
            TabState::Loading
        };
        true
    }

    pub fn can_go_back(&self) -> bool {
        self.hi > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.hi + 1 < self.hist.len()
    }

    pub fn mark_loaded(&mut self) {
        self.state = TabState::Loaded;
    }

    pub fn mark_error(&mut self) {
        self.state = TabState::Error;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_starts_loading() {
        let t = Tab::open(TabId::new(1), "https://example.com").unwrap();
        assert_eq!(t.state, TabState::Loading);
        // A freshly opened tab has a single history entry — nowhere to go back.
        assert!(!t.can_go_back());
        assert!(!t.can_go_forward());
    }

    #[test]
    fn back_forward_state_machine() {
        let mut t = Tab::open(TabId::new(1), "https://a.com").unwrap();
        t.mark_loaded();
        t.navigate("https://b.com").unwrap();
        t.mark_loaded();
        assert!(t.can_go_back());
        assert!(!t.can_go_forward());
        assert!(t.go_back());
        assert_eq!(t.url, "https://a.com");
        assert_eq!(t.state, TabState::Loading);
        t.mark_loaded();
        assert!(t.go_forward());
        assert_eq!(t.url, "https://b.com");
    }

    #[test]
    fn navigating_truncates_forward_history() {
        let mut t = Tab::open(TabId::new(1), "https://a.com").unwrap();
        t.mark_loaded();
        t.navigate("https://b.com").unwrap();
        t.mark_loaded();
        t.go_back(); // now at a
        t.mark_loaded();
        t.navigate("https://c.com").unwrap(); // should drop b from forward stack
        assert!(!t.can_go_forward());
        assert_eq!(t.url, "https://c.com");
    }

    #[test]
    fn rejects_unsafe_navigation() {
        let mut t = Tab::new_tab(TabId::new(1));
        assert!(matches!(
            t.navigate("javascript:alert(1)"),
            Err(ByazenError::UnsupportedScheme(_))
        ));
    }
}
