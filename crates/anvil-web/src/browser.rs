use anvil_client::Palette;

#[cfg(target_arch = "wasm32")]
use anvil_client::{
    GO_CHORD_TIMEOUT_MS, KeyAction, KeyInput, KeyState, SearchFocusTarget, step, step_search_focus,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::closure::Closure;

/// Loopback origin used when `window.location` has no usable origin.
pub const FALLBACK_ORIGIN: &str = "http://127.0.0.1:7781";

pub(crate) fn confirm_exit(message: &str) -> bool {
    web_sys::window().is_some_and(|w| w.confirm_with_message(message).unwrap_or(false))
}

/// Current browser origin (e.g. `http://127.0.0.1:7781`).
#[must_use]
pub fn origin() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .filter(|o| !o.is_empty() && o != "null")
            .unwrap_or_else(|| FALLBACK_ORIGIN.to_owned())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        FALLBACK_ORIGIN.to_owned()
    }
}

/// Current `(pathname, search, hash)` from `window.location`.
#[must_use]
pub fn current_location() -> (String, String, String) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(loc) = web_sys::window().map(|w| w.location()) {
            return (
                loc.pathname().unwrap_or_else(|_| "/".to_owned()),
                loc.search().unwrap_or_default(),
                loc.hash().unwrap_or_default(),
            );
        }
    }
    ("/".to_owned(), String::new(), String::new())
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Restore {
    Idle,
    Traversing { index: i32, hashchanges: u8 },
    Settling { hashchanges: u8 },
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static HISTORY_CURSOR: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static RESTORE: std::cell::Cell<Restore> = const { std::cell::Cell::new(Restore::Idle) };
    static RESTORE_FROM_HASH: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

#[cfg(target_arch = "wasm32")]
fn history() -> Option<web_sys::History> {
    web_sys::window().and_then(|w| w.history().ok())
}

#[cfg(target_arch = "wasm32")]
fn entry_index() -> Option<i32> {
    history()?.state().ok()?.as_string()?.parse().ok()
}

#[cfg(target_arch = "wasm32")]
fn history_state(index: i32) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(&index.to_string())
}

#[cfg(target_arch = "wasm32")]
fn stamp_entry(index: i32) {
    if let Some(history) = history() {
        drop(history.replace_state_with_url(&history_state(index), "", None));
    }
    HISTORY_CURSOR.set(index);
    RESTORE.set(Restore::Idle);
}

#[cfg(target_arch = "wasm32")]
fn restoring_history(hashchange: bool) -> bool {
    let next = match RESTORE.get() {
        Restore::Idle => return false,
        Restore::Traversing { index, hashchanges } if hashchange => Restore::Traversing {
            index,
            hashchanges: hashchanges.saturating_add(1),
        },
        Restore::Traversing { index, hashchanges } if entry_index() == Some(index) => {
            let moved_hash = RESTORE_FROM_HASH.with_borrow(|from| *from != current_location().2);
            Restore::Settling {
                hashchanges: u8::from(moved_hash)
                    .saturating_mul(2)
                    .saturating_sub(hashchanges),
            }
        }
        traversing @ Restore::Traversing { .. } => traversing,
        Restore::Settling { hashchanges } if hashchange && hashchanges > 0 => Restore::Settling {
            hashchanges: hashchanges - 1,
        },
        Restore::Settling { .. } => {
            RESTORE.set(Restore::Idle);
            return false;
        }
    };
    RESTORE.set(match next {
        Restore::Settling { hashchanges: 0 } => Restore::Idle,
        other => other,
    });
    true
}

/// Updates browser URL via History API (`pushState` or `replaceState`).
pub fn set_url(href: &str, replace: bool) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(history) = history() {
            let index = HISTORY_CURSOR.get();
            let next = if replace { index } else { index + 1 };
            HISTORY_CURSOR.set(next);
            let state = history_state(next);
            if replace {
                drop(history.replace_state_with_url(&state, "", Some(href)));
            } else {
                drop(history.push_state_with_url(&state, "", Some(href)));
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (href, replace);
    }
}

