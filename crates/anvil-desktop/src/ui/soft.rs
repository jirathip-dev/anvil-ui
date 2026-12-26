use anvil_client::look::{self, Mark, Shadow};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, BoxShadow, Div, FontWeight, Role, SharedString, Stateful, div,
    linear_color_stop, linear_gradient, px, relative,
};

use crate::model::theme::{Palette, RgbaColor};

use super::style::{glyph, hsla, list_row, tooltip};

const PULSE_MS: u64 = 2_200;
const VEIL: RgbaColor = RgbaColor::rgba(0x80_80_80, 0x2b);
const SLOT: f32 = 26.0;

fn shadows(layers: &[Shadow]) -> Vec<BoxShadow> {
    layers
        .iter()
        .map(|layer| {
            let shadow = BoxShadow::new(px(0.0), px(layer.y), hsla(layer.color))
                .blur_radius(px(layer.blur))
                .spread_radius(px(layer.spread));
            if layer.inset { shadow.inset() } else { shadow }
        })
        .collect()
}

pub(crate) trait Soft: Styled {
    fn raised(self, palette: &Palette) -> Self {
        self.bg(linear_gradient(
            180.0,
            linear_color_stop(hsla(palette.raised_top), 0.0),
            linear_color_stop(hsla(palette.raised_bottom), 1.0),
        ))
        .shadow(shadows(look::raised(palette.is_dark)))
    }

    fn sunk(self, palette: &Palette) -> Self {
        self.bg(hsla(VEIL.with_alpha(0x1a)))
            .shadow(shadows(look::sunk(palette.is_dark)))
    }

    fn veiled(self) -> Self {
        self.bg(hsla(VEIL))
    }

    fn pressed(self, palette: &Palette) -> Self {
        self.bg(hsla(palette.raised_top).blend(hsla(VEIL)))
    }
}

impl<E: Styled> Soft for E {}

pub(crate) fn soft_list(palette: &Palette, mut rows: Vec<Stateful<Div>>) -> Div {
    if let Some(last) = rows.pop() {
        rows.push(last.border_color(gpui::transparent_black()));
    }
    div()
        .flex()
        .flex_col()
        .mt(px(8.0))
        .mb(px(18.0))
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(look::CARD_RADIUS))
        .raised(palette)
        .children(rows)
}

pub(crate) fn top_fade(palette: &Palette) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(32.0))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(hsla(palette.bg), 0.0),
            linear_color_stop(hsla(palette.bg.with_alpha(0)), 1.0),
        ))
}

pub(crate) fn mark_icon(
    id: impl Into<SharedString>,
    mark: &Mark,
    size: f32,
    running: bool,
    palette: &Palette,
    cx: &gpui::App,
) -> Stateful<Div> {
    let id = id.into();
    let icon = glyph(mark.icon, hsla(palette.tone(mark.tone)), size);
    let icon = if running && !cx.reduce_motion() {
        let period = std::time::Duration::from_millis(PULSE_MS);
        icon.with_animation(
            SharedString::from(format!("{id}-pulse")),
            Animation::new(period).repeat_synced().with_max_fps(24.0),
            |icon, time| icon.opacity(1.0 - 0.55 * (time * std::f32::consts::PI).sin()),
        )
        .into_any_element()
    } else {
        icon.into_any_element()
    };
    div()
        .id(id)
        .flex_shrink_0()
        .role(Role::Image)
        .aria_label(mark.label.clone())
        .tooltip(tooltip(mark.label.clone()))
        .child(icon)
}

pub(crate) fn mark_words(mark: &Mark, palette: &Palette) -> Option<Div> {
    let words = mark.words.clone()?;
    Some(
        div()
            .flex_shrink_0()
            .text_color(hsla(palette.tone(mark.tone)))
            .child(words),
    )
}

pub(crate) fn mark_slot(id: &str, mark: &Mark, palette: &Palette, cx: &gpui::App) -> Div {
    div().w(px(SLOT)).flex_shrink_0().child(mark_icon(
        format!("{id}-state"),
        mark,
        20.0,
        false,
        palette,
        cx,
    ))
}

pub(crate) struct WorkRow<'a> {
    pub(crate) id: String,
    pub(crate) selected: bool,
    pub(crate) mark: Mark,
    pub(crate) name: (Option<&'a str>, u64),
    pub(crate) title: &'a str,
    pub(crate) age: String,
    pub(crate) checks: Option<Mark>,
    pub(crate) running: bool,
}

fn work_name((repo, number): (Option<&str>, u64)) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .max_w(relative(0.75))
        .font_weight(FontWeight::BOLD)
        .children(repo.map(|repo| div().min_w(px(0.0)).truncate().child(repo.to_owned())))
        .child(div().flex_shrink_0().child(format!("#{number}")))
}

impl WorkRow<'_> {
    pub(crate) fn render(self, facts: Div, palette: &Palette, cx: &gpui::App) -> Stateful<Div> {
        let words = [Some(&self.mark), self.checks.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|mark| mark_words(mark, palette));
        let title = div()
            .flex()
            .gap(px(8.0))
            .text_size(px(14.0))
            .child(work_name(self.name))
            .child(
                div()
                    .min_w(px(0.0))
                    .flex_1()
                    .truncate()
                    .child(self.title.to_owned()),
            );
        let line = div()
            .flex()
            .items_center()
            .min_w(px(0.0))
            .gap(px(12.0))
            .text_size(px(12.0))
            .text_color(hsla(palette.mute))
            .overflow_hidden()
            .children(words)
            .child(facts);
        let checks = self.checks.as_ref().map(|mark| {
            let id = format!("{}-checks", self.id);
            mark_icon(id, mark, 18.0, self.running, palette, cx)
        });
        list_row(self.id.clone(), self.selected, palette)
            .child(mark_slot(&self.id, &self.mark, palette, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(title)
                    .child(line),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .items_end()
                    .gap(px(3.0))
                    .text_size(px(12.0))
                    .text_color(hsla(palette.mute))
                    .children(checks)
                    .child(self.age),
            )
    }
}
