use gpui::prelude::*;
use gpui::{Context, Window, WindowAppearance, div, px};

use crate::model::theme::Palette;

use super::sheets::render_sheet;
use super::shell::{self, render_header, render_stats_strip, render_tabs};
use super::soft::top_fade;
use super::style::{UI_FONT, hsla};
use super::{AnvilApp, now_unix_secs};

impl Render for AnvilApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_window_title(&self.ui.route().title());
        let system_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let palette = Palette::resolve(self.ui.prefs.scheme, system_dark);
        let state = self.backend.read_state(Clone::clone);
        let now_secs = now_unix_secs();

        let offset = f64::from(-self.scroll_handle.offset().y.as_f32());
        let max = f64::from(self.scroll_handle.max_offset().y.as_f32());
        self.tab_bar = self.tab_bar.scrolled(offset, max);
        let header = render_header(self, &state, &palette, cx);
        let compact = window.viewport_size().width < px(shell::COMPACT_TABS_WIDTH);
        let tabs = render_tabs(self, &state, &palette, compact, cx);
        let stats_strip = render_stats_strip(self, &state, &palette, cx);
        let page = self.render_route(&state, &palette, now_secs, cx);

        let main = div()
            .id("anvil-scroll")
            .track_scroll(&self.scroll_handle)
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .max_w(px(1200.0))
                    .mx_auto()
                    .px(px(20.0))
                    .py(px(16.0))
                    .flex()
                    .flex_col()
                    .child(stats_strip)
                    .child(page),
            );

        let mut root = div()
            .id("anvil-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(UI_FONT)
            .bg(hsla(palette.bg))
            .text_color(hsla(palette.fg))
            .child(header)
            .child(tabs)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .child(main)
                    .when(self.tab_bar.under, |el| el.child(top_fade(&palette))),
            );

        if let Some(sheet) = self.ui.sheet {
            root = root.child(render_sheet(self, &state, sheet, &palette, cx));
        }
        root
    }
}
