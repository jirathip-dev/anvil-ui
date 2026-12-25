use anvil_client::look::{Tone, event_row};
use anvil_client::{AppState, ForgeEvent, SAVED_LIST_NOTE};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, div, px};

use crate::model::fmt::{ago, filter_matches, plural};
use crate::model::route::Route;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::input::{InputTarget, text_field_box};
use super::soft::{mark_slot, mark_words, soft_list};
use super::style::{Icon, empty_line, error_line, fact, hsla, list_row, load_gate};

fn sorted_repos(
    state: &AppState,
) -> (
    Vec<anvil_client::RepoInfo>,
    std::collections::BTreeMap<String, i64>,
) {
    let repos = state.repos.data.as_deref().unwrap_or(&[]);
    let activity = state.repo_activity();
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

    if state.repos_saved {
        root = root.child(empty_line(SAVED_LIST_NOTE, palette));
        if let Some(err) = &state.repos.error {
            root = root.child(error_line(err.clone(), palette));
        }
    }

    let filtered: Vec<_> = sorted
        .into_iter()
        .filter(|r| filter_matches(&r.name, q))
        .collect();
    if filtered.is_empty() {
        return root
            .child(empty_line("no repos", palette))
            .into_any_element();
    }
    let rows = filtered.iter().enumerate().map(|(idx, repo)| {
        let ts = activity.get(&repo.name).copied();
        let selected = idx == app.ui.selected_row;
        render_repo_row(repo, selected, idx, has_browse, ts, palette, now_secs, cx)
    });
    root.child(soft_list(palette, rows.collect()))
        .into_any_element()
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
                                (Icon::Branch, "Default branch"),
                                repo.default_branch.clone(),
                                hsla(palette.info),
                            ))
                        })
                        .child(fact(
                            (Icon::Pull, "Open pull requests"),
                            plural(repo.open_prs, "PR"),
                            hsla(palette.mute),
                        ))
                        .child(fact(
                            (Icon::Issue, "Open issues"),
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

fn render_event_row(
    ev: &ForgeEvent,
    idx: usize,
    selected: bool,
    can_browse: bool,
    palette: &Palette,
    now_secs: i64,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let row = event_row(ev, can_browse);
    let id = format!("ev-{idx}");
    let color = if row.mark.tone == Tone::Failed {
        palette.bad
    } else {
        palette.mute
    };
    let actor = row.actor.map(|actor| format!("· {actor}"));
    list_row(id.clone(), selected, palette)
        .child(mark_slot(&id, &row.mark, palette, cx))
        .child(
            div()
                .flex()
                .flex_1()
                .flex_wrap()
                .min_w(px(0.0))
                .gap(px(6.0))
                .text_size(px(13.0))
                .text_color(hsla(color))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(hsla(palette.fg))
                        .child(ev.repo.clone()),
                )
                .children(mark_words(&row.mark, palette))
                .child(row.text)
                .children(actor),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .child(ago(ev.ts, now_secs)),
        )
        .when_some(row.target, |el, target| {
            el.on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
        })
}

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
    let can_browse = state.capabilities.supports_browse();
    let rows = events.iter().enumerate().map(|(idx, ev)| {
        let selected = app.ui.selected_row == idx;
        render_event_row(ev, idx, selected, can_browse, palette, now_secs, cx)
    });
    soft_list(palette, rows.collect()).into_any_element()
}