/// Settles a browser history move, keeping the new entry or returning to the entry an open sheet protects.
pub fn settle_history_move(accepted: bool) {
    #[cfg(target_arch = "wasm32")]
    {
        let index = HISTORY_CURSOR.get();
        let at = entry_index();
        if accepted {
            stamp_entry(at.unwrap_or(index + 1));
            return;
        }
        let delta = at.map_or(-1, |at| index - at);
        if delta != 0
            && let Some(history) = history()
        {
            RESTORE_FROM_HASH.set(current_location().2);
            RESTORE.set(Restore::Traversing {
                index,
                hashchanges: 0,
            });
            drop(history.go_with_delta(delta));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = accepted;
    }
}

/// Updates `document.title`.
pub fn set_title(title: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            doc.set_title(title);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = title;
    }
}

/// Applies all CSS custom properties for `palette` on `document.documentElement.style` via CSSOM and updates `<meta name="theme-color">`.
pub fn apply_palette(palette: &Palette) {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        if let Some(root) = doc
            .document_element()
            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let style = root.style();
            for (prop, val) in palette.css_decls() {
                drop(style.set_property(prop, &val));
            }
        }
        if let Ok(Some(meta)) = doc.query_selector("meta[name='theme-color']") {
            drop(meta.set_attribute("content", &palette.bg_hex()));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = palette;
    }
}

/// True when OS/browser matches `(prefers-color-scheme: dark)`.
#[must_use]
pub fn prefers_dark() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
            .is_none_or(|mq| mq.matches())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        true
    }
}

/// True when viewport matches `(min-width: 900px)`.
#[must_use]
pub fn is_wide() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.match_media("(min-width: 900px)").ok().flatten())
            .is_some_and(|mq| mq.matches())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        true
    }
}

/// True when the page tab is currently hidden.
#[must_use]
pub fn is_hidden() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.visibility_state() == web_sys::VisibilityState::Hidden)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

#[must_use]
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "Date.now() milliseconds divided by 1000 fits in i64 for billions of years"
)]
/// Current Unix timestamp in seconds.
pub fn now_secs() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Date::now() / 1_000.0) as i64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    }
}

#[must_use]
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Date.now() is a non-negative millisecond epoch timestamp"
)]
/// Current timestamp in milliseconds for keyboard chord timeouts.
pub fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now().max(0.0) as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

/// Reads from `localStorage` (`local = true`) or `sessionStorage` (`local = false`).
#[must_use]
pub fn storage_get(local: bool, key: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = browser_storage(local)?;
        storage.get_item(key).ok().flatten()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (local, key);
        None
    }
}

/// Writes to `localStorage` or `sessionStorage`.
pub fn storage_set(local: bool, key: &str, value: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = browser_storage(local) {
            drop(storage.set_item(key, value));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (local, key, value);
    }
}

/// Removes an item from `localStorage` or `sessionStorage`.
pub fn storage_remove(local: bool, key: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = browser_storage(local) {
            drop(storage.remove_item(key));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (local, key);
    }
}

#[cfg(target_arch = "wasm32")]
fn browser_storage(local: bool) -> Option<web_sys::Storage> {
    let w = web_sys::window()?;
    if local {
        w.local_storage().ok().flatten()
    } else {
        w.session_storage().ok().flatten()
    }
}

/// Keep the active repository tab in the horizontal viewport without resetting page scroll.
pub fn reveal_tab() {
    #[cfg(target_arch = "wasm32")]
    if let Some(tab) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(".repo-tabs a.on").ok().flatten())
    {
        let opts = web_sys::ScrollIntoViewOptions::new();
        opts.set_block(web_sys::ScrollLogicalPosition::Nearest);
        opts.set_inline(web_sys::ScrollLogicalPosition::Nearest);
        tab.scroll_into_view_with_scroll_into_view_options(&opts);
    }
}

