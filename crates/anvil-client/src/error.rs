//! Typed errors for HTTP requests, SSE streaming, response decoding, and client-side guards.

#[cfg(not(target_arch = "wasm32"))]
use std::error::Error as StdError;

use crate::helpers::parse_leak_hits;

/// Every failure the Anvil client can produce.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    /// The configured server base URL is invalid or includes forbidden components (userinfo, query, fragment).
    #[error("invalid Anvil server URL `{url}`")]
    BadUrl { url: String },
    /// Anvil (or a proxy in front of it) answered with a non-2xx HTTP status.
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    /// Transport failure before a response was received (DNS, connect refused, reset, timeout).
    #[error("network error: {message}")]
    Network { message: String, offline: bool },
    /// Response body exceeded the safety cap or was not valid JSON for the expected schema.
    #[error("decode error: {message}")]
    Decode { message: String },
    /// Client-side precondition failed before sending a request (e.g. protected merge confirmation mismatch).
    #[error("invalid input: {message}")]
    InvalidInput { message: String },
    /// Internal/runtime error on the local client side.
    #[error("local error: {message}")]
    Local { message: String },
}

impl ClientError {
    /// HTTP status code if this is an [`Self::Http`] error.
    #[must_use]
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            Self::BadUrl { .. }
            | Self::Network { .. }
            | Self::Decode { .. }
            | Self::InvalidInput { .. }
            | Self::Local { .. } => None,
        }
    }

    /// True when the server answered `404 Not Found`.
    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self, Self::Http { status: 404, .. })
    }

    /// True when retrying a transient failure (network drop, `429`, `5xx`) can reasonably succeed.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        match self {
            Self::Network { .. } => true,
            Self::Http { status, .. } => *status == 408 || *status == 429 || *status >= 500,
            Self::BadUrl { .. }
            | Self::Decode { .. }
            | Self::InvalidInput { .. }
            | Self::Local { .. } => false,
        }
    }

    /// If this error is a mirror-push secret leak refusal from Anvil, returns the matched leak hits.
    #[must_use]
    pub fn leak_hits(&self) -> Option<Vec<String>> {
        match self {
            Self::Http { message, .. } => parse_leak_hits(message),
            Self::BadUrl { .. }
            | Self::Network { .. }
            | Self::Decode { .. }
            | Self::InvalidInput { .. }
            | Self::Local { .. } => None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<reqwest::Error> for ClientError {
    fn from(err: reqwest::Error) -> Self {
        let offline = looks_offline(&err);
        Self::Network {
            message: err.to_string(),
            offline,
        }
    }
}

/// Heuristic classification for "this device appears offline" (DNS failure / network unreachable / host down).
#[cfg(not(target_arch = "wasm32"))]
fn looks_offline(err: &reqwest::Error) -> bool {
    if err.is_timeout() {
        return false;
    }
    let mut current: Option<&(dyn StdError + 'static)> = Some(err);
    while let Some(source) = current {
        let lower = source.to_string().to_ascii_lowercase();
        if lower.contains("network is unreachable")
            || lower.contains("host is down")
            || lower.contains("no route to host")
            || lower.contains("failed to lookup address")
            || lower.contains("nodename nor servname")
            || lower.contains("temporary failure in name resolution")
        {
            return true;
        }
        current = source.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retryable_and_status_classification_match_http_semantics() {
        let e404 = ClientError::Http {
            status: 404,
            message: "not found".into(),
        };
        assert_eq!(e404.status(), Some(404));
        assert!(e404.is_not_found());
        assert!(!e404.is_retryable());

        let e401 = ClientError::Http {
            status: 401,
            message: "unauthorized".into(),
        };
        assert!(!e401.is_retryable());

        let e429 = ClientError::Http {
            status: 429,
            message: "slow down".into(),
        };
        assert!(e429.is_retryable());

        let e503 = ClientError::Http {
            status: 503,
            message: "unavailable".into(),
        };
        assert!(e503.is_retryable());

        let net = ClientError::Network {
            message: "reset".into(),
            offline: false,
        };
        assert!(net.is_retryable());
        assert_eq!(net.status(), None);
    }

    #[test]
    fn leak_hits_extracts_secret_refusal_reasons() {
        let err = ClientError::Http {
            status: 400,
            message: "mirror push refused — potential secret leak detected: .env; id_rsa".into(),
        };
        assert_eq!(err.leak_hits(), Some(vec![".env".into(), "id_rsa".into()]));

        let other = ClientError::Http {
            status: 400,
            message: "branch not found".into(),
        };
        assert_eq!(other.leak_hits(), None);
    }
}
