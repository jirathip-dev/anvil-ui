//! Repos dashboard and global live Events feed views.

use anvil_client::{AppState, EventDescription, ForgeEvent};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Hsla, div, px};

use crate::model::fmt::{ago, describe_event, filter_matches, last_activity, plural};
use crate::model::route::Route;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::input::{InputTarget, text_field_box};
use super::style::{Icon, MONO_FONT, check_color, empty_line, fact, hsla, list_row, load_gate};

fn sorted_repos(
    state: &AppState,
) -> (
    Vec<anvil_client::RepoInfo>,
    std::collections::BTreeMap<String, i64>,
) {
    let repos = state.repos.data.as_deref().unwrap_or(&[]);
    let events = state
        .events_for(None, 200)
        .and_then(|e| e.data.as_deref())
        .unwrap_or(&[]);
    let activity = last_activity(events);
    let mut sorted = repos.to_vec();
    sorted.sort_by(|a, b| {
        activity
            .get(&b.name)
            .copied()
            .unwrap_or(0)
            .cmp(&activity.get(&a.name).copied().unwrap_or(0))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (sorted, activity)
}

/// Renders the Repos dashboard (`/`), sorted by latest activity with live filter input.
#[must_use]
pub(crate) fn render_repos(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if let Some(gate) = load_gate(Some(&state.repos), palette) {
        return gate;
    }
    if app.bootstrapping && !state.capabilities.is_listed() {
        return empty_line("loading…", palette);
    }
    let (sorted, activity) = sorted_repos(state);
    let q = app.ui.filter_query.as_str();
    let has_browse = state.capabilities.supports_browse();
    let focused = app.active_input == Some(InputTarget::Filter);
    let mut root = div().flex().flex_col().gap(px(6.0)).child(
        text_field_box(
            "repos-filter",
            q,
            "f filter repos",
            focused,
            false,
            false,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.active_input = Some(InputTarget::Filter);
            cx.notify();
        })),
    );

    let filtered: Vec<_> = sorted
        .into_iter()
        .filter(|r| filter_matches(&r.name, q))
        .collect();
    if filtered.is_empty() {
        return root
            .child(empty_line("no repos", palette))
            .into_any_element();
    }
    for (idx, repo) in filtered.iter().enumerate() {
        let ts = activity.get(&repo.name).copied();
        root = root.child(render_repo_row(
            repo,
            idx == app.ui.selected_row,
            idx,
            has_browse,
            ts,
            palette,
            now_secs,
            cx,
        ));
    }
    root.into_any_element()
}

#[allow(
    clippy::too_many_arguments,
    reason = "repo list row needs info, selection, browse flag, activity timestamp, palette, clock"
)]
fn render_repo_row(
    repo: &anvil_client::RepoInfo,
    selected: bool,
    idx: usize,
    has_browse: bool,
    ts: Option<i64>,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<gpui::Div> {
    let target = Route::repo_home(repo.name.clone(), has_browse);
    list_row(format!("repo-{idx}"), selected, palette)
        .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(repo.name.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(12.))
                        .when(!repo.default_branch.is_empty(), |e| {
                            e.child(fact(
                                Icon::Branch,
                                repo.default_branch.clone(),
                                hsla(palette.info),
                            ))
                        })
                        .child(fact(
                            Icon::Pull,
                            plural(repo.open_prs, "PR"),
                            hsla(palette.mute),
                        ))
                        .child(fact(
                            Icon::Issue,
                            plural(repo.open_issues, "issue"),
                            hsla(palette.mute),
                        )),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .child(ts.map_or_else(String::new, |t| ago(t, now_secs))),
        )
}

/// Renders one event's `repo kind detail sha` line; the short SHA stays monospace.
fn render_event_summary(
    ev: &ForgeEvent,
    desc: &EventDescription,
    detail_color: Hsla,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(6.0))
        .text_size(px(13.0))
        .child(div().font_weight(FontWeight::BOLD).child(ev.repo.clone()))
        .child(div().text_color(hsla(palette.mute)).child(ev.kind.clone()))
        .child(div().text_color(detail_color).child(desc.detail.clone()))
        .when_some(desc.sha.clone(), |row, sha| {
            row.child(
                div()
                    .font_family(MONO_FONT)
                    .text_color(detail_color)
                    .child(sha),
            )
        })
}

/// Renders the live global Events feed (`/?view=events`).
#[must_use]
pub(crate) fn render_events(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let entry = state.events_for(None, 100);
    if let Some(gate) = load_gate(entry, palette) {
        return gate;
    }
    let events = entry.and_then(|e| e.data.as_deref()).unwrap_or(&[]);
    if events.is_empty() {
        return empty_line("no events", palette);
    }
    let mut root = div().flex().flex_col();
    for (idx, ev) in events.iter().enumerate() {
        let desc = describe_event(ev);
        let detail_color = desc
            .check_class
            .map_or_else(|| hsla(palette.fg), |c| check_color(palette, c));
        let row = list_row(format!("ev-{idx}"), app.ui.selected_row == idx, palette)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(render_event_summary(ev, &desc, detail_color, palette))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(hsla(palette.mute))
                            .child(ev.actor.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(hsla(palette.mute))
                    .child(ago(ev.ts, now_secs)),
            );
        if let Some(target) = desc.target {
            root = root.child(
                row.on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx))),
            );
        } else {
            root = root.child(row);
        }
    }
    root.into_any_element()
}