/// Scrolls the element with `id` into view (centered), returning whether it existed.
pub fn scroll_to_id(id: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(id))
        else {
            return false;
        };
        let opts = web_sys::ScrollIntoViewOptions::new();
        opts.set_block(web_sys::ScrollLogicalPosition::Center);
        opts.set_behavior(web_sys::ScrollBehavior::Auto);
        el.scroll_into_view_with_scroll_into_view_options(&opts);
        true
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = id;
        false
    }
}

/// Schedules a one-shot callback on the next browser animation frame.
pub fn schedule_next_frame(cb: impl FnOnce() + 'static) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(window) = web_sys::window() {
            let func = Closure::once_into_js(cb);
            drop(window.request_animation_frame(func.unchecked_ref()));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = cb;
    }
}

/// Scrolls window back to top `(0, 0)`.
pub fn scroll_to_top() {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(w) = web_sys::window() {
            w.scroll_to_with_x_and_y(0.0, 0.0);
        }
    }
}

/// Focuses the first element matching a CSS selector.
pub fn focus_selector(selector: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.query_selector(selector).ok().flatten())
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        {
            drop(el.focus());
            return true;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = selector;
    }
    false
}

/// Blurs the currently active DOM element.
pub fn blur_active() {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.active_element())
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        {
            drop(el.blur());
        }
    }
}

/// Moves keyboard focus across selectable `.row` elements (`j`/`k`).
pub fn step_row_focus(delta: i32) {
    step_focus_in("main a.row, main .row a.main, .sheet a.row", delta, false);
}

/// Activates (clicks) the currently focused row link (`o` / `enter`).
pub fn open_focused_row() {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(active) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.active_element())
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        if active.matches("a.row, .row a.main").unwrap_or(false) {
            active.click();
        }
    }
}

/// Steps viewport focus between diff `.file` sections (`n` / `p`).
pub fn step_diff_file(delta: i8) {
    step_focus_in("main .file .fh button.ftog", i32::from(delta), true);
}

fn step_focus_in(selector: &str, delta: i32, align_start: bool) {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let Ok(list) = doc.query_selector_all(selector) else {
            return;
        };
        let len = list.length();
        if len == 0 {
            return;
        }
        let active = doc.active_element();
        let current = (0..len).find(|&i| {
            list.item(i).is_some_and(|node| {
                active
                    .as_ref()
                    .is_some_and(|a| <web_sys::Element as AsRef<web_sys::Node>>::as_ref(a) == &node)
            })
        });
        let next = match (current, delta >= 0) {
            (None, true) => 0,
            (None, false) => len - 1,
            (Some(idx), true) => (idx + 1).min(len - 1),
            (Some(idx), false) => idx.saturating_sub(1),
        };
        if let Some(el) = list
            .item(next)
            .and_then(|n| n.dyn_into::<web_sys::HtmlElement>().ok())
        {
            drop(el.focus());
            let opts = web_sys::ScrollIntoViewOptions::new();
            opts.set_block(if align_start {
                web_sys::ScrollLogicalPosition::Start
            } else {
                web_sys::ScrollLogicalPosition::Nearest
            });
            el.scroll_into_view_with_scroll_into_view_options(&opts);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (selector, delta, align_start);
    }
}

/// Toggles collapse on the currently focused diff file (`x`).
pub fn toggle_active_diff_file() {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        if let Some(active) = doc.active_element()
            && let Ok(Some(file)) = active.closest(".file")
            && let Ok(Some(btn)) = file.query_selector("button.ftog")
            && let Ok(el) = btn.dyn_into::<web_sys::HtmlElement>()
        {
            el.click();
            return;
        }
        if let Ok(Some(btn)) = doc.query_selector("main .file .fh button.ftog")
            && let Ok(el) = btn.dyn_into::<web_sys::HtmlElement>()
        {
            el.click();
        }
    }
}

