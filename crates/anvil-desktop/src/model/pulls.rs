//! Desktop PR state: sheet draft keys and lifecycle, and head-commit check evidence.
//! Validation and presentation text stay in `anvil_client`.
use anvil_client::{
    AppState, CheckRun, ClientError, CreatePrRequest, Loadable, PR_TIMELINE_EVENT_LIMIT,
    PrTimelineEntry, PullRequest, UpdatePrRequest,
};

use super::controller::UiState;
use super::route::Route;

/// Draft keys for one PR sheet, scoped by server, repo and PR so drafts never cross servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PrDraftKeys {
    pub server: String,
    pub repo: String,
    pub number: Option<u64>,
    pub title: String,
    pub body: String,
    pub issue: String,
    pub head: String,
    pub base: String,
    opened_title: String,
    opened_body: String,
}

impl PrDraftKeys {
    pub(crate) fn new(server: &str, repo: &str, number: Option<u64>) -> Self {
        let prefix = number.map_or_else(
            || format!("new-pr:{server}:{repo}"),
            |n| format!("edit-pr:{server}:{repo}:{n}"),
        );
        let key = |field: &str| format!("{prefix}:{field}");
        Self {
            server: server.to_owned(),
            repo: repo.to_owned(),
            number,
            title: key("title"),
            body: key("body"),
            issue: key("issue"),
            head: key("head"),
            base: key("base"),
            opened_title: key("opened-title"),
            opened_body: key("opened-body"),
        }
    }

    /// Keys for the PR list or detail route on the active server.
    pub(crate) fn current(ui: &UiState) -> Option<Self> {
        let (repo, number) = match ui.route() {
            Route::Prs { repo, .. } => (repo, None),
            Route::PrDetail { repo, number, .. } => (repo, Some(*number)),
            _ => return None,
        };
        Some(Self::new(ui.effective_server_url(), repo, number))
    }

    fn edit_fields(&self) -> [(&str, &str); 2] {
        [
            (&self.title, &self.opened_title),
            (&self.body, &self.opened_body),
        ]
    }

    /// Every key the sheet may submit, so a successful save can clear what it sent.
    pub(crate) fn submitted(&self) -> [&String; 7] {
        [
            &self.title,
            &self.body,
            &self.issue,
            &self.head,
            &self.base,
            &self.opened_title,
            &self.opened_body,
        ]
    }
}

impl UiState {
    fn edited(&self, draft: &str, opened: &str) -> bool {
        self.drafts
            .get(draft)
            .is_some_and(|value| self.drafts.get(opened) != Some(value))
    }

    /// Show the PR's current title and body, keeping only fields the operator changed.
    pub(crate) fn open_pr_edit(&mut self, keys: &PrDraftKeys, title: &str, body: &str) {
        for ((draft, opened), value) in keys.edit_fields().into_iter().zip([title, body]) {
            if !self.edited(draft, opened) {
                self.set_draft(draft, value.to_owned());
                self.set_draft(opened, value.to_owned());
            } else if !self.drafts.contains_key(opened) {
                self.set_draft(opened, value.to_owned());
            }
        }
    }

    /// Drop prefilled values the operator never changed, so a later open shows fresh data.
    pub(crate) fn discard_unchanged_pr_edit(&mut self, keys: &PrDraftKeys) {
        for (draft, opened) in keys.edit_fields() {
            if !self.edited(draft, opened) {
                self.clear_draft(draft);
                self.clear_draft(opened);
            }
        }
    }

    /// The shared client decides validity and which fields changed.
    pub(crate) fn pr_edit_request(
        &self,
        keys: &PrDraftKeys,
    ) -> Result<UpdatePrRequest, ClientError> {
        UpdatePrRequest::from_edits(
            self.draft(&keys.opened_title),
            self.draft(&keys.opened_body),
            self.draft(&keys.title),
            self.draft(&keys.body),
        )
    }

    pub(crate) fn pr_create_request(
        &self,
        keys: &PrDraftKeys,
    ) -> Result<CreatePrRequest, ClientError> {
        CreatePrRequest::from_fields(
            self.draft(&keys.head),
            self.draft(&keys.base),
            self.draft(&keys.title),
            self.draft(&keys.body),
            self.draft(&keys.issue),
        )
    }
}

/// Check evidence for a head commit. Failed or stale requests are never shown as "no checks".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChecksView<'a> {
    Loading,
    Unavailable(Option<&'a str>),
    Ready(&'a [CheckRun]),
}

impl<'a> ChecksView<'a> {
    pub(crate) fn of(entry: Option<&'a Loadable<Vec<CheckRun>>>) -> Self {
        let Some(entry) = entry else {
            return Self::Loading;
        };
        match entry.data.as_deref() {
            Some(runs) if entry.error.is_none() && !entry.stale => Self::Ready(runs),
            _ if entry.loading || (entry.data.is_none() && entry.error.is_none()) => Self::Loading,
            _ => Self::Unavailable(entry.error.as_deref()),
        }
    }

    pub(crate) const fn runs(self) -> Option<&'a [CheckRun]> {
        match self {
            Self::Ready(runs) => Some(runs),
            Self::Loading | Self::Unavailable(_) => None,
        }
    }
}

/// Timeline entries from the same events cache key the PR detail fetch fills.
pub(crate) fn pr_timeline_entries(state: &AppState, pr: &PullRequest) -> Vec<PrTimelineEntry> {
    state
        .events_for(Some(&pr.repo), PR_TIMELINE_EVENT_LIMIT)
        .and_then(|events| events.data.as_deref())
        .map_or_default(|events| anvil_client::pr_timeline(events, pr))
}
