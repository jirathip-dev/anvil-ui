//! Integration tests for `anvil-client`: typed REST endpoints, SSE streaming, capability probing,
//! protected merge/promotion guards, mirror leak refusal, and `AnvilStore` state reduction.
#![allow(clippy::unwrap_used, reason = "integration tests fail loudly")]

mod client_api;
mod fake_server;
mod markdown;
mod reducer;
