//! IPC message types: commands (UI → backend) and events (backend → UI).

use byazen_core::ids::{DownloadId, ExtensionId, ProfileId, TabId};
use byazen_core::search::SearchEngine;
use std::fmt;

/// Protocol version. Bump on any breaking change to `Command`/`Event` layout.
pub const PROTOCOL_VERSION: &str = "1.0";

/// Where a message originates. A real website inside a browser page must never be
/// trusted with native commands (ТЗ §3.3, §5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderOrigin {
    /// The application's own UI (trusted).
    AppUi,
    /// The application's trusted webview host (e.g. the start/newtab page).
    TrustedWebview,
    /// An arbitrary website loaded in a tab — never trusted for native commands.
    Site,
}

impl SenderOrigin {
    /// Trusted = app UI or its own webview; a random site is not.
    pub fn is_trusted(self) -> bool {
        matches!(self, SenderOrigin::AppUi | SenderOrigin::TrustedWebview)
    }
}

/// Typed commands issued by the UI. Each maps to a typed input; errors carry a
/// stable code + safe message (ТЗ §3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    OpenTab { profile: ProfileId, url: String },
    CloseTab { tab: TabId },
    ActivateTab { tab: TabId },
    Navigate { tab: TabId, url: String },
    GoBack { tab: TabId },
    GoForward { tab: TabId },
    Reload { tab: TabId },
    SetPinned { tab: TabId, pinned: bool },
    DuplicateTab { tab: TabId },
    CreateBookmark { url: String, title: String },
    RemoveBookmark { url: String },
    Search { engine: SearchEngine, query: String },
    SetSearchEngine { engine: SearchEngine },
    ToggleProxy { on: bool },
    SetAccent { color: String },
    ClearHistory,
    ClearBookmarks,
    OpenPanel { panel: PanelKind },
    CommandPaletteOpen,
    CreateDownload { url: String, filename: Option<String> },
    PauseDownload { id: DownloadId },
    ResumeDownload { id: DownloadId },
    CancelDownload { id: DownloadId },
    InstallExtension { id_or_url: String },
    RemoveExtension { id: ExtensionId },
    CreatePrivateTab { url: String },
}

impl Command {
    /// Stable discriminant for versioning/telemetry (ТЗ §3.3).
    pub fn command_name(&self) -> &'static str {
        match self {
            Command::OpenTab { .. } => "open_tab",
            Command::CloseTab { .. } => "close_tab",
            Command::ActivateTab { .. } => "activate_tab",
            Command::Navigate { .. } => "navigate",
            Command::GoBack { .. } => "go_back",
            Command::GoForward { .. } => "go_forward",
            Command::Reload { .. } => "reload",
            Command::SetPinned { .. } => "set_pinned",
            Command::DuplicateTab { .. } => "duplicate_tab",
            Command::CreateBookmark { .. } => "create_bookmark",
            Command::RemoveBookmark { .. } => "remove_bookmark",
            Command::Search { .. } => "search",
            Command::SetSearchEngine { .. } => "set_search_engine",
            Command::ToggleProxy { .. } => "toggle_proxy",
            Command::SetAccent { .. } => "set_accent",
            Command::ClearHistory => "clear_history",
            Command::ClearBookmarks => "clear_bookmarks",
            Command::OpenPanel { .. } => "open_panel",
            Command::CommandPaletteOpen => "command_palette_open",
            Command::CreateDownload { .. } => "create_download",
            Command::PauseDownload { .. } => "pause_download",
            Command::ResumeDownload { .. } => "resume_download",
            Command::CancelDownload { .. } => "cancel_download",
            Command::InstallExtension { .. } => "install_extension",
            Command::RemoveExtension { .. } => "remove_extension",
            Command::CreatePrivateTab { .. } => "create_private_tab",
        }
    }

    /// Commands that must originate from the app UI only (not even the trusted
    /// webview host). These change security/data state (ТЗ §3.3, §5.1).
    pub fn requires_app_ui(&self) -> bool {
        matches!(
            self,
            Command::ToggleProxy { .. }
                | Command::SetAccent { .. }
                | Command::ClearHistory
                | Command::ClearBookmarks
                | Command::CreateDownload { .. }
                | Command::PauseDownload { .. }
                | Command::ResumeDownload { .. }
                | Command::CancelDownload { .. }
                | Command::InstallExtension { .. }
                | Command::RemoveExtension { .. }
        )
    }
}

/// Side panels the UI can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    Bookmarks,
    History,
}

/// Typed events emitted by the backend to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    TabCreated { tab: TabId, url: String },
    TabClosed { tab: TabId },
    TabActivated { tab: TabId },
    NavigationStarted { tab: TabId, url: String },
    NavigationCommitted { tab: TabId, url: String, title: String },
    NavigationFinished { tab: TabId },
    NavigationFailed { tab: TabId, error: String },
    TitleChanged { tab: TabId, title: String },
    FaviconChanged { tab: TabId, url: String },
    DownloadCreated { id: DownloadId, url: String, filename: String },
    DownloadProgress { id: DownloadId, received: u64, total: u64 },
    DownloadCompleted { id: DownloadId, path: String },
    DownloadFailed { id: DownloadId, error: String },
    BookmarksChanged,
    HistoryChanged,
    SearchResults { query: String, count: usize },
    EngineChanged { engine: SearchEngine },
    ProxyChanged { on: bool },
    PermissionRequested { tab: TabId, permission: String },
    ExtensionInstalled { id: ExtensionId, name: String },
    ExtensionRemoved { id: ExtensionId },
}

impl Event {
    pub fn event_name(&self) -> &'static str {
        match self {
            Event::TabCreated { .. } => "tab_created",
            Event::TabClosed { .. } => "tab_closed",
            Event::TabActivated { .. } => "tab_activated",
            Event::NavigationStarted { .. } => "navigation_started",
            Event::NavigationCommitted { .. } => "navigation_committed",
            Event::NavigationFinished { .. } => "navigation_finished",
            Event::NavigationFailed { .. } => "navigation_failed",
            Event::TitleChanged { .. } => "title_changed",
            Event::FaviconChanged { .. } => "favicon_changed",
            Event::DownloadCreated { .. } => "download_created",
            Event::DownloadProgress { .. } => "download_progress",
            Event::DownloadCompleted { .. } => "download_completed",
            Event::DownloadFailed { .. } => "download_failed",
            Event::BookmarksChanged => "bookmarks_changed",
            Event::HistoryChanged => "history_changed",
            Event::SearchResults { .. } => "search_results",
            Event::EngineChanged { .. } => "engine_changed",
            Event::ProxyChanged { .. } => "proxy_changed",
            Event::PermissionRequested { .. } => "permission_requested",
            Event::ExtensionInstalled { .. } => "extension_installed",
            Event::ExtensionRemoved { .. } => "extension_removed",
        }
    }
}

/// Envelope carrying a monotonic sequence so the UI can detect dropped events
/// (ТЗ §3.3: stable event_id + monotonic sequence).
#[derive(Debug, Clone)]
pub struct EventEnvelope {
    pub seq: u64,
    pub event: Event,
}

impl EventEnvelope {
    pub fn new(seq: u64, event: Event) -> Self {
        EventEnvelope { seq, event }
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Command::{}", self.command_name())
    }
}