/// Clicks the primary submit button inside the form containing the currently focused element (`⌘Enter`).
pub fn submit_focused_form() {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(active) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.active_element())
        else {
            return;
        };
        if let Ok(Some(scope)) = active.closest(".composer, .edit, form, .sheet")
            && let Ok(Some(btn)) = scope.query_selector("button[data-submit]:not([disabled])")
            && let Ok(el) = btn.dyn_into::<web_sys::HtmlElement>()
        {
            el.click();
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[allow(
    clippy::too_many_arguments,
    reason = "single top-level browser listener registration entry point"
)]
/// Registers persistent top-level browser listeners (`popstate`, `hashchange`, media queries, `visibilitychange`, SPA link click interception, global keyboard shortcuts, and user scroll).
pub fn install_listeners(
    on_url_change: impl Fn(String, String, String) + 'static,
    on_dark_change: impl Fn(bool) + 'static,
    on_wide_change: impl Fn(bool) + 'static,
    on_visibility_change: impl Fn(bool) + 'static,
    on_navigate: impl Fn(String) + 'static,
    on_key: impl Fn(KeyAction) + 'static,
    on_user_scroll: impl Fn() + 'static,
) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(doc) = window.document() else {
        return;
    };
    install_location_and_media_listeners(
        &window,
        &doc,
        on_url_change,
        on_dark_change,
        on_wide_change,
        on_visibility_change,
    );
    install_spa_click_listener(&doc, on_navigate);
    install_keydown_listener(&window, on_key);
    install_user_scroll_listener(&window, on_user_scroll);
}

#[cfg(target_arch = "wasm32")]
fn install_user_scroll_listener(window: &web_sys::Window, on_user_scroll: impl Fn() + 'static) {
    let cb = std::rc::Rc::new(on_user_scroll);
    for event_name in ["wheel", "touchmove"] {
        let cb_clone = std::rc::Rc::clone(&cb);
        let closure = Closure::<dyn FnMut()>::new(move || {
            cb_clone();
        });
        drop(window.add_event_listener_with_callback(event_name, closure.as_ref().unchecked_ref()));
        closure.forget();
    }
}

#[cfg(target_arch = "wasm32")]
fn install_location_and_media_listeners(
    window: &web_sys::Window,
    doc: &web_sys::Document,
    on_url_change: impl Fn(String, String, String) + 'static,
    on_dark_change: impl Fn(bool) + 'static,
    on_wide_change: impl Fn(bool) + 'static,
    on_visibility_change: impl Fn(bool) + 'static,
) {
    let url_cb = std::rc::Rc::new(on_url_change);
    stamp_entry(entry_index().unwrap_or(0));
    for event_name in ["popstate", "hashchange"] {
        let cb = std::rc::Rc::clone(&url_cb);
        let closure = Closure::<dyn FnMut()>::new(move || {
            if restoring_history(event_name == "hashchange") {
                return;
            }
            let (p, s, h) = current_location();
            cb(p, s, h);
        });
        drop(window.add_event_listener_with_callback(event_name, closure.as_ref().unchecked_ref()));
        closure.forget();
    }
    bind_media_listener(window, "(prefers-color-scheme: dark)", on_dark_change);
    bind_media_listener(window, "(min-width: 900px)", on_wide_change);
    let doc_vis = doc.clone();
    let closure = Closure::<dyn FnMut()>::new(move || {
        on_visibility_change(doc_vis.visibility_state() == web_sys::VisibilityState::Hidden);
    });
    drop(
        doc.add_event_listener_with_callback("visibilitychange", closure.as_ref().unchecked_ref()),
    );
    closure.forget();
}

#[cfg(target_arch = "wasm32")]
fn bind_media_listener(window: &web_sys::Window, query: &str, on_change: impl Fn(bool) + 'static) {
    if let Ok(Some(mq)) = window.match_media(query) {
        let mq_clone = mq.clone();
        let closure = Closure::<dyn FnMut()>::new(move || {
            on_change(mq_clone.matches());
        });
        drop(mq.add_event_listener_with_callback("change", closure.as_ref().unchecked_ref()));
        closure.forget();
    }
}

