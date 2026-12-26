use crate::icons::Icon;
use crate::theme::{Palette, RgbaColor};
use crate::{CheckClass, CheckRun, ForgeEvent, Route, classify_check_state, describe_event};

/// What a state color means. Amber is reserved for [`Tone::NeedsYou`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Open,
    Checking,
    Passed,
    Failed,
    NeedsYou,
}

impl Tone {
    pub const ALL: [Self; 6] = [
        Self::Quiet,
        Self::Open,
        Self::Checking,
        Self::Passed,
        Self::Failed,
        Self::NeedsYou,
    ];

    /// Class name in `dist/@/app.css`.
    #[must_use]
    pub const fn css_class(self) -> &'static str {
        match self {
            Self::Quiet => "st-quiet",
            Self::Open => "st-open",
            Self::Checking => "st-check",
            Self::Passed => "st-done",
            Self::Failed => "st-fail",
            Self::NeedsYou => "st-need",
        }
    }
}

impl From<CheckClass> for Tone {
    fn from(class: CheckClass) -> Self {
        match class {
            CheckClass::Ok => Self::Passed,
            CheckClass::Warn => Self::Checking,
            CheckClass::Bad => Self::Failed,
            CheckClass::Other => Self::Quiet,
        }
    }
}

impl Palette {
    /// The one color for a state on every surface.
    #[must_use]
    pub const fn tone(&self, tone: Tone) -> RgbaColor {
        match tone {
            Tone::Quiet => self.mute,
            Tone::Open => self.open,
            Tone::Checking => self.checking,
            Tone::Passed => self.ok,
            Tone::Failed => self.bad,
            Tone::NeedsYou => self.needs_you,
        }
    }
}

/// One state as an icon. `label` is always spoken and shown as a tooltip; `words` also stay on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub icon: Icon,
    pub tone: Tone,
    pub label: String,
    pub words: Option<String>,
}

impl Mark {
    fn icon_only(icon: Icon, tone: Tone, label: &str) -> Self {
        Self {
            icon,
            tone,
            label: label.to_owned(),
            words: None,
        }
    }

    fn with_words(icon: Icon, tone: Tone, label: &str, words: &str) -> Self {
        Self {
            words: Some(words.to_owned()),
            ..Self::icon_only(icon, tone, label)
        }
    }

    fn unknown(text: &str) -> Self {
        let text = text.trim();
        let text = if text.is_empty() { "Unknown" } else { text };
        Self::with_words(Icon::Dot, Tone::Quiet, text, text)
    }
}

/// Mark for a pull request's display state.
#[must_use]
pub fn pull_mark(state: &str) -> Mark {
    match state {
        "open" => Mark::icon_only(Icon::Pull, Tone::Open, "Open"),
        "draft" => Mark::icon_only(Icon::Pull, Tone::Quiet, "Draft"),
        "merged" => Mark::icon_only(Icon::Merge, Tone::Passed, "Merged"),
        "closed" => Mark::with_words(Icon::PullClosed, Tone::Failed, "Closed", "Closed"),
        other => Mark::unknown(other),
    }
}

/// Tone of a state that is written out as a word on a detail page.
#[must_use]
pub fn state_tone(state: &str) -> Tone {
    match state {
        "open" | "draft" | "merged" | "closed" => pull_mark(state).tone,
        other => classify_check_state(other).into(),
    }
}

/// Tone of the check evidence for a commit. `None` means that it could not be loaded.
#[must_use]
pub fn checks_tone(runs: Option<&[CheckRun]>) -> Tone {
    runs.map_or(Tone::Failed, |runs| {
        crate::presentation::check_tone(Some(runs)).into()
    })
}

/// Mark for an issue's state.
#[must_use]
pub fn issue_mark(state: &str) -> Mark {
    match state {
        "open" => Mark::icon_only(Icon::Issue, Tone::Quiet, "Open"),
        "closed" => Mark::icon_only(Icon::Passed, Tone::Passed, "Closed"),
        other => Mark::unknown(other),
    }
}

/// Mark for a head commit's checks, or `None` when it has none.
#[must_use]
pub fn checks_mark(runs: &[CheckRun]) -> Option<Mark> {
    if runs.is_empty() {
        return None;
    }
    let caption = crate::presentation::check_caption(runs);
    Some(match crate::presentation::check_tone(Some(runs)) {
        CheckClass::Bad => failed_mark(&caption),
        CheckClass::Warn => Mark::icon_only(Icon::Checking, Tone::Checking, "Checks running"),
        CheckClass::Ok => Mark::icon_only(Icon::Passed, Tone::Passed, "Checks passed"),
        CheckClass::Other => unknown_checks(runs, &caption),
    })
}

