//! Collections («Коллекции/Мастерская проектов») — full-scope block built
//! from scratch: named groups of URLs with normalisation + canonical dedup.

use crate::{normalise_name, StorageError};
use byazen_core::ids::CollectionId;
use byazen_core::url::{canonical_key, normalize_nav_url};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: CollectionId,
    pub name: String,
    pub urls: Vec<String>,
    pub created_at: u64,
}

#[derive(Debug)]
pub struct CollectionStore {
    items: BTreeMap<CollectionId, Collection>,
    next_id: u64,
}

impl Default for CollectionStore {
    fn default() -> Self {
        Self::new()
    }
}

impl CollectionStore {
    pub fn new() -> Self {
        CollectionStore {
            items: BTreeMap::new(),
            next_id: 1,
        }
    }

    pub fn create(&mut self, name: &str, now: u64) -> Result<CollectionId, StorageError> {
        let name = normalise_name(name)?;
        let id = CollectionId::new(self.next_id);
        self.next_id += 1;
        self.items.insert(
            id,
            Collection {
                id,
                name,
                urls: Vec::new(),
                created_at: now,
            },
        );
        Ok(id)
    }

    pub fn rename(&mut self, id: CollectionId, name: &str) -> Result<(), StorageError> {
        let name = normalise_name(name)?;
        let c = self.items.get_mut(&id).ok_or(StorageError::NotFound)?;
        c.name = name;
        Ok(())
    }

    pub fn remove(&mut self, id: CollectionId) -> Result<Collection, StorageError> {
        self.items.remove(&id).ok_or(StorageError::NotFound)
    }

    /// Add a URL: normalised (http(s) only) and deduplicated by canonical key.
    pub fn add_url(&mut self, id: CollectionId, url: &str) -> Result<(), StorageError> {
        let norm = normalize_nav_url(url)
            .map_err(|_| StorageError::InvalidValue { field: "url" })?;
        if norm.starts_with("byazen://") {
            return Err(StorageError::InvalidValue { field: "url" });
        }
        let key = canonical_key(&norm);
        let c = self.items.get_mut(&id).ok_or(StorageError::NotFound)?;
        if c.urls.iter().any(|u| canonical_key(u) == key) {
            return Ok(()); // idempotent
        }
        c.urls.push(norm);
        Ok(())
    }

    pub fn remove_url(&mut self, id: CollectionId, url: &str) -> Result<bool, StorageError> {
        let key = canonical_key(url);
        let c = self.items.get_mut(&id).ok_or(StorageError::NotFound)?;
        let before = c.urls.len();
        c.urls.retain(|u| canonical_key(u) != key);
        Ok(c.urls.len() != before)
    }

    pub fn get(&self, id: CollectionId) -> Option<&Collection> {
        self.items.get(&id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Collection> {
        self.items.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> CollectionStore {
        CollectionStore::new()
    }

    #[test]
    fn create_rename_remove() {
        let mut s = store();
        let id = s.create("  Работа  ", 100).unwrap();
        assert_eq!(s.get(id).unwrap().name, "Работа");
        assert!(s.rename(id, "   ").is_err());
        assert_eq!(s.get(id).unwrap().name, "Работа"); // unchanged
        assert!(s.rename(id, "Дом").is_ok());
        assert_eq!(s.get(id).unwrap().name, "Дом");
        assert!(s.remove(id).is_ok());
        assert!(s.get(id).is_none());
        assert!(s.rename(id, "x").is_err());
    }

    #[test]
    fn urls_normalised_and_deduped() {
        let mut s = store();
        let id = s.create("A", 1).unwrap();
        s.add_url(id, "https://Example.com").unwrap();
        s.add_url(id, "http://example.com/").unwrap(); // same canonical key
        s.add_url(id, "https://example.com/other").unwrap();
        assert_eq!(s.get(id).unwrap().urls.len(), 2);
        assert_eq!(s.get(id).unwrap().urls[0], "https://Example.com");
    }

    #[test]
    fn rejects_unsafe_urls() {
        let mut s = store();
        let id = s.create("A", 1).unwrap();
        assert!(s.add_url(id, "javascript:alert(1)").is_err());
        assert!(s.add_url(id, "file:///etc/passwd").is_err());
        assert!(s.add_url(id, "byazen://newtab").is_err());
        assert_eq!(s.get(id).unwrap().urls.len(), 0);
    }

    #[test]
    fn remove_url_and_unknown_collection() {
        let mut s = store();
        assert!(s.add_url(CollectionId::new(9), "https://a.com").is_err());
        let id = s.create("A", 1).unwrap();
        s.add_url(id, "https://a.com").unwrap();
        assert!(s.remove_url(id, "https://a.com").unwrap());
        assert!(!s.remove_url(id, "https://a.com").unwrap());
    }

    #[test]
    fn ids_monotonic_after_remove() {
        let mut s = store();
        let a = s.create("A", 1).unwrap();
        s.remove(a).unwrap();
        let b = s.create("B", 2).unwrap();
        assert!(b.get() > a.get());
    }
}
