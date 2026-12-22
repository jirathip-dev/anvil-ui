pub(crate) use anvil_client::icons::Icon;
use anvil_client::{CheckClass, Loadable};
use anvil_client::{icons, presentation};
use gpui::prelude::*;
use gpui::{
    AnyElement, Div, FontWeight, HighlightStyle, Hsla, SharedString, StyledText, div, px, rgba,
};

use crate::model::highlight::{HighlightSpan, TokenKind};
use crate::model::theme::{Palette, RgbaColor};

pub(crate) const UI_FONT: &str = ".SystemUIFont";

pub(crate) const MONO_FONT: &str = "SF Mono";

#[must_use]
pub(crate) fn hsla(color: RgbaColor) -> Hsla {
    rgba(color.packed_rgba()).into()
}

#[must_use]
pub(crate) fn token_color(palette: &Palette, kind: TokenKind) -> Option<Hsla> {
    match kind {
        TokenKind::Plain => None,
        TokenKind::Keyword => Some(hsla(palette.syn_keyword)),
        TokenKind::Type => Some(hsla(palette.syn_type)),
        TokenKind::String => Some(hsla(palette.syn_string)),
        TokenKind::Comment => Some(hsla(palette.syn_comment)),
        TokenKind::Number => Some(hsla(palette.syn_number)),
        TokenKind::Macro => Some(hsla(palette.syn_macro)),
    }
}

#[must_use]
pub(crate) fn styled_code_line(
    text: &str,
    spans: &[HighlightSpan],
    palette: &Palette,
    emphasis_bg: Option<RgbaColor>,
) -> StyledText {
    let display = if text.is_empty() { " " } else { text };
    if spans.is_empty() {
        return StyledText::new(SharedString::from(display.to_owned()));
    }
    let highlights = spans.iter().filter_map(|span| {
        if span.end > display.len() || span.start >= span.end {
            return None;
        }
        let color = token_color(palette, span.kind);
        let background_color = if span.emphasized {
            emphasis_bg.map(hsla)
        } else {
            None
        };
        let font_weight = if span.kind == TokenKind::Keyword {
            Some(FontWeight::SEMIBOLD)
        } else {
            None
        };
        Some((
            span.start..span.end,
            HighlightStyle {
                color,
                font_weight,
                background_color,
                ..HighlightStyle::default()
            },
        ))
    });
    StyledText::new(SharedString::from(display.to_owned())).with_highlights(highlights)
}

#[must_use]
pub(crate) fn check_color(palette: &Palette, class: CheckClass) -> Hsla {
    match class {
        CheckClass::Ok => hsla(palette.ok),
        CheckClass::Warn => hsla(palette.warn),
        CheckClass::Bad => hsla(palette.bad),
        CheckClass::Other => hsla(palette.mute),
    }
}

#[must_use]
pub(crate) fn state_color(palette: &Palette, state: &str) -> Hsla {
    match state {
        "open" => hsla(palette.ok),
        "merged" => hsla(palette.merged),
        "closed" => hsla(palette.bad),
        _ => hsla(palette.mute),
    }
}

#[must_use]
pub(crate) fn pill(label: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .text_color(color)
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into())
}

