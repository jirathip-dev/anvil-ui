use anvil_client::look::pull_mark;
use anvil_client::{
    FailingPr, Loadable, NEEDS_LOOK_TITLE, NeedsLook, SHOW_ALL_LABEL, ago, look_problem, needs_look,
};
use leptos::prelude::*;

use crate::components::{Icon, icon};
use crate::marks::WorkRow;
use crate::state::AppCtx;

/// Starts Repos with the pull requests whose checks failed. Draws nothing when there are none.
#[component]
pub fn NeedsLookView() -> impl IntoView {
    let ctx = use_context::<AppCtx>()?;
    let show_all = RwSignal::new(false);
    let found = ctx.failing_prs();
    let _load = ctx.live_resource(move || {
        let client = ctx.client();
        async move {
            let version = found
                .try_update_untracked(Loadable::begin_load)
                .unwrap_or_default();
            let result = client.list_failing_prs().await;
            found.try_update(|slot| {
                slot.apply_result(version, result.map_err(|err| look_problem(&err)))
            });
        }
    });
    let pulls = Memo::new(move |_| found.with(|slot| slot.data.clone().unwrap_or_default()));
    let problem = Memo::new(move |_| found.with(|slot| slot.error.clone()));

    Some(view! {
        {move || problem.get().map(|text| view! { <div class="err" role="status">{text}</div> })}
        {move || pulls.with(|pulls| {
            needs_look(pulls, show_all.get()).map(|look| render_look(&look, show_all, ctx.now_secs.get()))
        })}
    })
}

fn render_look(look: &NeedsLook<'_>, show_all: RwSignal<bool>, now: i64) -> impl IntoView + use<> {
    let rows = look.rows.iter().map(|pr| look_row(pr, now)).collect_view();
    let more = look.has_more.then(|| {
        view! { <button type="button" class="look-more" on:click=move |_| show_all.set(true)>{SHOW_ALL_LABEL}</button> }
    });
    view! {
        <section class="look" aria-labelledby="look-title">
            <h2 id="look-title">{NEEDS_LOOK_TITLE}</h2>
            <p>{look.summary.clone()}</p>
            <div class="soft">{rows}</div>
            {more}
        </section>
    }
}

fn look_row(pr: &FailingPr, now: i64) -> impl IntoView + use<> {
    let href = pr.route().to_href();
    let (title, age, branches) = (pr.title.clone(), ago(pr.updated_at, now), pr.branches());
    view! {
        <WorkRow href=href mark=pull_mark("open") repo=pr.repo.clone() number=pr.number title=title age=age checks_mark=pr.checks_mark()>
            <span class="clip" title=branches.clone()>{icon(Icon::Branch)}{branches.clone()}</span>
        </WorkRow>
    }
}
