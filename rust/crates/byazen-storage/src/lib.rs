//! Storage layer for the ByAzen Rust port (Этап 2 groundwork).
//!
//! - `schema`: versioned layout for the future SQLite backend (a DDL sketch,
//!   not executed here) — schema changes are only ever additive + versioned.
//! - `settings`: validated settings (search engine, accent, proxy) — invalid
//!   values are rejected, never silently clamped (ТЗ §2.2, §5.1).
//! - `collections`: «Коллекции/Мастерская» — named groups of normalised URLs
//!   with canonical dedup (full-scope block, built from scratch).
//! - `reminders`: «Напоминания» — explicit state machine (Scheduled → Fired →
//!   Done | Cancelled), fail-closed transitions.
//!
//! The prototype stores everything in memory; the SQLite backend plugs in
//! behind the same validation functions in Этап 2 (needs a networked env to
//! add `rusqlite` honestly — offline here, so no dependencies).

pub mod collections;
pub mod reminders;
pub mod schema;
pub mod settings;

pub use collections::{Collection, CollectionStore};
pub use reminders::{Reminder, ReminderId, ReminderState, ReminderStore};
pub use schema::SCHEMA_VERSION;
pub use settings::Settings;

use std::fmt;

/// Storage-layer error: stable code + safe localizable message (ТЗ §3.3/§5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    InvalidValue { field: &'static str },
    NotFound,
    InvalidState { from: String, to: String },
    EmptyName,
}

impl StorageError {
    pub fn code(&self) -> &'static str {
        match self {
            StorageError::InvalidValue { .. } => "STORAGE_INVALID_VALUE",
            StorageError::NotFound => "STORAGE_NOT_FOUND",
            StorageError::InvalidState { .. } => "STORAGE_INVALID_STATE",
            StorageError::EmptyName => "STORAGE_EMPTY_NAME",
        }
    }

    pub fn safe_message(&self) -> String {
        match self {
            StorageError::InvalidValue { field } => {
                format!("Недопустимое значение настройки: {field}")
            }
            StorageError::NotFound => "Запись не найдена".into(),
            StorageError::InvalidState { from, to } => {
                format!("Недопустимый переход состояния {from} → {to}")
            }
            StorageError::EmptyName => "Название не может быть пустым".into(),
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code(), self.safe_message())
    }
}

impl std::error::Error for StorageError {}

/// Trim a user-provided name; reject empty (ТЗ: no silent placeholders).
pub(crate) fn normalise_name(raw: &str) -> Result<String, StorageError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(StorageError::EmptyName);
    }
    Ok(name.to_string())
}
