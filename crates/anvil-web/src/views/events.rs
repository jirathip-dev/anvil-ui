//! Global live event stream view (`/?view=events`).

use crate::components::{Icon, icon};
use anvil_client::{CheckClass, ago, describe_event};
use leptos::prelude::*;

use crate::state::AppCtx;

/// Renders the live global events feed (`/?view=events`).
#[component]
pub fn EventsView() -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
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
                events
                    .into_iter()
                    .map(|ev| {
                        let desc = describe_event(&ev);
                        let when = ago(ev.ts, now);
                        let dot_cls = desc.check_class.map(|c| match c {
                            CheckClass::Ok => "ok",
                            CheckClass::Bad => "ba",
                            CheckClass::Warn => "wa",
                            CheckClass::Other => "m",
                        });
                        let sub = format!("{} · {}", ev.kind, ev.actor);
                        let inner = view! {
                            <span class="main">
                                <span class="rt">
                                    <b>{icon(if ev.kind.contains("issue") {Icon::Issue} else if ev.kind.contains("merge") {Icon::Merge} else if ev.kind.contains("pr") {Icon::Pull} else if ev.kind.contains("check"){Icon::Check} else {Icon::Activity})}{ev.repo.clone()}</b>
                                    " "
                                    {dot_cls.map(|cls| view! { <span class=cls>"● "</span> })}
                                    {desc.detail}
                                    {desc.sha.map(|sha| view! { " " <span class="sha">{sha}</span> })}
                                </span>
                                <span class="rs">{sub}</span>
                            </span>
                            <span class="rv">{when}</span>
                        };
                        if let Some(target) = desc.target {
                            let href = target.to_href();
                            view! { <a class="row" href=href>{inner}</a> }.into_any()
                        } else {
                            view! { <div class="row">{inner}</div> }.into_any()
                        }
                    })
                    .collect_view()
                    .into_any()
            }
        }}
    }
    .into_any()
}
