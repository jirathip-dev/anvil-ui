use anvil_client::look::{Tone, event_row};
use anvil_client::{ForgeEvent, ago};
use leptos::prelude::*;

use crate::marks::{mark_icon, mark_words};
use crate::state::AppCtx;

/// Renders the live global events feed (`/?view=events`).
#[component]
pub fn EventsView() -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let data = ctx.live_resource(move || {
        let client = ctx.client();
        async move { client.list_events(None, 200).await }
    });

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading events..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(events)) if events.is_empty() => {
                view! { <div class="empty">"no events yet"</div> }.into_any()
            }
            Some(Ok(events)) => {
                let now = ctx.now_secs.get();
                let can_browse = ctx.caps.get().supports_browse();
                let rows = events.iter().map(|ev| render_event(ev, now, can_browse)).collect_view();
                view! { <div class="soft">{rows}</div> }.into_any()
            }
        }}
    }
    .into_any()
}

fn render_event(ev: &ForgeEvent, now: i64, can_browse: bool) -> AnyView {
    let row = event_row(ev, can_browse);
    let failed = row.mark.tone == Tone::Failed;
    let inner = view! {
        <span class="slot">{mark_icon(&row.mark, false.into())}</span>
        <span class="main">
            <span class="rt">
                <b>{ev.repo.clone()}</b>
                <span class="what" class:st-fail=failed>
                    {mark_words(&row.mark)}" "{row.text}{row.actor.map(|actor| format!(" · {actor}"))}
                </span>
            </span>
        </span>
        <span class="rv">{ago(ev.ts, now)}</span>
    };
    match row.target.map(|target| target.to_href()) {
        Some(href) => view! { <a class="row" href=href>{inner}</a> }.into_any(),
        None => view! { <div class="row">{inner}</div> }.into_any(),
    }
}
