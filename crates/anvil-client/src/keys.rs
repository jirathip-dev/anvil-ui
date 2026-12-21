//! Pure keyboard shortcut reducer shared across Web WASM and macOS GPUI.
//!
//! Safety invariant: no shortcut ever executes a merge. Pressing `m` only opens the merge sheet.

use crate::route::{PrTab, Route};

/// Default timeout window in milliseconds for two-key `g <x>` chords.
pub const GO_CHORD_TIMEOUT_MS: u64 = 1_200;

/// Navigation target for `g <x>` shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoTarget {
    Repos,
    Events,
    Prs,
    Issues,
    Code,
    Commits,
    Branches,
    Stats,
}

/// High-level action produced by the keyboard reducer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Help,
    Next,
    Prev,
    Open,
    Search,
    Filter,
    Tab(PrTab),
    FileStep(i8),
    ToggleSplit,
    ToggleFile,
    Comment,
    OpenMergeSheet,
    CycleScheme,
    Escape,
    Submit,
    Go(GoTarget),
}

/// Platform-independent key event fed into [`step`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "models platform keyboard modifier flags plus typing context"
)]
pub struct KeyInput<'a> {
    pub key: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub alt: bool,
    pub typing: bool,
    pub now_ms: u64,
}

/// Pending chord state for multi-key shortcuts (`g ...`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyState {
    pub pending_go: bool,
    pub at_ms: u64,
}

/// Help-sheet table shared by Web and Desktop.
pub const HELP_ENTRIES: [(&str, &str); 16] = [
    ("?", "help"),
    ("g r / g e", "repos / events"),
    (
        "g p / g i / g c / g m / g b / g s",
        "prs / issues / code / commits / branches / stats",
    ),
    ("j / k", "next / previous row"),
    ("o / enter", "open row"),
    ("/ or ⌘k", "search code"),
    ("f", "filter"),
    ("1 2 3", "pr tabs"),
    ("n / p", "next / previous file"),
    ("u", "unified / split"),
    ("x", "collapse file"),
    ("c", "comment"),
    ("⌘enter", "send comment"),
    ("m", "merge sheet"),
    ("t", "cycle scheme"),
    ("esc", "close / blur"),
];

/// Where the Search action (header `/` button, `/` or `⌘k`) should go for the current route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTarget {
    /// Code search is unavailable on this server; do nothing.
    Unavailable,
    /// Already on the full Search page: focus its existing query field instead of opening a
    /// redundant search sheet on top of it.
    FocusPage,
    /// Open the quick-search sheet.
    OpenSheet,
}

/// Resolves the Search action for `route`, shared by Web and Desktop so both surfaces agree.
#[must_use]
pub fn search_target(route: Option<&Route>, supports_browse: bool) -> SearchTarget {
    if !supports_browse {
        SearchTarget::Unavailable
    } else if matches!(route, Some(Route::Search { .. })) {
        SearchTarget::FocusPage
    } else {
        SearchTarget::OpenSheet
    }
}

/// Advances keyboard chord state for one key event.
#[must_use]
pub fn step(
    state: KeyState,
    input: &KeyInput<'_>,
    timeout_ms: u64,
) -> (KeyState, Option<KeyAction>) {
    let reset = KeyState::default();
    if input.key.eq_ignore_ascii_case("escape") {
        return (reset, Some(KeyAction::Escape));
    }
    if (input.ctrl || input.meta) && input.key.eq_ignore_ascii_case("enter") {
        return (reset, Some(KeyAction::Submit));
    }
    if (input.ctrl || input.meta)
        && !input.alt
        && !input.typing
        && input.key.eq_ignore_ascii_case("k")
    {
        return (reset, Some(KeyAction::Search));
    }
    if input.typing || input.ctrl || input.meta || input.alt {
        let next = if state.pending_go { reset } else { state };
        return (next, None);
    }
    if state.pending_go && input.now_ms.saturating_sub(state.at_ms) <= timeout_ms {
        return (reset, go_target(input.key).map(KeyAction::Go));
    }
    if input.key == "g" {
        return (
            KeyState {
                pending_go: true,
                at_ms: input.now_ms,
            },
            None,
        );
    }
    (reset, single_action(input.key))
}

fn go_target(key: &str) -> Option<GoTarget> {
    match key {
        "r" => Some(GoTarget::Repos),
        "e" => Some(GoTarget::Events),
        "p" => Some(GoTarget::Prs),
        "i" => Some(GoTarget::Issues),
        "c" => Some(GoTarget::Code),
        "m" => Some(GoTarget::Commits),
        "b" => Some(GoTarget::Branches),
        "s" => Some(GoTarget::Stats),
        _ => None,
    }
}

fn single_action(key: &str) -> Option<KeyAction> {
    if key.eq_ignore_ascii_case("enter") {
        return Some(KeyAction::Open);
    }
    match key {
        "?" => Some(KeyAction::Help),
        "j" => Some(KeyAction::Next),
        "k" => Some(KeyAction::Prev),
        "o" => Some(KeyAction::Open),
        "/" => Some(KeyAction::Search),
        "f" => Some(KeyAction::Filter),
        "1" => Some(KeyAction::Tab(PrTab::Conversation)),
        "2" => Some(KeyAction::Tab(PrTab::Files)),
        "3" => Some(KeyAction::Tab(PrTab::Checks)),
        "n" => Some(KeyAction::FileStep(1)),
        "p" => Some(KeyAction::FileStep(-1)),
        "u" => Some(KeyAction::ToggleSplit),
        "x" => Some(KeyAction::ToggleFile),
        "c" => Some(KeyAction::Comment),
        "m" => Some(KeyAction::OpenMergeSheet),
        "t" => Some(KeyAction::CycleScheme),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{SearchTarget, search_target};
    use crate::route::Route;

    #[test]
    fn search_on_search_page_focuses_existing_field() {
        let page = Route::Search {
            repo: Some("acme/api".to_owned()),
            query: "fn main".to_owned(),
        };
        assert_eq!(search_target(Some(&page), true), SearchTarget::FocusPage);
        let global = Route::Search {
            repo: None,
            query: String::new(),
        };
        assert_eq!(search_target(Some(&global), true), SearchTarget::FocusPage);
    }

    #[test]
    fn search_elsewhere_opens_sheet_and_is_inert_without_browse() {
        assert_eq!(
            search_target(Some(&Route::Repos), true),
            SearchTarget::OpenSheet
        );
        assert_eq!(search_target(None, true), SearchTarget::OpenSheet);
        let page = Route::Search {
            repo: None,
            query: String::new(),
        };
        assert_eq!(search_target(Some(&page), false), SearchTarget::Unavailable);
        assert_eq!(
            search_target(Some(&Route::Repos), false),
            SearchTarget::Unavailable
        );
    }
}
