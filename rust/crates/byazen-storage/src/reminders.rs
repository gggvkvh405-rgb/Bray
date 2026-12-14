//! Reminders («Напоминания») — full-scope block built from scratch.
//!
//! Explicit state machine, fail-closed transitions:
//! `Scheduled → Fired → Done`, `Scheduled|Fired → Cancelled`,
//! `Cancelled → Scheduled` (re-schedule). A reminder only fires when its due
//! time has actually passed — no early fires.

use crate::StorageError;
pub use byazen_core::ids::ReminderId;
use byazen_core::url::normalize_nav_url;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReminderState {
    Scheduled,
    Fired,
    Done,
    Cancelled,
}

impl ReminderState {
    pub fn code(self) -> &'static str {
        match self {
            ReminderState::Scheduled => "scheduled",
            ReminderState::Fired => "fired",
            ReminderState::Done => "done",
            ReminderState::Cancelled => "cancelled",
        }
    }

    /// Fail-closed transition check.
    pub fn transition(self, next: ReminderState) -> Result<ReminderState, StorageError> {
        use ReminderState::*;
        let ok = matches!(
            (self, next),
            (Scheduled, Fired)
                | (Scheduled, Cancelled)
                | (Fired, Done)
                | (Fired, Cancelled)
                | (Cancelled, Scheduled) // re-schedule
        );
        if ok {
            Ok(next)
        } else {
            Err(StorageError::InvalidState {
                from: self.code().into(),
                to: next.code().into(),
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    pub id: ReminderId,
    pub url: String,
    pub note: String,
    pub due_at: u64,
    pub state: ReminderState,
    pub updated_at: u64,
}

#[derive(Debug)]
pub struct ReminderStore {
    items: BTreeMap<ReminderId, Reminder>,
    next_id: u64,
}

impl Default for ReminderStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ReminderStore {
    pub fn new() -> Self {
        ReminderStore {
            items: BTreeMap::new(),
            next_id: 1,
        }
    }

    /// Schedule a reminder for `url` at `due_at` (unix seconds). The URL must
    /// normalise to http(s); internal pages cannot be reminded.
    pub fn schedule(
        &mut self,
        url: &str,
        due_at: u64,
        note: &str,
        now: u64,
    ) -> Result<ReminderId, StorageError> {
        let norm = normalize_nav_url(url)
            .map_err(|_| StorageError::InvalidValue { field: "url" })?;
        if norm.starts_with("byazen://") {
            return Err(StorageError::InvalidValue { field: "url" });
        }
        let note = note.trim();
        if note.len() > 500 {
            return Err(StorageError::InvalidValue { field: "note" });
        }
        let id = ReminderId::new(self.next_id);
        self.next_id += 1;
        self.items.insert(
            id,
            Reminder {
                id,
                url: norm,
                note: note.to_string(),
                due_at,
                state: ReminderState::Scheduled,
                updated_at: now,
            },
        );
        Ok(id)
    }

    /// Attempt to fire: only `Scheduled` reminders whose due time has passed.
    pub fn fire(&mut self, id: ReminderId, now: u64) -> Result<ReminderState, StorageError> {
        let r = self.items.get_mut(&id).ok_or(StorageError::NotFound)?;
        if now < r.due_at {
            return Err(StorageError::InvalidState {
                from: "scheduled".into(),
                to: "fired_early".into(),
            });
        }
        let next = r.state.transition(ReminderState::Fired)?;
        r.state = next;
        r.updated_at = now;
        Ok(next)
    }

    pub fn complete(&mut self, id: ReminderId, now: u64) -> Result<ReminderState, StorageError> {
        let r = self.items.get_mut(&id).ok_or(StorageError::NotFound)?;
        let next = r.state.transition(ReminderState::Done)?;
        r.state = next;
        r.updated_at = now;
        Ok(next)
    }

    pub fn cancel(&mut self, id: ReminderId, now: u64) -> Result<ReminderState, StorageError> {
        let r = self.items.get_mut(&id).ok_or(StorageError::NotFound)?;
        let next = r.state.transition(ReminderState::Cancelled)?;
        r.state = next;
        r.updated_at = now;
        Ok(next)
    }

    /// Re-schedule a cancelled reminder to a new time.
    pub fn reschedule(
        &mut self,
        id: ReminderId,
        due_at: u64,
        now: u64,
    ) -> Result<ReminderState, StorageError> {
        let r = self.items.get_mut(&id).ok_or(StorageError::NotFound)?;
        let next = r.state.transition(ReminderState::Scheduled)?;
        r.state = next;
        r.due_at = due_at;
        r.updated_at = now;
        Ok(next)
    }

    /// Reminders due (or overdue) at `now` and still scheduled.
    pub fn due_now(&self, now: u64) -> Vec<ReminderId> {
        self.items
            .values()
            .filter(|r| r.state == ReminderState::Scheduled && r.due_at <= now)
            .map(|r| r.id)
            .collect()
    }

    pub fn get(&self, id: ReminderId) -> Option<&Reminder> {
        self.items.get(&id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> ReminderStore {
        ReminderStore::new()
    }

    #[test]
    fn schedule_and_fire_only_after_due() {
        let mut s = store();
        let id = s.schedule("https://example.com/task", 1000, "Позвонить", 500).unwrap();
        assert!(matches!(
            s.fire(id, 999),
            Err(StorageError::InvalidState { .. })
        ));
        assert_eq!(s.fire(id, 1000).unwrap(), ReminderState::Fired);
        assert_eq!(s.get(id).unwrap().state, ReminderState::Fired);
    }

    #[test]
    fn lifecycle_done_and_cancel() {
        let mut s = store();
        let id = s.schedule("https://a.com", 10, "", 0).unwrap();
        // cannot complete before firing
        assert!(s.complete(id, 0).is_err());
        s.fire(id, 10).unwrap();
        s.complete(id, 11).unwrap();
        assert_eq!(s.get(id).unwrap().state, ReminderState::Done);
        // terminal: no transitions out of Done
        assert!(s.cancel(id, 12).is_err());
        assert!(s.fire(id, 12).is_err());
    }

    #[test]
    fn cancel_then_reschedule() {
        let mut s = store();
        let id = s.schedule("https://a.com", 10, "", 0).unwrap();
        s.cancel(id, 1).unwrap();
        assert!(s.due_now(100).is_empty());
        s.reschedule(id, 200, 2).unwrap();
        assert_eq!(s.due_now(150).len(), 0);
        assert_eq!(s.due_now(200).len(), 1);
        s.fire(id, 200).unwrap();
        assert_eq!(s.get(id).unwrap().state, ReminderState::Fired);
    }

    #[test]
    fn rejects_unsafe_urls_and_bad_notes() {
        let mut s = store();
        assert!(s.schedule("javascript:alert(1)", 1, "", 0).is_err());
        assert!(s.schedule("byazen://newtab", 1, "", 0).is_err());
        assert!(s.schedule("https://a.com", 1, &"x".repeat(501), 0).is_err());
        assert!(s.is_empty());
    }

    #[test]
    fn unknown_id_is_not_found() {
        let mut s = store();
        assert!(matches!(
            s.fire(ReminderId::new(42), 0),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn names_helper_rejects_blank() {
        assert!(crate::normalise_name("  ").is_err());
        assert_eq!(crate::normalise_name(" ok ").unwrap(), "ok");
    }
}
