//! Interactive focusable single-line and multiline text field helpers for GPUI views.

use gpui::prelude::*;
use gpui::{Div, SharedString, div, px};

use crate::model::theme::Palette;

use super::style::hsla;

/// Identifies which editable text field currently owns keyboard input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputTarget {
    Filter,
    Search,
    MergeConfirm,
    PromoteConfirm,
    SettingsUrl,
    SettingsToken,
    SettingsActor,
    SettingsCollapse,
    Draft { key: String, multiline: bool },
}

impl InputTarget {
    /// True if Enter inserts a newline instead of submitting.
    #[must_use]
    pub(crate) const fn is_multiline(&self) -> bool {
        matches!(
            self,
            Self::Draft {
                multiline: true,
                ..
            }
        )
    }
}

/// Renders a styled text input box with active ring, cursor glyph, and placeholder.
#[must_use]
pub(crate) fn text_field_box(
    id: impl Into<SharedString>,
    value: &str,
    placeholder: &str,
    focused: bool,
    multiline: bool,
    masked: bool,
    palette: &Palette,
) -> gpui::Stateful<Div> {
    let border = if focused {
        palette.accent
    } else {
        palette.edge
    };
    let shown = if masked && !value.is_empty() {
        "•".repeat(value.chars().count().min(32))
    } else {
        value.to_owned()
    };
    let is_empty = shown.is_empty();
    let display = if is_empty && !focused {
        placeholder.to_owned()
    } else if focused {
        format!("{shown}│")
    } else {
        shown
    };
    let text_color = if is_empty && !focused {
        hsla(palette.mute)
    } else {
        hsla(palette.fg)
    };
    div()
        .id(id.into())
        .w_full()
        .min_h(if multiline { px(88.0) } else { px(30.0) })
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(hsla(palette.card))
        .border_1()
        .border_color(hsla(border))
        .text_size(px(13.0))
        .text_color(text_color)
        .cursor_text()
        .child(display)
}

/// Applies one keystroke edit (`text` append, backspace, clear, newline) to a string buffer.
pub(crate) fn apply_text_key(
    buf: &mut String,
    key: &str,
    key_char: Option<&str>,
    meta: bool,
    ctrl: bool,
    multiline: bool,
) -> bool {
    if key.eq_ignore_ascii_case("backspace") {
        if meta {
            if !buf.is_empty() {
                buf.clear();
                return true;
            }
            return false;
        }
        return buf.pop().is_some();
    }
    if key.eq_ignore_ascii_case("enter") && multiline && !meta && !ctrl {
        buf.push('\n');
        return true;
    }
    if !meta
        && !ctrl
        && let Some(ch) = key_char
        && !ch.is_empty()
        && ch.chars().all(|c| !c.is_control())
    {
        buf.push_str(ch);
        return true;
    }
    false
}