#[cfg(target_arch = "wasm32")]
fn install_spa_click_listener(doc: &web_sys::Document, on_navigate: impl Fn(String) + 'static) {
    let origin_now = origin();
    let closure = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |ev: web_sys::MouseEvent| {
        if ev.default_prevented()
            || ev.button() != 0
            || ev.meta_key()
            || ev.ctrl_key()
            || ev.shift_key()
            || ev.alt_key()
        {
            return;
        }
        let Some(target) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let Ok(Some(anchor)) = target.closest("a[href]") else {
            return;
        };
        if anchor.has_attribute("download")
            || anchor
                .get_attribute("target")
                .is_some_and(|t| !t.is_empty() && t != "_self")
        {
            return;
        }
        let Some(href) = anchor.get_attribute("href") else {
            return;
        };
        if href.is_empty() || href.starts_with('#') {
            return;
        }
        if let Ok(url) = web_sys::Url::new_with_base(&href, &origin_now) {
            if url.origin() != origin_now {
                return;
            }
            let path = url.pathname();
            if path.starts_with("/api/") || path.starts_with("/@/") {
                return;
            }
            ev.prevent_default();
            let next = format!("{}{}{}", path, url.search(), url.hash());
            on_navigate(next);
        }
    });
    drop(doc.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref()));
    closure.forget();
}

#[cfg(target_arch = "wasm32")]
fn install_keydown_listener(window: &web_sys::Window, on_key: impl Fn(KeyAction) + 'static) {
    let state = std::cell::Cell::new(KeyState::default());
    let closure =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |ev: web_sys::KeyboardEvent| {
            if ev.default_prevented() || ev.is_composing() {
                return;
            }
            let key = ev.key();
            let input = KeyInput {
                key: &key,
                ctrl: ev.ctrl_key(),
                meta: ev.meta_key(),
                alt: ev.alt_key(),
                typing: is_typing_target(&ev),
                now_ms: now_ms(),
            };
            let (next_state, action) = step(state.get(), &input, GO_CHORD_TIMEOUT_MS);
            state.set(next_state);
            if let Some(act) = action {
                if act == KeyAction::Open && key.eq_ignore_ascii_case("enter") {
                    let is_row = web_sys::window()
                        .and_then(|w| w.document())
                        .and_then(|d| d.active_element())
                        .is_some_and(|e| e.matches("a.row, .row a.main").unwrap_or(false));
                    if !is_row {
                        return;
                    }
                }
                ev.prevent_default();
                on_key(act);
            }
        });
    drop(window.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref()));
    closure.forget();
}

#[cfg(target_arch = "wasm32")]
fn is_typing_target(ev: &web_sys::KeyboardEvent) -> bool {
    let Some(el) = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return false;
    };
    let tag = el.tag_name();
    tag.eq_ignore_ascii_case("INPUT")
        || tag.eq_ignore_ascii_case("TEXTAREA")
        || tag.eq_ignore_ascii_case("SELECT")
        || el
            .get_attribute("contenteditable")
            .is_some_and(|v| !v.eq_ignore_ascii_case("false"))
}

/// Schedules a repeating interval callback on `window` (for 30s relative time ticks).
#[cfg(target_arch = "wasm32")]
pub fn set_interval(ms: i32, cb: impl FnMut() + 'static) {
    if let Some(window) = web_sys::window() {
        let closure = Closure::<dyn FnMut()>::new(cb);
        drop(
            window.set_interval_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                ms,
            ),
        );
        closure.forget();
    }
}

/// Cancellable one-shot browser timeout handle.  Dropping this handle cancels any pending `setTimeout` and frees the JS closure without leaks. Never drop this handle from inside its own callback.
pub struct TimeoutHandle {
    #[cfg(target_arch = "wasm32")]
    id: Option<i32>,
    #[cfg(target_arch = "wasm32")]
    _closure: Option<Closure<dyn FnMut()>>,
}

