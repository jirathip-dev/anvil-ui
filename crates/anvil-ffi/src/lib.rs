//! `UniFFI` `0.33.0` Swift 6 bridge over [`anvil_client`] for thin native Apple Anvil UI views.
//!
//! - [`client::AnvilFfiClient`]: typed async actions over Anvil's `/api/v1` REST/SSE API,
//!   backed by [`anvil_client::AnvilStore`] and a dedicated tokio runtime.
//! - [`models`]: `UniFFI` records and enums for repos, code browse, commits, compares, search,
//!   code stats, issues, PRs, unified diffs, checks, branch protection, mirrors, and snapshots.
//! - [`stream`]: foreign listener traits (`AnvilEventListener`, `StateObserver`, `PromoteListener`)
//!   and non-blocking [`stream::StreamSubscription`] handles.
//! - [`helpers`]: pure diff parsing, split-row pairing, inline comment grouping, check sorting,
//!   merge-base protection, and settings list helpers.

uniffi::setup_scaffolding!();

pub mod client;
pub mod error;
pub mod helpers;
pub mod markdown;
pub mod models;
pub mod stream;

mod runtime;

pub use client::AnvilFfiClient;
pub use error::FfiError;
pub use models::{FfiAppSnapshot, FfiConnectionState, FfiStreamUpdate};
pub use stream::{AnvilEventListener, PromoteListener, StateObserver, StreamSubscription};

/// Crate version exported so Swift can verify its bindings match the linked Rust library.
#[uniffi::export]
#[must_use]
pub fn ffi_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
