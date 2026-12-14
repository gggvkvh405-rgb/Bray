//! Typed, structured errors with a stable code and a safe (non-secret) message.
//!
//! ТЗ §3.3 / §7: errors carry a stable `code`, a localizable safe `message`, and
//! never leak secrets/URL query params.

use crate::ids::TabId;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ByazenError {
    InvalidUrl(String),
    UrlTooLong(usize),
    UnsupportedScheme(String),
    TabNotFound(TabId),
    ProfileReadOnly,
    DownloadFailed(String),
    ExtensionVerificationFailed(String),
    CapabilityUnsupported(&'static str),
}

impl ByazenError {
    /// Stable machine code for UI mapping.
    pub fn code(&self) -> &'static str {
        match self {
            ByazenError::InvalidUrl(_) => "INVALID_URL",
            ByazenError::UrlTooLong(_) => "URL_TOO_LONG",
            ByazenError::UnsupportedScheme(_) => "UNSUPPORTED_SCHEME",
            ByazenError::TabNotFound(_) => "TAB_NOT_FOUND",
            ByazenError::ProfileReadOnly => "PROFILE_READ_ONLY",
            ByazenError::DownloadFailed(_) => "DOWNLOAD_FAILED",
            ByazenError::ExtensionVerificationFailed(_) => "EXT_VERIFY_FAILED",
            ByazenError::CapabilityUnsupported(_) => "CAP_UNSUPPORTED",
        }
    }

    /// Localizable, safe message — must never contain secrets or URL query params.
    pub fn safe_message(&self) -> String {
        match self {
            ByazenError::InvalidUrl(_) => "Некорректный адрес".into(),
            ByazenError::UrlTooLong(n) => format!("Адрес слишком длинный (>{n})"),
            ByazenError::UnsupportedScheme(s) => format!("Неподдерживаемая схема: {s}"),
            ByazenError::TabNotFound(_) => "Вкладка не найдена".into(),
            ByazenError::ProfileReadOnly => {
                "Приватный профиль доступен только для чтения".into()
            }
            ByazenError::DownloadFailed(_) => "Не удалось загрузить файл".into(),
            ByazenError::ExtensionVerificationFailed(_) => {
                "Проверка расширения не пройдена".into()
            }
            ByazenError::CapabilityUnsupported(c) => {
                format!("Возможность не поддерживается: {c}")
            }
        }
    }
}

impl fmt::Display for ByazenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code(), self.safe_message())
    }
}

impl std::error::Error for ByazenError {}
