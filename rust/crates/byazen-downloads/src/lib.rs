//! Safe download handling for ByAzen (ТЗ §2.5, §5.1):
//!
//! - `sanitize`: never trusts server-provided filenames or URLs; blocks path
//!   traversal (`..`), absolute paths, NTFS alternate data streams (`:` on
//!   Windows), reserved device names, control characters and NUL. No secrets or
//!   URLs are ever logged in clear (ТЗ §5).
//! - `state`: explicit `DownloadState` machine with validated transitions;
//!   resume is only offered when the server actually supports it
//!   (`Accept-Ranges: bytes` / `Content-Length` present, per ТЗ §2.5).
//! - `queue`: engine-agnostic download queue (no network I/O in the prototype;
//!   a transport adapter plugs in later — offline here).
//!
//! All logic is pure and unit-tested; the real HTTP/file layer will be added in
//! Этап 3 (needs a networked environment to be verified honestly).

pub mod queue;
pub mod sanitize;
pub mod state;

pub use queue::{Download, DownloadQueue, QueueError};
pub use sanitize::{sanitize_filename, sanitize_save_path};
pub use state::{can_resume, DownloadState, ResumeSupport, StateError};

use byazen_core::ids::DownloadId;

/// Log-safe one-liner for a download (ТЗ §5: redacted, no paths/URLs).
pub fn log_line(id: DownloadId, state: &DownloadState) -> String {
    format!("download {id}: {}", state.code())
}
