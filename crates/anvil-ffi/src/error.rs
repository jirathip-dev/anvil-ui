//! Typed errors exported across `UniFFI` to Swift.

use anvil_client::ClientError;

/// Every error returned by `anvil-ffi` calls and stream subscriptions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    /// Server base URL is invalid or contains forbidden components (userinfo, query, fragment).
    #[error("invalid Anvil server URL `{url}`")]
    BadUrl { url: String },
    /// Non-2xx HTTP response from Anvil.
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    /// Transport failure before a response arrived.
    #[error("network error: {message}")]
    Network { message: String, offline: bool },
    /// Body exceeded safety limit or failed JSON decoding.
    #[error("decode error: {message}")]
    Decode { message: String },
    /// Client-side precondition failed (e.g. protected branch merge confirmation mismatch).
    #[error("invalid input: {message}")]
    InvalidInput { message: String },
    /// Internal bridge or runtime error.
    #[error("local error: {message}")]
    Local { message: String },
}

impl From<ClientError> for FfiError {
    fn from(err: ClientError) -> Self {
        match err {
            ClientError::BadUrl { url } => Self::BadUrl { url },
            ClientError::Http { status, message } => Self::Http { status, message },
            ClientError::Network { message, offline } => Self::Network { message, offline },
            ClientError::Decode { message } => Self::Decode { message },
            ClientError::InvalidInput { message } => Self::InvalidInput { message },
            ClientError::Local { message } => Self::Local { message },
        }
    }
}
