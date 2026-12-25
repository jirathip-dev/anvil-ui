use anvil_client::look;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, SharedString, div, px};

use crate::model::route::{Route, Section};
use crate::model::theme::Palette;

use super::AnvilApp;
use super::soft::Soft;
use super::style::{Icon, glyph, hsla};

pub(super) fn render_header_tabs(
    app: &AnvilApp,
    has_browse: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let search = matches!(app.ui.route(), Route::Search { .. });
    let activity = matches!(app.ui.route(), Route::Events);
    let small = app.tab_bar.small;
    let mut bar = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(if small { 4.0 } else { 6.0 }))
        .py(px(if small { 2.0 } else { 4.0 }))
        .rounded(px(look::CARD_RADIUS))
        .raised(palette)
        .child(tab_item(
            "tab-repos",
            "Repos",
            None,
            !activity && !search,
            Route::Repos,
            palette,
            cx,
        ))
        .child(tab_item(
            "tab-events",
            "Activity",
            None,
            activity,
            Route::Events,
            palette,
            cx,
        ));
    if has_browse {
        bar = bar.child(tab_item(
            "tab-search",
            "Search",
            None,
            search,
            Route::Search {
                repo: None,
                query: String::new(),
            },
            palette,
            cx,
        ));
    }
    bar
}

pub(super) fn tab_item(
    id: &'static str,
    label: &'static str,
    badge: Option<u64>,
    active: bool,
    target: Route,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> gpui::Stateful<Div> {
    let icon = match target.section() {
        Some(Section::Repos) => Icon::Repo,
        Some(Section::Events) => Icon::Activity,
        Some(Section::Code) => Icon::Code,
        Some(Section::Prs) => Icon::Pull,
        Some(Section::Issues) => Icon::Issue,
        Some(Section::Commits) => Icon::Commit,
        Some(Section::Branches) => Icon::Branch,
        Some(Section::Stats) => Icon::Stats,
        Some(Section::Settings) => Icon::Settings,
        None => Icon::Search,
    };
    let fg = hsla(if active { palette.link } else { palette.mute });
    let global = matches!(
        target.section(),
        None | Some(Section::Repos | Section::Events)
    );
    tab_base(id, active, palette)
        .when(global, |el| el.rounded(px(16.0)))
        .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
        .child(glyph(icon, fg, 16.))
        .child(label)
        .when_some(badge, |el, n| {
            el.child(div().text_size(px(12.)).child(n.to_string()))
        })
}

pub(super) fn tab_base(id: &'static str, active: bool, palette: &Palette) -> gpui::Stateful<Div> {
    let fg = hsla(if active { palette.link } else { palette.mute });
    div()
        .id(SharedString::from(id))
        .px(px(10.))
        .h(px(32.))
        .rounded(px(8.))
        .when(active, Soft::veiled)
        .hover(Soft::veiled)
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_color(fg)
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
}