pub(crate) fn glyph(icon: Icon, color: Hsla, size: f32) -> gpui::Svg {
    gpui::svg()
        .data(icons::svg(icon).as_bytes())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

pub(crate) fn signal(id: &str, color: Hsla, moving: bool, cx: &gpui::App) -> Div {
    use gpui::{Animation, AnimationExt};
    let area = div()
        .flex()
        .flex_row()
        .gap(px(2.0))
        .items_center()
        .w(px(12.0))
        .h(px(16.0))
        .justify_center()
        .flex_shrink_0();
    if !moving || cx.reduce_motion() {
        return area.child(div().rounded_full().size(px(6.0)).bg(color));
    }
    let period = std::time::Duration::from_millis(presentation::BAR_CYCLE_MS);
    [0.0_f32, 0.333, 0.667]
        .into_iter()
        .enumerate()
        .fold(area, |r, (idx, delay)| {
            let bar = div().w(px(2.0)).rounded_full().bg(color);
            r.child(bar.with_animation(
                SharedString::from(format!("{id}-bar-{idx}")),
                Animation::new(period).repeat_synced().with_max_fps(24.0),
                move |bar, time| {
                    bar.h(px(
                        8.0 + 4.0 * ((time - delay) * std::f32::consts::TAU).sin()
                    ))
                },
            ))
        })
}

pub(crate) fn tool(
    id: &'static str,
    icon: Icon,
    name: &'static str,
    palette: &Palette,
) -> gpui::Stateful<Div> {
    let hover = hsla(palette.card);
    div()
        .flex()
        .flex_row()
        .items_center()
        .id(id)
        .size(px(32.0))
        .rounded(px(8.0))
        .justify_center()
        .cursor_pointer()
        .child(glyph(icon, hsla(palette.fg), 17.0))
        .hover(move |v| v.bg(hover))
        .aria_label(name)
        .tooltip(move |_, cx| cx.new(|_| Tip(name)).into())
}

struct Tip(&'static str);

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(7.))
            .px(px(9.))
            .py(px(5.))
            .bg(gpui::black())
            .text_color(gpui::white())
            .text_size(px(12.))
            .child(self.0)
    }
}

#[must_use]
pub(crate) fn bracket_btn(
    id: impl Into<SharedString>,
    label: impl Into<String>,
    palette: &Palette,
    active: bool,
    warn: bool,
    disabled: bool,
) -> gpui::Stateful<Div> {
    let fg = if disabled {
        hsla(palette.mute)
    } else if active {
        hsla(palette.link)
    } else if warn {
        hsla(palette.warn)
    } else {
        hsla(palette.accent)
    };
    let bg = if active {
        hsla(palette.link.with_alpha(0x20))
    } else {
        hsla(RgbaColor::rgba(0, 0))
    };
    let text = label.into();
    let hover = hsla(palette.card);
    let icon = match text.to_ascii_lowercase().as_str() {
        "new" | "new issue" | "new pr" => Some(Icon::Plus),
        "edit" => Some(Icon::Edit),
        "copy" | "copy sha" | "copy link" => Some(Icon::Copy),
        "compare" => Some(Icon::Compare),
        "merge" | "merge (m)" | "promote" => Some(Icon::Merge),
        "search" => Some(Icon::Search),
        "comment" => Some(Icon::Comment),
        "log" | "commits" => Some(Icon::Commit),
        _ => None,
    };
    div()
        .flex()
        .flex_row()
        .gap(px(5.))
        .items_center()
        .id(id.into())
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.0))
        .when(!disabled, |el| {
            el.cursor_pointer().hover(move |v| v.bg(hover))
        })
        .when_some(icon, |el, icon| el.child(glyph(icon, fg, 14.0)))
        .child(text)
}

#[must_use]
pub(crate) fn f32_from_pct(pct: f64) -> f32 {
    let clamped = pct.clamp(0.0, 100.0);
    let scaled = (clamped * 100.0).round();
    let fixed = if scaled.is_finite() && scaled >= 0.0 {
        u16::try_from(format!("{scaled:.0}").parse::<u64>().unwrap_or(0)).unwrap_or(10_000)
    } else {
        0
    };
    f32::from(fixed) / 100.0
}

#[must_use]
pub(crate) fn ratio_f32(part: u64, total: u64) -> f32 {
    if total == 0 || part == 0 {
        return 0.0;
    }
    let permille = part.saturating_mul(10_000) / total;
    let clamped = u16::try_from(permille.min(10_000)).unwrap_or(10_000);
    f32::from(clamped) / 10_000.0
}

