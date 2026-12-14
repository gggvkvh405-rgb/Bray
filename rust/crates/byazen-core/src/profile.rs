//! Profiles: normal vs ephemeral (private) (ТЗ §2.4, §3.1).

use crate::ids::ProfileId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileKind {
    Normal,
    Ephemeral,
}

#[derive(Debug, Clone)]
pub struct Profile {
    pub id: ProfileId,
    pub kind: ProfileKind,
    pub storage_root: String,
}

impl Profile {
    pub fn new(id: ProfileId, kind: ProfileKind, storage_root: String) -> Self {
        Profile {
            id,
            kind,
            storage_root,
        }
    }

    pub fn is_private(&self) -> bool {
        self.kind == ProfileKind::Ephemeral
    }

    /// Ephemeral profiles must never persist into the normal profile store
    /// (ТЗ §2.4). The core enforces this invariant at the API boundary.
    pub fn can_persist(&self) -> bool {
        !self.is_private()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_profile_cannot_persist() {
        let normal = Profile::new(ProfileId::new(1), ProfileKind::Normal, "/data/n".into());
        let privt = Profile::new(ProfileId::new(2), ProfileKind::Ephemeral, "/tmp/e".into());
        assert!(normal.can_persist());
        assert!(!privt.can_persist());
        assert!(privt.is_private());
        assert!(!normal.is_private());
    }
}
