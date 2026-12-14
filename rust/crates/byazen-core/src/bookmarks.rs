//! Bookmarks store (ТЗ §2.3) — minimal for the prototype; folders/labels/notes are
//! a later roadmap item but the dedup rule is already enforced.

use crate::error::ByazenError;
use crate::ids::BookmarkId;
use crate::url::{canonical_key, normalize_nav_url};

#[derive(Debug, Clone)]
pub struct Bookmark {
    pub id: BookmarkId,
    pub url: String,
    pub title: String,
    pub time: u64,
}

#[derive(Debug)]
pub struct BookmarkStore {
    items: Vec<Bookmark>,
    next_id: u64,
}

impl Default for BookmarkStore {
    fn default() -> Self {
        BookmarkStore {
            items: Vec::new(),
            next_id: 1,
        }
    }
}

impl BookmarkStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a bookmark, normalising the URL. Idempotent: an existing URL (same
    /// canonical key — `http`≡`https`, case/slash variants) returns its current
    /// id instead of duplicating (ТЗ §2.3 dedup rule).
    pub fn add(&mut self, url: &str, title: &str, time: u64) -> Result<BookmarkId, ByazenError> {
        let norm = normalize_nav_url(url)?;
        let key = canonical_key(&norm);
        if let Some(b) = self.items.iter().find(|b| canonical_key(&b.url) == key) {
            return Ok(b.id);
        }
        let id = BookmarkId::new(self.next_id);
        self.next_id += 1;
        self.items.push(Bookmark {
            id,
            url: norm,
            title: title.to_string(),
            time,
        });
        Ok(id)
    }

    pub fn remove(&mut self, url: &str) -> bool {
        let key = canonical_key(url);
        let before = self.items.len();
        self.items.retain(|b| canonical_key(&b.url) != key);
        self.items.len() != before
    }

    pub fn contains(&self, url: &str) -> bool {
        let key = canonical_key(url);
        self.items.iter().any(|b| canonical_key(&b.url) == key)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_and_find() {
        let mut s = BookmarkStore::new();
        let id = s.add("https://example.com", "Example", 1).unwrap();
        assert!(s.contains("https://example.com"));
        assert_eq!(s.len(), 1);
        // idempotent
        let id2 = s.add("http://example.com/", "Ex", 2).unwrap();
        assert_eq!(id, id2);
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn remove_works() {
        let mut s = BookmarkStore::new();
        s.add("https://a.com", "A", 1).unwrap();
        assert!(s.remove("https://a.com"));
        assert!(!s.remove("https://a.com"));
        assert_eq!(s.len(), 0);
    }

    #[test]
    fn rejects_unsafe_url() {
        assert!(matches!(
            BookmarkStore::new().add("javascript:alert(1)", "x", 1),
            Err(ByazenError::UnsupportedScheme(_))
        ));
    }

    #[test]
    fn ids_stay_unique_after_remove() {
        let mut s = BookmarkStore::new();
        let a = s.add("https://a.com", "A", 1).unwrap();
        let b = s.add("https://b.com", "B", 2).unwrap();
        assert!(s.remove("https://a.com"));
        let c = s.add("https://c.com", "C", 3).unwrap();
        assert_ne!(a, c);
        assert_ne!(b, c);
        assert_eq!(s.len(), 2);
    }
}
