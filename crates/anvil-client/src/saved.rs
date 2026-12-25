use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::http::AnvilClient;
use crate::models::{Capabilities, RepoInfo};

/// Shown beside a repo list that was saved earlier and is not confirmed by the server yet.
pub const SAVED_LIST_NOTE: &str = "Last known list. It may be out of date.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SavedSupport {
    features: Vec<String>,
    listed: bool,
}

/// What one server last answered, kept on the device so the next start is not empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedServer {
    server: String,
    /// Repositories in the server's order; `None` if only the support is known.
    pub repos: Option<Vec<RepoInfo>>,
    /// Newest event timestamp per repository, so the saved list keeps its order.
    pub activity: BTreeMap<String, i64>,
    support: Option<SavedSupport>,
}

impl SavedServer {
    /// Collects what `client`'s server answered; `support` is `None` until a check has settled.
    #[must_use]
    pub fn new(
        client: &AnvilClient,
        repos: Option<Vec<RepoInfo>>,
        activity: BTreeMap<String, i64>,
        support: Option<&Capabilities>,
    ) -> Self {
        Self {
            server: client.base_url().to_owned(),
            repos,
            activity,
            support: support.map(|caps| SavedSupport {
                features: caps.list(),
                listed: caps.is_listed(),
            }),
        }
    }

    /// Text to store on the device; `None` if nothing is known yet.
    #[must_use]
    pub fn encode(&self) -> Option<String> {
        if self.repos.is_none() && self.support.is_none() {
            return None;
        }
        serde_json::to_string(self).ok()
    }

    /// Reads stored text; `None` if it is unreadable or belongs to another server than `client`'s.
    #[must_use]
    pub fn decode(raw: &str, client: &AnvilClient) -> Option<Self> {
        serde_json::from_str::<Self>(raw)
            .ok()
            .filter(|saved| saved.server == client.base_url())
    }

    /// Feature support the server last confirmed.
    #[must_use]
    pub fn capabilities(&self) -> Option<Capabilities> {
        let known = self.support.as_ref()?;
        Some(Capabilities::new(
            known.features.iter().cloned(),
            known.listed,
        ))
    }
}
