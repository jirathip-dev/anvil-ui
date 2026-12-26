/// Follows page scrolling: the tab bar shrinks on the way down and the page fades under the title.
pub fn follow() {
    use anvil_client::look::TabBar;
    use wasm_bindgen::{JsCast, closure::Closure};

    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(root) = window.document().and_then(|doc| doc.document_element()) else {
        return;
    };
    let view = window.clone();
    let mut bar = TabBar::default();
    let on_scroll = Closure::<dyn FnMut()>::new(move || {
        let height = view.inner_height().ok().and_then(|h| h.as_f64());
        let max = f64::from(root.scroll_height()) - height.unwrap_or_default();
        let next = bar.scrolled(view.scroll_y().unwrap_or_default(), max);
        for (name, was, on) in [
            ("data-small", bar.small, next.small),
            ("data-under", bar.under, next.under),
        ] {
            if was != on {
                drop(root.toggle_attribute_with_force(name, on));
            }
        }
        bar = next;
    });
    let callback = on_scroll.as_ref().unchecked_ref();
    drop(window.add_event_listener_with_callback("scroll", callback));
    on_scroll.forget();
}