fn failed_mark(caption: &str) -> Mark {
    Mark::with_words(Icon::Failed, Tone::Failed, "Checks failed", caption)
}

/// Mark for `count` failed checks on a head commit.
#[must_use]
pub fn failed_checks_mark(count: u64) -> Mark {
    failed_mark(&format!("{count} failed"))
}

fn unknown_checks(runs: &[CheckRun], caption: &str) -> Mark {
    let mut states = runs
        .iter()
        .map(|run| run.state.trim())
        .filter(|state| classify_check_state(state) == CheckClass::Other);
    let first = states.next().unwrap_or_default();
    if states.all(|state| state == first) {
        Mark::unknown(first)
    } else {
        Mark::unknown(caption)
    }
}

/// One Activity row. `actor` is set unless the page that it opens names the actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRow {
    pub mark: Mark,
    pub text: String,
    pub actor: Option<String>,
    pub target: Option<Route>,
}

/// Describes an Activity row: its icon, its text and the page that holds the rest.
#[must_use]
pub fn event_row(ev: &ForgeEvent, can_browse: bool) -> EventRow {
    let desc = describe_event(ev);
    let text = match desc.check_class {
        Some(CheckClass::Ok | CheckClass::Warn) => event_field(ev, "name").to_owned(),
        _ => desc.detail,
    };
    let target = desc
        .target
        .or_else(|| check_commit(ev).filter(|_| can_browse));
    let on_page = target.is_some() && page_names_actor(&ev.kind);
    let actor = (!on_page && !ev.actor.is_empty()).then(|| ev.actor.clone());
    EventRow {
        mark: event_mark(ev),
        text,
        actor,
        target,
    }
}

fn page_names_actor(kind: &str) -> bool {
    matches!(
        kind,
        "pr.opened"
            | "pr.synchronize"
            | "pr.merged"
            | "pr.commented"
            | "issue.opened"
            | "issue.commented"
    )
}

fn event_field<'a>(ev: &'a ForgeEvent, key: &str) -> &'a str {
    ev.data
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

fn check_commit(ev: &ForgeEvent) -> Option<Route> {
    let sha = event_field(ev, "sha").trim();
    (ev.kind == "check.updated" && !sha.is_empty()).then(|| Route::Commit {
        repo: ev.repo.clone(),
        sha: sha.to_owned(),
    })
}

fn event_mark(ev: &ForgeEvent) -> Mark {
    let quiet = |icon, label: &str| Mark::icon_only(icon, Tone::Quiet, label);
    let rare = |icon, label: &str, words: &str| Mark::with_words(icon, Tone::Quiet, label, words);
    match ev.kind.as_str() {
        "pr.opened" => Mark::icon_only(Icon::Pull, Tone::Open, "Pull request opened"),
        "pr.merged" => Mark::icon_only(Icon::Merge, Tone::Passed, "Pull request merged"),
        "pr.closed" => Mark::with_words(
            Icon::PullClosed,
            Tone::Failed,
            "Pull request closed",
            "Closed",
        ),
        "pr.reopened" => {
            Mark::with_words(Icon::Pull, Tone::Open, "Pull request reopened", "Reopened")
        }
        "pr.synchronize" => quiet(Icon::Commit, "New commits pushed"),
        "pr.commented" => quiet(Icon::Comment, "Comment on a pull request"),
        "pr.edited" => rare(Icon::Edit, "Pull request edited", "Edited"),
        "issue.opened" => quiet(Icon::Issue, "Issue opened"),
        "issue.updated" => match event_field(ev, "state") {
            "closed" => Mark::icon_only(Icon::Passed, Tone::Passed, "Issue closed"),
            _ => quiet(Icon::Issue, "Issue updated"),
        },
        "issue.commented" => quiet(Icon::Comment, "Comment on an issue"),
        "check.updated" => check_event_mark(event_field(ev, "state")),
        "repo.created" => rare(Icon::Repo, "Repository created", "Created"),
        "repo.mirrored" => rare(Icon::Refresh, "Repository mirrored", "Mirrored"),
        "repo.protection" => rare(
            Icon::Settings,
            "Branch protection changed",
            "Protection changed",
        ),
        "repo.owner_token_rotated" => {
            rare(Icon::Settings, "Owner token changed", "Owner token changed")
        }
        other => Mark::unknown(other),
    }
}

fn check_event_mark(state: &str) -> Mark {
    match classify_check_state(state) {
        CheckClass::Bad => Mark::icon_only(Icon::Failed, Tone::Failed, "Check failed"),
        CheckClass::Warn => Mark::icon_only(Icon::Checking, Tone::Checking, "Check running"),
        CheckClass::Ok => Mark::icon_only(Icon::Passed, Tone::Passed, "Check passed"),
        CheckClass::Other => {
            Mark::icon_only(Icon::Dot, Tone::Quiet, &format!("Check {}", state.trim()))
        }
    }
}

