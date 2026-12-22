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
