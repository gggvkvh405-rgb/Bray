//! History store with normalisation, dedup, and a cap (mirrors the current 300-cap
//! but adds URL normalisation so `http://x` and `https://x` collapse).

use crate::url::{canonical_key, normalize_nav_url};

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub time: u64,
}

#[derive(Debug)]
pub struct HistoryStore {
    entries: Vec<HistoryEntry>,
    cap: usize,
}

impl Default for HistoryStore {
    /// Same default as the current product: 300 entries.
    fn default() -> Self {
        Self::new(300)
    }
}

impl HistoryStore {
    pub fn new(cap: usize) -> Self {
        HistoryStore {
            entries: Vec::new(),
            cap: cap.max(1),
        }
    }

    /// Add a visit. Internal `byazen://` pages are never recorded. Invalid/
    /// unsupported URLs are dropped. Dedup keeps the newest occurrence.
    pub fn add(&mut self, url: &str, title: &str, time: u64) {
        if url.starts_with("byazen://") {
            return;
        }
        let norm = match normalize_nav_url(url) {
            Ok(u) => u,
            Err(_) => return,
        };
        let key = canonical_key(&norm);
        self.entries.retain(|e| canonical_key(&e.url) != key);
        self.entries.insert(
            0,
            HistoryEntry {
                url: norm,
                title: title.to_string(),
                time,
            },
        );
        if self.entries.len() > self.cap {
            self.entries.truncate(self.cap);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    /// Recent entries unique by URL (for the start page "recent" list).
    pub fn recent_unique(&self, n: usize) -> Vec<&HistoryEntry> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for e in &self.entries {
            if seen.insert(e.url.clone()) {
                out.push(e);
                if out.len() >= n {
                    break;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_pages_not_recorded() {
        let mut h = HistoryStore::new(300);
        h.add("byazen://newtab", "New", 1);
        h.add("byazen://search?q=x", "Search", 2);
        assert_eq!(h.len(), 0);
    }

    #[test]
    fn dedup_collapses_variants() {
        let mut h = HistoryStore::new(300);
        h.add("https://Example.com", "A", 1);
        h.add("http://example.com/", "B", 2);
        assert_eq!(h.len(), 1);
        assert_eq!(h.entries()[0].title, "B");
    }

    #[test]
    fn cap_is_enforced() {
        let mut h = HistoryStore::new(3);
        for i in 0..10 {
            h.add(&format!("https://s{i}.example.com"), "t", i);
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.entries()[0].url, "https://s9.example.com");
    }

    #[test]
    fn recent_unique_dedups_across_history() {
        let mut h = HistoryStore::new(300);
        h.add("https://x.com", "1", 1);
        h.add("https://y.com", "2", 2);
        h.add("https://x.com", "3", 3);
        let r = h.recent_unique(10);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].url, "https://x.com");
        assert_eq!(r[1].url, "https://y.com");
    }
}