/// Who opened issue `number`, for its detail page.
#[must_use]
pub fn issue_opener(events: &[ForgeEvent], number: u64) -> Option<String> {
    events
        .iter()
        .filter(|ev| ev.kind == "issue.opened" && !ev.actor.is_empty())
        .find(|ev| ev.data.get("number").and_then(serde_json::Value::as_u64) == Some(number))
        .map(|ev| ev.actor.clone())
}

/// One layer of a soft surface, in the units and order of a CSS `box-shadow`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub inset: bool,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: RgbaColor,
}

const fn shadow(inset: bool, y: f32, blur: f32, spread: f32, color: RgbaColor) -> Shadow {
    Shadow {
        inset,
        y,
        blur,
        spread,
        color,
    }
}

const BLACK: u32 = 0x00_00_00;
const WHITE: u32 = 0xff_ff_ff;
const WARM: u32 = 0x3c_2d_1e;

const RAISED_DARK: [Shadow; 3] = [
    shadow(true, 1.0, 0.0, 0.0, RgbaColor::rgba(WHITE, 0x13)),
    shadow(false, 1.0, 2.0, 0.0, RgbaColor::rgba(BLACK, 0x80)),
    shadow(false, 10.0, 28.0, -8.0, RgbaColor::rgba(BLACK, 0xa6)),
];
const RAISED_LIGHT: [Shadow; 4] = [
    shadow(true, 1.0, 0.0, 0.0, RgbaColor::rgb(WHITE)),
    shadow(false, 0.0, 0.0, 1.0, RgbaColor::rgba(BLACK, 0x0a)),
    shadow(false, 1.0, 2.0, 0.0, RgbaColor::rgba(WARM, 0x12)),
    shadow(false, 12.0, 28.0, -10.0, RgbaColor::rgba(WARM, 0x2e)),
];
const SUNK_DARK: [Shadow; 2] = [
    shadow(true, 2.0, 5.0, 0.0, RgbaColor::rgba(BLACK, 0x73)),
    shadow(true, -1.0, 0.0, 0.0, RgbaColor::rgba(WHITE, 0x0d)),
];
const SUNK_LIGHT: [Shadow; 1] = [shadow(true, 1.0, 4.0, 0.0, RgbaColor::rgba(WARM, 0x1f))];

/// Shadows of a card, button or floating bar.
#[must_use]
pub const fn raised(dark: bool) -> &'static [Shadow] {
    if dark { &RAISED_DARK } else { &RAISED_LIGHT }
}

/// Shadows of a field that is sunk into the page.
#[must_use]
pub const fn sunk(dark: bool) -> &'static [Shadow] {
    if dark { &SUNK_DARK } else { &SUNK_LIGHT }
}

/// Corner radius of a card.
pub const CARD_RADIUS: f32 = 20.0;
/// Corner radius of a button or a field.
pub const CONTROL_RADIUS: f32 = 13.0;

fn box_shadow(layers: &[Shadow]) -> String {
    let css = |layer: &Shadow| {
        let inset = if layer.inset { "inset " } else { "" };
        let (y, blur, spread) = (layer.y, layer.blur, layer.spread);
        format!(
            "{inset}0 {y}px {blur}px {spread}px {}",
            layer.color.to_css()
        )
    };
    layers.iter().map(css).collect::<Vec<_>>().join(",")
}

pub(crate) fn depth_css(dark: bool) -> [(&'static str, String); 2] {
    [
        ("--raised", box_shadow(raised(dark))),
        ("--sunk", box_shadow(sunk(dark))),
    ]
}

const TAB_BAR_STEP: f64 = 6.0;
const TAB_BAR_TOP: f64 = 40.0;

/// Floating tab bar: small while scrolling down, full size again while scrolling up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TabBar {
    pub small: bool,
    pub under: bool,
    last: f64,
}

impl TabBar {
    /// Follows a scroll to `offset` out of `max`. Bounces past either end are ignored.
    #[must_use]
    pub fn scrolled(self, offset: f64, max: f64) -> Self {
        let y = offset.clamp(0.0, max.max(0.0));
        let under = y > 4.0;
        if y <= TAB_BAR_TOP {
            return Self {
                small: false,
                under,
                last: y,
            };
        }
        if (y - self.last).abs() < TAB_BAR_STEP {
            return Self { under, ..self };
        }
        Self {
            small: y > self.last,
            under,
            last: y,
        }
    }
}

#[cfg(test)]
mod tests;