#[must_use]
pub(crate) fn section_heading(title: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .mt(px(14.0))
        .mb(px(6.0))
        .pb(px(4.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .text_size(px(12.0))
        .font_weight(FontWeight::BOLD)
        .text_color(hsla(palette.mute))
        .child(title.into())
}

#[must_use]
pub(crate) fn card(palette: &Palette, warn: bool) -> Div {
    let border = if warn { palette.warn } else { palette.edge };
    div()
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(hsla(palette.card))
        .border_1()
        .border_color(hsla(border))
}

#[must_use]
pub(crate) fn empty_line(msg: impl Into<SharedString>, palette: &Palette) -> AnyElement {
    div()
        .py(px(16.0))
        .text_size(px(13.0))
        .text_color(hsla(palette.mute))
        .child(msg.into())
        .into_any_element()
}

#[must_use]
pub(crate) fn error_line(msg: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .py(px(6.0))
        .text_size(px(12.0))
        .text_color(hsla(palette.bad))
        .child(msg.into())
}

#[must_use]
pub(crate) fn load_gate<T>(entry: Option<&Loadable<T>>, palette: &Palette) -> Option<AnyElement> {
    let Some(slot) = entry else {
        return Some(empty_line("loading…", palette));
    };
    if slot.data.is_some() {
        return None;
    }
    if let Some(err) = &slot.error {
        return Some(error_line(err.clone(), palette).into_any_element());
    }
    Some(empty_line("loading…", palette))
}

#[must_use]
pub(crate) fn proportional_bar(segments: &[(f32, RgbaColor)], palette: &Palette) -> Div {
    let total: f32 = segments.iter().map(|(w, _)| w.max(0.0)).sum();
    let mut track = div()
        .w_full()
        .h(px(8.0))
        .rounded(px(4.0))
        .overflow_hidden()
        .bg(hsla(palette.line))
        .flex()
        .flex_row();
    if total <= 0.0 {
        return track;
    }
    for &(weight, color) in segments {
        if weight > 0.0 {
            track = track.child(
                div()
                    .h_full()
                    .bg(hsla(color))
                    .w(gpui::relative(weight / total)),
            );
        }
    }
    track
}

#[must_use]
pub(crate) fn list_row(
    id: impl Into<SharedString>,
    selected: bool,
    palette: &Palette,
) -> gpui::Stateful<Div> {
    let bg = if selected {
        hsla(palette.link.with_alpha(0x18))
    } else {
        hsla(RgbaColor::rgba(0, 0))
    };
    div()
        .id(id.into())
        .w_full()
        .min_h(px(44.0))
        .px(px(presentation::INLINE_SPACE))
        .py(px(presentation::ROW_SPACE))
        .bg(bg)
        .border_b_1()
        .border_color(hsla(palette.line))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .cursor_pointer()
}

#[must_use]
pub(crate) fn label_pills(labels: &[String], palette: &Palette) -> Div {
    let mut row = div().flex().flex_row().flex_wrap().gap(px(4.0));
    for label in labels {
        row = row.child(pill(label.clone(), hsla(palette.merged)));
    }
    row
}

pub(crate) fn work_title(number: u64, title: &str, age: String, palette: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(presentation::INLINE_SPACE))
        .text_size(px(14.))
        .text_color(hsla(palette.fg))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .flex_shrink_0()
                .child(format!("#{number}")),
        )
        .child(
            div()
                .min_w(px(0.))
                .flex_1()
                .truncate()
                .child(title.to_owned()),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_color(hsla(palette.mute))
                .text_size(px(12.))
                .child(age),
        )
}

pub(crate) fn work_facts(state: &str, palette: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .min_w(px(0.))
        .gap(px(presentation::ROW_SPACE))
        .text_size(px(12.))
        .text_color(hsla(palette.mute))
        .overflow_hidden()
        .child(pill(state.to_owned(), state_color(palette, state)).flex_shrink_0())
}

pub(crate) fn fact(icon: Icon, label: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .flex_row()
        .min_w(px(0.))
        .items_center()
        .gap(px(4.))
        .text_size(px(12.))
        .text_color(color)
        .child(glyph(icon, color, 14.))
        .child(label.into())
}
