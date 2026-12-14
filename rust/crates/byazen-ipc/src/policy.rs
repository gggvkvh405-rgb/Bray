//! IPC policy: sender validation, version checks, and log redaction.

use crate::protocol::*;
use byazen_core::url::redact_url_for_log;
use std::fmt;

/// IPC-specific error. Never leaks secrets; `safe_message` is localizable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcError {
    VersionMismatch(String),
    SenderDenied,
    InvalidPayload(String),
}

impl IpcError {
    pub fn code(&self) -> &'static str {
        match self {
            IpcError::VersionMismatch(_) => "IPC_VERSION_MISMATCH",
            IpcError::SenderDenied => "IPC_SENDER_DENIED",
            IpcError::InvalidPayload(_) => "IPC_INVALID_PAYLOAD",
        }
    }
    pub fn safe_message(&self) -> String {
        match self {
            IpcError::VersionMismatch(v) => format!("Несовместимая версия IPC: {v}"),
            IpcError::SenderDenied => {
                "Команда отклонена: источник не является доверенным".into()
            }
            IpcError::InvalidPayload(p) => format!("Некорректные данные команды: {p}"),
        }
    }
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code(), self.safe_message())
    }
}

impl std::error::Error for IpcError {}

/// Reject a random website; allow the app UI and its trusted webview.
pub fn validate_sender(sender: SenderOrigin) -> Result<(), IpcError> {
    if sender.is_trusted() {
        Ok(())
    } else {
        Err(IpcError::SenderDenied)
    }
}

/// Validate the protocol version matches (ТЗ §3.3: versioned schema).
pub fn validate_version(v: &str) -> Result<(), IpcError> {
    if v == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(IpcError::VersionMismatch(v.to_string()))
    }
}

/// Full dispatch gate: version + sender + per-command origin policy.
/// Returns `Ok(())` only when the command is allowed from this sender.
pub fn dispatch(command: &Command, sender: SenderOrigin) -> Result<(), IpcError> {
    validate_version(PROTOCOL_VERSION)?;
    if !sender.is_trusted() {
        return Err(IpcError::SenderDenied);
    }
    if command.requires_app_ui() && sender != SenderOrigin::AppUi {
        return Err(IpcError::SenderDenied);
    }
    Ok(())
}

/// Redact a command for logging (ТЗ §5: never log secrets/URL params/paths).
pub fn redact_command(cmd: &Command) -> String {
    match cmd {
        Command::OpenTab { profile, url } => {
            format!("open_tab(profile={}, url={})", profile, redact_url_for_log(url))
        }
        Command::Navigate { tab, url } => {
            format!("navigate(tab={}, url={})", tab, redact_url_for_log(url))
        }
        Command::CreateBookmark { url, title } => format!(
            "create_bookmark(url={}, title={})",
            redact_url_for_log(url),
            title
        ),
        Command::Search { engine, query } => {
            format!("search(engine={}, query={})", engine.key(), query)
        }
        Command::CreateDownload { url, filename } => format!(
            "create_download(url={}, filename={:?})",
            redact_url_for_log(url),
            filename.as_ref().map(|s| redact_url_for_log(s))
        ),
        Command::InstallExtension { id_or_url } => {
            format!("install_extension(id_or_url={})", redact_url_for_log(id_or_url))
        }
        other => other.command_name().to_string(),
    }
}

/// Redact an event for logging.
pub fn redact_event(env: &EventEnvelope) -> String {
    let inner = match &env.event {
        Event::NavigationStarted { tab, url } => {
            format!("navigation_started(tab={}, url={})", tab, redact_url_for_log(url))
        }
        Event::NavigationCommitted { tab, url, title } => format!(
            "navigation_committed(tab={}, url={}, title={})",
            tab,
            redact_url_for_log(url),
            title
        ),
        Event::DownloadCreated { id, url, filename } => format!(
            "download_created(id={}, url={}, filename={})",
            id,
            redact_url_for_log(url),
            filename
        ),
        Event::DownloadCompleted { id, .. } => {
            format!("download_completed(id={}, path=***)", id) // path is local, still redacted
        }
        Event::PermissionRequested { tab, permission } => {
            format!("permission_requested(tab={}, permission={})", tab, permission)
        }
        other => other.event_name().to_string(),
    };
    format!("#{} {}", env.seq, inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use byazen_core::search::SearchEngine;

    #[test]
    fn site_is_denied_everything() {
        let cmd = Command::OpenTab {
            profile: byazen_core::ids::ProfileId::new(1),
            url: "https://x.com".into(),
        };
        assert!(matches!(
            dispatch(&cmd, SenderOrigin::Site),
            Err(IpcError::SenderDenied)
        ));
    }

    #[test]
    fn trusted_webview_allowed_for_normal_but_not_security_cmds() {
        let nav = Command::Navigate {
            tab: byazen_core::ids::TabId::new(1),
            url: "https://x.com".into(),
        };
        assert!(dispatch(&nav, SenderOrigin::TrustedWebview).is_ok());

        let clear = Command::ClearHistory;
        assert!(matches!(
            dispatch(&clear, SenderOrigin::TrustedWebview),
            Err(IpcError::SenderDenied)
        ));
        // but app UI may
        assert!(dispatch(&clear, SenderOrigin::AppUi).is_ok());
    }

    #[test]
    fn version_mismatch_rejected() {
        assert!(validate_version("9.9").is_err());
        assert!(validate_version(PROTOCOL_VERSION).is_ok());
    }

    #[test]
    fn redaction_hides_secrets() {
        let cmd = Command::CreateDownload {
            url: "https://api.example.com/f?token=secret123".into(),
            filename: None,
        };
        let r = redact_command(&cmd);
        assert!(!r.contains("secret123"));
        assert!(r.contains("token=***REDACTED***"));

        let ev = EventEnvelope::new(
            7,
            Event::DownloadCompleted {
                id: byazen_core::ids::DownloadId::new(1),
                path: "C:\\Users\\me\\secret\\file.exe".into(),
            },
        );
        assert!(!redact_event(&ev).contains("secret"));
    }

    #[test]
    fn command_names_stable() {
        assert_eq!(
            Command::Search {
                engine: SearchEngine::DuckDuckGo,
                query: "x".into()
            }
            .command_name(),
            "search"
        );
    }
}
