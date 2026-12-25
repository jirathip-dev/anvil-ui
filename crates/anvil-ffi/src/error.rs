use anvil_client::ClientError;

/// Every error returned by `anvil-ffi` calls and stream subscriptions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("invalid Anvil server URL `{url}`")]
    BadUrl { url: String },
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("network error: {message}")]
    Network { message: String, offline: bool },
    #[error("decode error: {message}")]
    Decode { message: String },
    #[error("invalid input: {message}")]
    InvalidInput { message: String },
    #[error("local error: {message}")]
    Local { message: String },
    #[error("{message}")]
    HeadChanged { message: String },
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
            ClientError::HeadChanged => Self::HeadChanged {
                message: err.to_string(),
            },
        }
    }
}
