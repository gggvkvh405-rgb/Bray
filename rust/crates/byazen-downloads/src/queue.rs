//! Engine-agnostic download queue: owns ids, sanitised paths and the state
//! machine. No network/file I/O here (offline prototype) — transport is a
//! future adapter that reports bytes; this layer validates every step.

use crate::sanitize::{sanitize_filename, sanitize_save_path};
use crate::state::{can_resume, DownloadError, DownloadState, ResumeSupport, StateError};
use byazen_core::ids::DownloadId;
use byazen_core::url::{normalize_nav_url, redact_url_for_log};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueError {
    UnknownDownload(DownloadId),
    IllegalState(StateError),
    UnsafeName,
    InvalidUrl(String),
    Duplicate(DownloadId),
}

impl std::fmt::Display for QueueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QueueError::UnknownDownload(id) => write!(f, "unknown download {id}"),
            QueueError::IllegalState(e) => write!(f, "{e}"),
            QueueError::UnsafeName => write!(f, "unsafe filename"),
            QueueError::InvalidUrl(_) => write!(f, "invalid url"),
            QueueError::Duplicate(id) => write!(f, "duplicate download {id}"),
        }
    }
}

impl std::error::Error for QueueError {}

/// Last path segment of a normalised URL, used as a filename hint.
fn url_path_hint(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let path = rest.find('/').map(|i| &rest[i..]).unwrap_or("");
    let path = path.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("").trim();
    if last.is_empty() {
        None
    } else {
        Some(last.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct Download {
    pub id: DownloadId,
    pub url: String, // normalised; redacted via `log_url()`
    pub filename: String,
    pub save_path: String,
    pub state: DownloadState,
    pub received: u64,
    pub total: Option<u64>,
    pub resume: ResumeSupport,
}

impl Download {
    pub fn log_url(&self) -> String {
        redact_url_for_log(&self.url)
    }
    pub fn can_resume_now(&self) -> bool {
        matches!(
            self.state,
            DownloadState::Paused { .. } | DownloadState::Failed { .. }
        ) && can_resume(self.received, self.resume)
    }
}

#[derive(Debug)]
pub struct DownloadQueue {
    items: BTreeMap<DownloadId, Download>,
    next_id: u64,
    download_dir: String,
}

impl DownloadQueue {
    pub fn new(download_dir: &str) -> Result<Self, QueueError> {
        // Validate the base dir once; individual names are sanitised on enqueue.
        let probe = sanitize_save_path(download_dir, "probe")
            .map_err(|_| QueueError::InvalidUrl("bad download dir".into()))?;
        if probe.contains("..") {
            return Err(QueueError::InvalidUrl("traversal in dir".into()));
        }
        Ok(DownloadQueue {
            items: BTreeMap::new(),
            next_id: 1,
            download_dir: download_dir.to_string(),
        })
    }

    /// Enqueue a new download. URL must be a safe http(s) URL; the filename is
    /// fully sanitised before it can touch a path (ТЗ §2.5, §5.1).
    pub fn enqueue(&mut self, url: &str, filename: Option<&str>) -> Result<DownloadId, QueueError> {
        let normalised =
            normalize_nav_url(url).map_err(|e| QueueError::InvalidUrl(e.code().into()))?;
        // `normalize_nav_url` allows the internal `byazen://` scheme — not a file.
        if normalised.starts_with("byazen://") {
            return Err(QueueError::InvalidUrl("internal scheme".into()));
        }

        let hint = filename
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| url_path_hint(&normalised));
        let name = hint
            .map(|h| sanitize_filename(&h))
            .unwrap_or_else(|| "download".to_string());
        let save_path =
            sanitize_save_path(&self.download_dir, &name).map_err(|_| QueueError::UnsafeName)?;

        let id = DownloadId::new(self.next_id);
        self.next_id += 1;
        if self.items.contains_key(&id) {
            return Err(QueueError::Duplicate(id));
        }
        let item = Download {
            id,
            url: normalised,
            filename: name,
            save_path,
            state: DownloadState::Queued,
            received: 0,
            total: None,
            resume: ResumeSupport::Unknown,
        };
        self.items.insert(id, item);
        Ok(id)
    }

    fn item_mut(&mut self, id: DownloadId) -> Result<&mut Download, QueueError> {
        self.items.get_mut(&id).ok_or(QueueError::UnknownDownload(id))
    }

    fn transition<F>(&mut self, id: DownloadId, f: F) -> Result<DownloadState, QueueError>
    where
        F: FnOnce(DownloadState, u64) -> Result<DownloadState, QueueError>,
    {
        let item = self.item_mut(id)?;
        let next = f(item.state, item.received)?;
        item.state = next.clone();
        Ok(next)
    }

    pub fn start(&mut self, id: DownloadId) -> Result<DownloadState, QueueError> {
        self.transition(id, |cur, _| {
            cur.transition(DownloadState::Connecting)
                .map_err(QueueError::IllegalState)
        })
    }

    /// Headers arrived: record total + resume capability, move to Downloading.
    pub fn on_connected(
        &mut self,
        id: DownloadId,
        total: Option<u64>,
        resume: ResumeSupport,
    ) -> Result<DownloadState, QueueError> {
        let item = self.item_mut(id)?;
        item.total = total;
        item.resume = resume;
        let next = item
            .state
            .transition(DownloadState::Downloading)
            .map_err(QueueError::IllegalState)?;
        item.state = next.clone();
        Ok(next)
    }

    /// Record received bytes; rejected unless the download is active.
    pub fn on_bytes(&mut self, id: DownloadId, delta: u64) -> Result<u64, QueueError> {
        let item = self.item_mut(id)?;
        if !item.state.is_active() {
            return Err(QueueError::IllegalState(StateError::Illegal {
                from: item.state.code(),
                to: "bytes".into(),
            }));
        }
        item.received = item.received.saturating_add(delta);
        Ok(item.received)
    }

    /// Pause an active download, preserving progress for resume (ТЗ §2.5).
    pub fn pause(&mut self, id: DownloadId) -> Result<DownloadState, QueueError> {
        self.transition(id, |cur, received| {
            cur.transition(DownloadState::Paused { received })
                .map_err(QueueError::IllegalState)
        })
    }

    pub fn complete(&mut self, id: DownloadId) -> Result<DownloadState, QueueError> {
        self.transition(id, |cur, _| {
            cur.transition(DownloadState::Completed)
                .map_err(QueueError::IllegalState)
        })
    }

    pub fn fail(&mut self, id: DownloadId, error: DownloadError) -> Result<DownloadState, QueueError> {
        self.transition(id, |cur, _| {
            cur.transition(DownloadState::Failed { error })
                .map_err(QueueError::IllegalState)
        })
    }

    pub fn cancel(&mut self, id: DownloadId) -> Result<DownloadState, QueueError> {
        self.transition(id, |cur, _| {
            cur.transition(DownloadState::Cancelled)
                .map_err(QueueError::IllegalState)
        })
    }

    /// Retry a failed download (allowed by the state machine).
    pub fn retry(&mut self, id: DownloadId) -> Result<DownloadState, QueueError> {
        self.transition(id, |cur, _| {
            cur.transition(DownloadState::Queued)
                .map_err(QueueError::IllegalState)
        })
    }

    pub fn get(&self, id: DownloadId) -> Option<&Download> {
        self.items.get(&id)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Log-safe snapshot (ТЗ §5: no paths, no full URLs).
    pub fn log_snapshot(&self) -> Vec<String> {
        self.items
            .values()
            .map(|d| format!("{} {} {} {}", d.id, d.state.code(), d.log_url(), d.received))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue() -> DownloadQueue {
        DownloadQueue::new("/home/user/Downloads").unwrap()
    }

    #[test]
    fn enqueue_sanitises_name_and_url() {
        let mut q = queue();
        let id = q
            .enqueue("https://example.com/files/report.pdf", None)
            .unwrap();
        let d = q.get(id).unwrap();
        assert_eq!(d.filename, "report.pdf");
        assert!(d.save_path.starts_with("/home/user/Downloads/"));
        assert!(!d.save_path.contains(".."));
    }

    #[test]
    fn traversal_filename_neutralised() {
        let mut q = queue();
        let id = q
            .enqueue("https://example.com/dl", Some("../../etc/passwd"))
            .unwrap();
        let d = q.get(id).unwrap();
        assert_eq!(d.filename, "passwd");
        assert_eq!(d.save_path, "/home/user/Downloads/passwd");
    }

    #[test]
    fn rejects_non_http_urls() {
        let mut q = queue();
        assert!(q.enqueue("javascript:alert(1)", None).is_err());
        assert!(q.enqueue("file:///etc/passwd", None).is_err());
        assert!(q.enqueue("ftp://x/y", None).is_err());
        assert!(q.enqueue("byazen://newtab", None).is_err());
    }

    #[test]
    fn lifecycle_transitions_enforced() {
        let mut q = queue();
        let id = q.enqueue("https://example.com/a.zip", None).unwrap();
        // cannot complete before connecting
        assert!(q.complete(id).is_err());
        q.start(id).unwrap();
        q.on_connected(id, Some(1000), ResumeSupport::Server).unwrap();
        q.on_bytes(id, 400).unwrap();
        assert_eq!(q.get(id).unwrap().received, 400);
        let paused = q.pause(id).unwrap();
        assert_eq!(paused, DownloadState::Paused { received: 400 });
        assert_eq!(q.get(id).unwrap().received, 400); // progress preserved
        assert!(q.get(id).unwrap().can_resume_now());
        q.start(id).unwrap();
        q.on_connected(id, Some(1000), ResumeSupport::Server).unwrap();
        q.on_bytes(id, 600).unwrap();
        q.complete(id).unwrap();
        assert!(q.get(id).unwrap().state.is_terminal());
        // terminal states reject further transitions
        assert!(q.start(id).is_err());
    }

    #[test]
    fn bytes_rejected_when_not_active() {
        let mut q = queue();
        let id = q.enqueue("https://example.com/a.zip", None).unwrap();
        assert!(q.on_bytes(id, 10).is_err());
    }

    #[test]
    fn resume_gated_by_server_support() {
        let mut q = queue();
        let id = q.enqueue("https://example.com/a.zip", None).unwrap();
        q.start(id).unwrap();
        q.on_connected(id, Some(1000), ResumeSupport::None).unwrap();
        q.on_bytes(id, 400).unwrap();
        q.pause(id).unwrap();
        assert!(!q.get(id).unwrap().can_resume_now());
    }

    #[test]
    fn failed_can_retry() {
        let mut q = queue();
        let id = q.enqueue("https://example.com/a.zip", None).unwrap();
        q.start(id).unwrap();
        q.on_connected(id, None, ResumeSupport::Unknown).unwrap();
        q.fail(id, DownloadError::Network).unwrap();
        assert_eq!(q.retry(id).unwrap(), DownloadState::Queued);
    }

    #[test]
    fn log_snapshot_redacts() {
        let mut q = queue();
        let id = q
            .enqueue("https://example.com/dl?token=secret123", None)
            .unwrap();
        q.start(id).unwrap();
        let snap = q.log_snapshot();
        assert_eq!(snap.len(), 1);
        assert!(!snap[0].contains("secret123"));
    }

    #[test]
    fn unknown_id_is_error() {
        let mut q = queue();
        assert!(q.start(DownloadId::new(99)).is_err());
    }
}
