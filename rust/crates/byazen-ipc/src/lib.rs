//! Typed, versioned, sender-validated IPC contract between the local UI and the
//! Rust backend (ТЗ §3.3).
//!
//! Design rules enforced here:
//! - Every command/event has a stable `PROTOCOL_VERSION` and a `command_name`/
//!   `event_name` discriminant for telemetry and compile-time schema checks.
//! - The source of every command is validated. A random website (inside a browser
//!   page) is **denied** all native commands; trusted webview/app UI may issue
//!   most commands, but destructive/security commands require the app UI origin.
//! - Payloads are redacted before they ever reach a log (ТЗ §5: no secrets/URL
//!   query params/paths in logs).
//!
//! No (de)serialization framework is used in the prototype (keeps it dependency-
//! free and offline-buildable); the real transport encodes these exact types as
//! versioned JSON/CBOR. See `docs/rust-port/architecture.md`.

pub mod policy;
pub mod protocol;

pub use policy::{dispatch, redact_command, redact_event, validate_sender, IpcError};
pub use protocol::{
    Command, Event, EventEnvelope, PanelKind, PROTOCOL_VERSION, SenderOrigin,
};