#[cfg(target_arch = "wasm32")]
impl Drop for TimeoutHandle {
    fn drop(&mut self) {
        if let Some(id) = self.id.take()
            && let Some(window) = web_sys::window()
        {
            window.clear_timeout_with_handle(id);
        }
    }
}

/// Schedules a cancellable one-shot callback on `window` after `ms` milliseconds.
#[must_use]
pub fn set_timeout(ms: u64, cb: impl FnOnce() + 'static) -> TimeoutHandle {
    #[cfg(target_arch = "wasm32")]
    {
        let mut cell = Some(cb);
        let closure = Closure::<dyn FnMut()>::new(move || {
            if let Some(f) = cell.take() {
                f();
            }
        });
        let clamped_ms = i32::try_from(ms).unwrap_or(i32::MAX);
        let id = web_sys::window().and_then(|window| {
            window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    closure.as_ref().unchecked_ref(),
                    clamped_ms,
                )
                .ok()
        });
        TimeoutHandle {
            id,
            _closure: Some(closure),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (ms, cb);
        TimeoutHandle {}
    }
}

/// Returns `true` when `ev.target` is a `[data-search]` input box.
#[must_use]
pub fn is_search_input_event(ev: &web_sys::KeyboardEvent) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        ev.target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| el.has_attribute("data-search"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ev;
        false
    }
}

/// Steps keyboard focus between `[data-search]` input and `[data-hit]` result rows inside the nearest `.sheet` or `main` container. Returns `true` when focus moved.
pub fn step_search_focus_dom(ev: &web_sys::KeyboardEvent, down: bool) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(target) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        else {
            return false;
        };
        let is_box = target.has_attribute("data-search");
        if !is_box && !target.has_attribute("data-hit") {
            return false;
        }
        let scope = target
            .closest(".sheet")
            .ok()
            .flatten()
            .or_else(|| target.closest("main").ok().flatten());
        let Some(scope) = scope else {
            return false;
        };
        let Ok(hits) = scope.query_selector_all("[data-hit]") else {
            return false;
        };
        let len = usize::try_from(hits.length()).unwrap_or(0);
        let current = if is_box {
            None
        } else {
            let target_node: &web_sys::Node = target.as_ref();
            (0..hits.length())
                .find(|&i| hits.item(i).is_some_and(|n| &n == target_node))
                .and_then(|i| usize::try_from(i).ok())
        };
        let Some(dest) = step_search_focus(current, len, down) else {
            return false;
        };
        let next_el: Option<web_sys::HtmlElement> = match dest {
            SearchFocusTarget::Input => scope
                .query_selector("[data-search]")
                .ok()
                .flatten()
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()),
            SearchFocusTarget::Hit(idx) => u32::try_from(idx)
                .ok()
                .and_then(|i| hits.item(i))
                .and_then(|n| n.dyn_into::<web_sys::HtmlElement>().ok()),
        };
        if let Some(el) = next_el {
            drop(el.focus());
            let opts = web_sys::ScrollIntoViewOptions::new();
            opts.set_block(web_sys::ScrollLogicalPosition::Nearest);
            el.scroll_into_view_with_scroll_into_view_options(&opts);
            return true;
        }
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (ev, down);
        false
    }
}

/// Clicks the first `[data-hit]` result inside the nearest `.sheet` or `main` container.
pub fn click_first_search_hit(ev: &web_sys::KeyboardEvent) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(target) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        else {
            return false;
        };
        let scope = target
            .closest(".sheet")
            .ok()
            .flatten()
            .or_else(|| target.closest("main").ok().flatten());
        if let Some(el) = scope
            .and_then(|s| s.query_selector("[data-hit]").ok().flatten())
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
        {
            el.click();
            return true;
        }
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ev;
        false
    }
}
