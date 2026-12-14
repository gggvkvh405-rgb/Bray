//! Explicit download state machine (ТЗ §2.5): only legal transitions pass;
//! resume is offered only when the server actually supports it.

use std::fmt;

/// What the server said about range requests (probed via `Accept-Ranges`/`Content-Length`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeSupport {
    /// `Accept-Ranges: bytes` present — `.part` + ranged GET will work.
    Server,
    /// No range support — restart from zero on retry.
    None,
    /// Not probed yet (e.g. redirect not followed).
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    Queued,
    Connecting,
    Downloading,
    Paused { received: u64 },
    Completed,
    Failed { error: DownloadError },
    Cancelled,
}

/// Failure causes kept structured for UX (no raw URLs, no secrets — ТЗ §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadError {
    Network,
    Http(u16),
    DiskFull,
    PermissionDenied,
    Interrupted,
    UnsafeName,
    ServerUnsupported,
}

impl DownloadError {
    /// Stable code for events/telemetry.
    pub fn code(self) -> &'static str {
        match self {
            DownloadError::Network => "download.network",
            DownloadError::Http(_) => "download.http",
            DownloadError::DiskFull => "download.disk_full",
            DownloadError::PermissionDenied => "download.permission_denied",
            DownloadError::Interrupted => "download.interrupted",
            DownloadError::UnsafeName => "download.unsafe_name",
            DownloadError::ServerUnsupported => "download.server_unsupported",
        }
    }
}

impl DownloadState {
    /// Short stable code for logging (ТЗ §5: safe, no paths).
    pub fn code(&self) -> String {
        match self {
            DownloadState::Queued => "queued".into(),
            DownloadState::Connecting => "connecting".into(),
            DownloadState::Downloading => "downloading".into(),
            DownloadState::Paused { received } => format!("paused@{received}"),
            DownloadState::Completed => "completed".into(),
            DownloadState::Failed { error } => error.code().into(),
            DownloadState::Cancelled => "cancelled".into(),
        }
    }

    /// Validate a transition; anything unlisted is rejected (fail-closed).
    pub fn transition(self, next: DownloadState) -> Result<DownloadState, StateError> {
        use DownloadState::*;
        let ok = matches!(
            (self, next),
            (Queued, Connecting)
                | (Connecting, Downloading)
                | (Connecting, Failed { .. })
                | (Connecting, Paused { .. })
                | (Downloading, Paused { .. })
                | (Downloading, Completed)
                | (Downloading, Failed { .. })
                | (Paused { .. }, Connecting)
                | (Paused { .. }, Cancelled)
                | (Failed { .. }, Queued) // retry
                | (Failed { .. }, Cancelled)
                | (Cancelled, Queued) // re-queue a cancelled file
        );
        if ok {
            Ok(next)
        } else {
            Err(StateError::Illegal {
                from: self.code(),
                to: next.code(),
            })
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            DownloadState::Completed | DownloadState::Cancelled | DownloadState::Failed { .. }
        )
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            DownloadState::Connecting | DownloadState::Downloading
        )
    }
}

/// Whether a paused/interrupted download can resume from `.part` (ТЗ §2.5).
pub fn can_resume(received: u64, support: ResumeSupport) -> bool {
    support == ResumeSupport::Server && received > 0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    Illegal { from: String, to: String },
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateError::Illegal { from, to } => {
                write!(f, "illegal download transition {from} → {to}")
            }
        }
    }
}

impl std::error::Error for StateError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path() {
        let mut s = DownloadState::Queued;
        for next in [
            DownloadState::Connecting,
            DownloadState::Downloading,
            DownloadState::Completed,
        ] {
            s = s.transition(next).expect("legal transition");
        }
        assert!(s.is_terminal());
    }

    #[test]
    fn pause_resume_cycle() {
        let mut s = DownloadState::Queued
            .transition(DownloadState::Connecting).unwrap()
            .transition(DownloadState::Downloading).unwrap()
            .transition(DownloadState::Paused { received: 1024 }).unwrap();
        assert!(!s.is_terminal());
        s = s.transition(DownloadState::Connecting).unwrap()
            .transition(DownloadState::Downloading).unwrap()
            .transition(DownloadState::Completed).unwrap();
        assert_eq!(s, DownloadState::Completed);
    }

    #[test]
    fn illegal_transitions_fail_closed() {
        let s = DownloadState::Queued;
        assert!(s.transition(DownloadState::Completed).is_err());
        assert!(s.transition(DownloadState::Downloading).is_err());
        let done = DownloadState::Completed;
        assert!(done.transition(DownloadState::Downloading).is_err());
        // retry from failed is allowed
        let failed = DownloadState::Failed { error: DownloadError::Network };
        assert!(failed.transition(DownloadState::Queued).is_ok());
    }

    #[test]
    fn resume_requires_server_support_and_progress() {
        assert!(can_resume(1, ResumeSupport::Server));
        assert!(!can_resume(0, ResumeSupport::Server));
        assert!(!can_resume(100, ResumeSupport::None));
        assert!(!can_resume(100, ResumeSupport::Unknown));
    }
}
