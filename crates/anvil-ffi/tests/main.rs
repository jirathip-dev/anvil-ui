//! Integration tests for `anvil-ffi`: workspace lint parity, `UniFFI` helper exports,
//! async client roundtrips, protected merge guards, SSE listener gating, and state observers.
#![allow(clippy::unwrap_used, reason = "integration tests fail loudly")]

mod ffi_roundtrip;
mod lints;
