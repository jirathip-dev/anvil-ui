//! Shared GPUI styling primitives matching Anvil Web UI's terminal-minimal visual language.

use anvil_client::{CheckClass, CheckSummary, Loadable};
use gpui::prelude::*;
use gpui::{
    AnyElement, Div, FontWeight, HighlightStyle, Hsla, SharedString, StyledText, div, px, rgba,
};

use crate::model::highlight::{HighlightSpan, TokenKind};
use crate::model::theme::{Palette, RgbaColor};

/// System sans-serif UI font matching Web UI (`system-ui, -apple-system, sans-serif`).
pub(crate) const UI_FONT: &str = ".SystemUIFont";

/// Monospace font family matching Web UI (`SF Mono`, `Menlo`, `Consolas`).
pub(crate) const MONO_FONT: &str = "SF Mono";

/// Converts a platform-independent [`RgbaColor`] into GPUI [`Hsla`].
#[must_use]
pub(crate) fn hsla(color: RgbaColor) -> Hsla {
    rgba(color.packed_rgba()).into()
}

/// Maps a [`TokenKind`] to its foreground color in `palette`.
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

/// Builds a GPUI [`StyledText`] from a source/diff line and precomputed syntax/emphasis spans.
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

/// Maps a [`CheckClass`] to its semantic foreground color.
#[must_use]
pub(crate) fn check_color(palette: &Palette, class: CheckClass) -> Hsla {
    match class {
        CheckClass::Ok => hsla(palette.ok),
        CheckClass::Warn => hsla(palette.warn),
        CheckClass::Bad => hsla(palette.bad),
        CheckClass::Other => hsla(palette.mute),
    }
}

/// Maps a PR/issue state string (`open`, `merged`, `closed`) to its pill color.
#[must_use]
pub(crate) fn state_color(palette: &Palette, state: &str) -> Hsla {
    match state {
        "open" => hsla(palette.ok),
        "merged" => hsla(palette.merged),
        _ => hsla(palette.mute),
    }
}

/// Small 1px-bordered status/label pill matching Web UI `.tag`.
#[must_use]
pub(crate) fn pill(label: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(color)
        .text_color(color)
        .text_size(px(11.0))
        .child(label.into())
}

/// Bracket-style minimal button `[label]` matching Anvil Web UI chrome.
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
        hsla(palette.bg)
    } else if warn {
        hsla(palette.warn)
    } else {
        hsla(palette.accent)
    };
    let bg = if active {
        hsla(palette.accent)
    } else {
        hsla(RgbaColor::rgba(0, 0))
    };
    let text = label.into();
    div()
        .id(id.into())
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.0))
        .when(!disabled, Styled::cursor_pointer)
        .child(text)
}

/// Converts a finite percentage/ratio `f64` into an `f32` without `as` casts.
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

/// Computes `part / total` as a `[0.0, 1.0]` `f32` without `as` casts.
#[must_use]
pub(crate) fn ratio_f32(part: u64, total: u64) -> f32 {
    if total == 0 || part == 0 {
        return 0.0;
    }
    let permille = part.saturating_mul(10_000) / total;
    let clamped = u16::try_from(permille.min(10_000)).unwrap_or(10_000);
    f32::from(clamped) / 10_000.0
}

/// Section subheader divider (`YYYY-MM-DD` or `languages`, `quality`, etc.).
#[must_use]
pub(crate) fn section_heading(title: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .mt(px(14.0))
        .mb(px(6.0))
        .pb(px(4.0))
        .border_b_1()
        .border_color(hsla(palette.line))
        .text_size(px(11.0))
        .font_weight(FontWeight::BOLD)
        .text_color(hsla(palette.mute))
        .child(title.into())
}

/// Surface card container (`radius 8px`, 1px border).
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

/// One-line muted empty-state message matching Web UI `empty()`.
#[must_use]
pub(crate) fn empty_line(msg: impl Into<SharedString>, palette: &Palette) -> AnyElement {
    div()
        .py(px(16.0))
        .text_size(px(13.0))
        .text_color(hsla(palette.mute))
        .child(msg.into())
        .into_any_element()
}

/// Inline error line rendered in `--r`.
#[must_use]
pub(crate) fn error_line(msg: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .py(px(6.0))
        .text_size(px(12.0))
        .text_color(hsla(palette.bad))
        .child(msg.into())
}

/// Standard loading/error/empty gate matching `dist/@/views/parts.js` `gate()`.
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

/// Renders compact check dots (`●●○✕`) matching `dist/@/views/prs.js` `checkDots`.
#[must_use]
pub(crate) fn check_dots(summary: CheckSummary, palette: &Palette) -> Div {
    let mut row = div().flex().flex_row().items_center().gap(px(2.0));
    if summary.ok > 0 {
        let count = usize::try_from(summary.ok.min(12)).unwrap_or(12);
        row = row.child(div().text_color(hsla(palette.ok)).child("●".repeat(count)));
    }
    if summary.warn > 0 {
        let count = usize::try_from(summary.warn.min(12)).unwrap_or(12);
        row = row.child(
            div()
                .text_color(hsla(palette.warn))
                .child("○".repeat(count)),
        );
    }
    if summary.bad > 0 {
        let count = usize::try_from(summary.bad.min(12)).unwrap_or(12);
        row = row.child(div().text_color(hsla(palette.bad)).child("✕".repeat(count)));
    }
    if summary.other > 0 {
        let count = usize::try_from(summary.other.min(12)).unwrap_or(12);
        row = row.child(
            div()
                .text_color(hsla(palette.mute))
                .child("·".repeat(count)),
        );
    }
    row
}

/// Renders a horizontal proportional segmented bar for language/LOC stats.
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

/// Renders a standard clickable list row with 1px bottom line and hover highlight.
#[must_use]
pub(crate) fn list_row(
    id: impl Into<SharedString>,
    selected: bool,
    palette: &Palette,
) -> gpui::Stateful<Div> {
    let bg = if selected {
        hsla(palette.card)
    } else {
        hsla(RgbaColor::rgba(0, 0))
    };
    div()
        .id(id.into())
        .w_full()
        .min_h(px(44.0))
        .px(px(10.0))
        .py(px(8.0))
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

/// Renders a horizontal row of issue/PR labels.
#[must_use]
pub(crate) fn label_pills(labels: &[String], palette: &Palette) -> Div {
    let mut row = div().flex().flex_row().flex_wrap().gap(px(4.0));
    for label in labels {
        row = row.child(pill(label.clone(), hsla(palette.info)));
    }
    row
}

/// Renders the shared `#{number} {title} [labels...]` row for issue and PR lists.
#[must_use]
pub(crate) fn item_title_row(
    number: u64,
    title: &str,
    labels: &[String],
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .child(format!("#{number}")),
        )
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(hsla(palette.fg))
                .child(title.to_owned()),
        )
        .child(label_pills(labels, palette))
}
