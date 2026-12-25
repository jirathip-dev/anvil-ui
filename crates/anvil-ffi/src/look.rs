use anvil_client::{CheckRun, ForgeEvent, Route, look};

use crate::helpers::core_event;
use crate::models::{FfiCheckRun, FfiForgeEvent};

/// What a state color means. Amber is reserved for `NeedsYou`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTone {
    Quiet,
    Open,
    Checking,
    Passed,
    Failed,
    NeedsYou,
}

impl From<look::Tone> for FfiTone {
    fn from(tone: look::Tone) -> Self {
        match tone {
            look::Tone::Quiet => Self::Quiet,
            look::Tone::Open => Self::Open,
            look::Tone::Checking => Self::Checking,
            look::Tone::Passed => Self::Passed,
            look::Tone::Failed => Self::Failed,
            look::Tone::NeedsYou => Self::NeedsYou,
        }
    }
}

/// One state as an SF Symbol. `label` is always spoken; `words` also stay on screen.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiMark {
    pub symbol: String,
    pub tone: FfiTone,
    pub label: String,
    pub words: Option<String>,
}

impl From<look::Mark> for FfiMark {
    fn from(mark: look::Mark) -> Self {
        Self {
            symbol: anvil_client::icons::sf_symbol(mark.icon).to_owned(),
            tone: mark.tone.into(),
            label: mark.label,
            words: mark.words,
        }
    }
}

/// One Activity row, with the page that shows the rest of it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiActivityRow {
    pub mark: FfiMark,
    pub text: String,
    pub actor: Option<String>,
    pub issue: Option<u64>,
    pub pull: Option<u64>,
    pub commit: Option<String>,
}

/// Describes an Activity row with the same rules as web and GPUI.
#[uniffi::export]
#[must_use]
pub fn activity_row(event: FfiForgeEvent, can_browse: bool) -> FfiActivityRow {
    let row = look::event_row(&core_event(event), can_browse);
    let (issue, pull, commit) = match row.target {
        Some(Route::IssueDetail { number, .. }) => (Some(number), None, None),
        Some(Route::PrDetail { number, .. }) => (None, Some(number), None),
        Some(Route::Commit { sha, .. }) => (None, None, Some(sha)),
        _ => (None, None, None),
    };
    FfiActivityRow {
        mark: row.mark.into(),
        text: row.text,
        actor: row.actor,
        issue,
        pull,
        commit,
    }
}

/// Mark for a pull request's display state.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn pull_mark(state: String) -> FfiMark {
    look::pull_mark(&state).into()
}

/// Mark for an issue's state.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn issue_mark(state: String) -> FfiMark {
    look::issue_mark(&state).into()
}

fn core_runs(runs: Vec<FfiCheckRun>) -> Vec<CheckRun> {
    runs.into_iter().map(Into::into).collect()
}

/// Mark for a head commit's checks, or `None` when it has none.
#[uniffi::export]
#[must_use]
pub fn checks_mark(runs: Vec<FfiCheckRun>) -> Option<FfiMark> {
    look::checks_mark(&core_runs(runs)).map(Into::into)
}

/// Tone of the check evidence for a commit. `None` means that it could not be loaded.
#[uniffi::export]
#[must_use]
pub fn checks_tone(runs: Option<Vec<FfiCheckRun>>) -> FfiTone {
    look::checks_tone(runs.map(core_runs).as_deref()).into()
}

/// Tone of a state that is written out as a word on a detail page.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn state_tone(state: String) -> FfiTone {
    look::state_tone(&state).into()
}

/// Who opened issue `number`, for its detail page.
#[uniffi::export]
#[must_use]
pub fn issue_opener(events: Vec<FfiForgeEvent>, number: u64) -> Option<String> {
    let events: Vec<ForgeEvent> = events.into_iter().map(core_event).collect();
    look::issue_opener(&events, number)
}

/// One layer of a soft surface, in the units and order of a CSS `box-shadow`.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct FfiShadow {
    pub inset: bool,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub rgb: u32,
    pub opacity: f32,
}

impl From<&look::Shadow> for FfiShadow {
    fn from(layer: &look::Shadow) -> Self {
        Self {
            inset: layer.inset,
            y: layer.y,
            blur: layer.blur,
            spread: layer.spread,
            rgb: layer.color.rgb,
            opacity: f32::from(layer.color.alpha) / 255.0,
        }
    }
}

/// Shadows of a card or a sunken field.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct FfiDepth {
    pub raised: Vec<FfiShadow>,
    pub sunk: Vec<FfiShadow>,
    pub card_radius: f32,
    pub control_radius: f32,
}

/// Depth and corner sizes shared with web and GPUI.
#[uniffi::export]
#[must_use]
pub fn surface_depth(dark: bool) -> FfiDepth {
    let layers = |all: &[look::Shadow]| all.iter().map(Into::into).collect();
    FfiDepth {
        raised: layers(look::raised(dark)),
        sunk: layers(look::sunk(dark)),
        card_radius: look::CARD_RADIUS,
        control_radius: look::CONTROL_RADIUS,
    }
}
