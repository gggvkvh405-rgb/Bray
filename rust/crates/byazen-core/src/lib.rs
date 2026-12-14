//! ByAzen core — engine-agnostic domain models, state machines, and the
//! `BrowserEngine` boundary that the CEF adapter will implement (ТЗ §3.1, §3.4).
//!
//! This crate has **no external dependencies** and **no async runtime** so it
//! compiles and its tests run offline with a plain `cargo test`. It is the
//! verifiable "engine-choice prototype" core: it proves the architecture the
//! chosen engine (CEF — see `docs/rust-port/adr/0001-browser-engine.md`) plugs
//! into, independent of any real browser binary.
//!
//! NOTE: in the audit sandbox there is no Rust toolchain, so this crate could
//! not be compiled here. It is written to compile under stable Rust (edition
//! 2021) with std only. Verify with `cargo test` where `cargo` is available.

pub mod bookmarks;
pub mod engine;
pub mod error;
pub mod history;
pub mod ids;
pub mod profile;
pub mod search;
pub mod tab;
pub mod url;

pub use error::ByazenError;
pub use ids::{
    BookmarkId, BrowserWindowId, CollectionId, DownloadId, ExtensionId, ProfileId, ReminderId,
    TabId,
};
