use anvil_client::look::{self, Mark, Tone};
use anvil_client::presentation::{STALE_SECONDS, check_active};
use anvil_client::{CheckRun, ConnectionState};
use leptos::prelude::*;

use crate::components::icon;
use crate::state::AppCtx;

/// One state as a colored icon with a spoken label and a tooltip.
pub fn mark_icon(mark: &Mark, running: Signal<bool>) -> AnyView {
    let class = format!("state {}", mark.tone.css_class());
    let label = mark.label.clone();
    view! {
        <span class=class class:go=running role="img" aria-label=label.clone() title=label>{icon(mark.icon)}</span>
    }
    .into_any()
}

/// The words of a rare or failed state.
pub fn mark_words(mark: &Mark) -> Option<AnyView> {
    let class = mark.tone.css_class();
    let words = mark.words.clone()?;
    Some(view! { <span class=class>{words}</span> }.into_any())
}

fn running(runs: &[CheckRun]) -> Signal<bool> {
    let now = crate::browser::now_secs();
    let latest = runs
        .iter()
        .filter(|run| check_active(run, true, now))
        .max_by_key(|run| run.updated_at)
        .cloned();
    let (Some(ctx), Some(latest)) = (use_context::<AppCtx>(), latest) else {
        return false.into();
    };
    let expired = RwSignal::new(false);
    let seconds = STALE_SECONDS + 1 - now.saturating_sub(latest.updated_at);
    let ms = u64::try_from(seconds).unwrap_or_default() * 1000;
    let _expiry = StoredValue::new_local(crate::browser::set_timeout(ms, move || {
        expired.try_set(true);
    }));
    Signal::derive(move || {
        let live = ctx.conn.get() == ConnectionState::Live;
        !expired.get() && check_active(&latest, live, crate::browser::now_secs())
    })
}

/// Moving bars beside checks that are running now.
#[component]
pub fn Working(runs: Vec<CheckRun>) -> impl IntoView {
    let running = running(&runs);
    move || {
        running.get().then(|| view! {
            <span class="working" title="Checks running" role="img" aria-label="Checks running"><i></i><i></i><i></i></span>
        })
    }
}

/// A pull request or issue in a list: its state on the left, its checks and age on the right. A long `repo` is cut, the number never is.
#[component]
pub fn WorkRow(
    href: String,
    mark: Mark,
    #[prop(optional, into)] repo: Option<String>,
    number: u64,
    title: String,
    age: String,
    #[prop(default = Vec::new())] checks: Vec<CheckRun>,
    #[prop(optional)] checks_mark: Option<Mark>,
    #[prop(optional)] open: bool,
    children: Children,
) -> impl IntoView {
    let checks_mark = checks_mark.or_else(|| look::checks_mark(&checks));
    let moving = if open { running(&checks) } else { false.into() };
    view! {
        <a class="row work" href=href title=title.clone()>
            <span class="slot">{mark_icon(&mark, false.into())}</span>
            <span class="main">
                <span class="work-title"><b>{repo.map(|repo| view! { <span class="clip" title=repo.clone()>{repo.clone()}</span> })}<span>{format!("#{number}")}</span></b><span class="clip">{title.clone()}</span></span>
                <span class="facts">
                    {mark_words(&mark)}
                    {checks_mark.as_ref().and_then(mark_words)}
                    {children()}
                </span>
            </span>
            <span class="state-end">
                {checks_mark.as_ref().map(|mark| mark_icon(mark, moving))}
                <span class="age">{age}</span>
            </span>
        </a>
    }
}

/// A state written as a word, for detail pages.
#[component]
pub fn StateTag(
    #[prop(into)] state: String,
    #[prop(optional, into)] tone: Option<Tone>,
) -> impl IntoView {
    let tone = tone.unwrap_or_else(|| look::state_tone(&state));
    view! { <span class=format!("tag {}", tone.css_class())>{state}</span> }
}
