use anvil_client::look::{Tone, checks_tone};
use anvil_client::presentation::check_note;
use anvil_client::{
    AppState, CheckRun, ClientError, CreatePrRequest, Loadable, PR_TIMELINE_EVENT_LIMIT,
    PrTimelineEntry, PullRequest, UpdatePrRequest,
};

use super::controller::{BusyAction, UiState};
use super::route::Route;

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

    pub(crate) fn branch_draft_locked(&self, key: &str) -> bool {
        self.busy == Some(BusyAction::PullSave)
            && PrDraftKeys::current(self)
                .is_some_and(|keys| keys.number.is_none() && (key == keys.head || key == keys.base))
    }

    pub(crate) fn discard_unchanged_pr_edit(&mut self, keys: &PrDraftKeys) {
        for (draft, opened) in keys.edit_fields() {
            if !self.edited(draft, opened) {
                self.clear_draft(draft);
                self.clear_draft(opened);
            }
        }
    }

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChecksView<'a> {
    Loading,
    Unavailable(&'a str),
    Ready(&'a [CheckRun]),
}

impl<'a> ChecksView<'a> {
    pub(crate) fn of(entry: Option<&'a Loadable<Vec<CheckRun>>>) -> Self {
        let Some(entry) = entry else {
            return Self::Loading;
        };
        match (entry.data.as_deref(), entry.error.as_deref()) {
            (Some(runs), None) => Self::Ready(runs),
            (_, Some(error)) if !entry.loading => Self::Unavailable(error),
            _ => Self::Loading,
        }
    }

    pub(crate) const fn runs(self) -> Option<&'a [CheckRun]> {
        match self {
            Self::Ready(runs) => Some(runs),
            Self::Loading | Self::Unavailable(_) => None,
        }
    }

    pub(crate) fn evidence(self) -> (Tone, String) {
        if self == Self::Loading {
            return (Tone::Quiet, "loading checks…".to_owned());
        }
        (checks_tone(self.runs()), check_note(self.runs()))
    }
}

pub(crate) fn pr_timeline_entries(state: &AppState, pr: &PullRequest) -> Vec<PrTimelineEntry> {
    state
        .events_for(Some(&pr.repo), PR_TIMELINE_EVENT_LIMIT)
        .and_then(|events| events.data.as_deref())
        .map_or_default(|events| anvil_client::pr_timeline(events, pr))
}
