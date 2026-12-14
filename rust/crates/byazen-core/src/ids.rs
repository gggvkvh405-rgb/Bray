//! Newtype wrappers for identifiers. A bare URL/string must never be used as an id
//! (ТЗ §3.1). Each id is a distinct, non-interchangeable type.

use std::fmt;

macro_rules! id_newtype {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            pub fn new(v: u64) -> Self {
                $name(v)
            }
            pub fn get(self) -> u64 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_newtype!(BrowserWindowId);
id_newtype!(TabId);
id_newtype!(ProfileId);
id_newtype!(DownloadId);
id_newtype!(ExtensionId);
id_newtype!(BookmarkId);
id_newtype!(CollectionId);
id_newtype!(ReminderId);

impl TabId {
    /// Monotonic allocator (used by runtime; tests prefer `TabId::new` for clarity).
    pub fn alloc() -> TabId {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        TabId(NEXT.fetch_add(1, Ordering::SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_roundtrip() {
        // Distinct types cannot be confused at compile time; here we only verify
        // value round-tripping. (Assigning ProfileId into TabId would not compile.)
        let t = TabId::new(1);
        let p = ProfileId::new(2);
        assert_eq!(t.get(), 1);
        assert_eq!(p.get(), 2);
        // The newtypes wrap the same underlying repr but are NOT interchangeable
        // types — that guarantee is enforced by the type system, not this assert.
        assert_ne!(t, TabId::new(2));
    }

    #[test]
    fn alloc_is_monotonic() {
        let a = TabId::alloc();
        let b = TabId::alloc();
        assert!(b.get() > a.get());
    }
}
