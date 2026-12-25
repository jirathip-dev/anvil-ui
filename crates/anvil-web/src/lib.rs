#![allow(
    clippy::must_use_candidate,
    clippy::needless_pass_by_value,
    reason = "Leptos #[component] macros generate owned-prop view functions"
)]

pub mod app;
pub mod browser;
pub mod components;
mod default_branch;
mod live;
pub mod marks;
#[cfg(target_arch = "wasm32")]
mod scroll;
pub mod state;
pub mod views;

/// WASM entry point mounted automatically into `#app` when `/@/anvil_web.js` loads.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    use leptos::prelude::*;
    use wasm_bindgen::JsCast;

    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Some(root) = doc
        .get_element_by_id("app")
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    root.set_text_content(Some(""));
    mount_to(root, app::App).forget();
    scroll::follow();
}

#[cfg(test)]
pub(crate) fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        if let std::task::Poll::Ready(val) = fut.as_mut().poll(&mut cx) {
            return val;
        }
    }
}

#[cfg(test)]
mod tests {
    use anvil_client::{
        DEFAULT_COLLAPSE_LINES, DiffMode, MergeConfirmation, Palette, Route, SchemeChoice,
        TreeEntry, WebRoute, parse_url,
    };

    use crate::state::WebPrefs;
    use crate::views::code::sort_tree_entries;

    #[test]
    fn default_prefs_match_web_ui_contract_without_allow_main() {
        let prefs = WebPrefs::default();
        assert_eq!(prefs.actor, "ui");
        assert_eq!(prefs.scheme, SchemeChoice::Auto);
        assert_eq!(prefs.diff, DiffMode::Unified);
        assert_eq!(prefs.collapse_lines, DEFAULT_COLLAPSE_LINES);
        assert!(MergeConfirmation::build("main", "", Some(prefs.actor.clone())).is_err());
        assert!(MergeConfirmation::build("main", "main", Some(prefs.actor)).is_ok());
    }

    #[test]
    fn single_repo_pr_route_does_not_require_capabilities_before_loading() {
        let parsed = parse_url("/anvil-ui/pulls/59/files", "", "#c7");
        assert!(!parsed.needs_caps());
        assert_eq!(parsed.repo(), Some("anvil-ui"));
        assert!(matches!(
            parsed,
            WebRoute::Known(Route::PrDetail {
                number: 59,
                target_comment: Some(7),
                ..
            })
        ));
    }

    #[test]
    fn tree_entries_sort_directories_before_files_case_insensitively() {
        let entry = |name: &str, kind: &str| TreeEntry {
            name: name.to_owned(),
            path: name.to_owned(),
            kind: kind.to_owned(),
            mode: "100644".to_owned(),
            size: Some(10),
            sha: "abc1234".to_owned(),
        };
        let sorted = sort_tree_entries(vec![
            entry("README.md", "blob"),
            entry("src", "tree"),
            entry("Cargo.toml", "blob"),
            entry("crates", "tree"),
        ]);
        let names: Vec<&str> = sorted.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["crates", "src", "Cargo.toml", "README.md"]);
    }

    #[test]
    fn palette_css_decls_match_app_css_token_names() {
        let dark = Palette::clean_dark();
        let decls = dark.css_decls();
        let props: Vec<&str> = decls.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            props,
            vec![
                "color-scheme",
                "--bg",
                "--card",
                "--edge",
                "--line",
                "--scrim",
                "--fg",
                "--mute",
                "--l",
                "--link",
                "--g",
                "--a",
                "--r",
                "--p",
                "--c",
                "--open",
                "--check",
                "--lift-a",
                "--lift-b",
                "--add-bg",
                "--add-em",
                "--del-bg",
                "--del-em",
                "--hl",
                "--kw",
                "--ty",
                "--st",
                "--nu",
                "--mc",
                "--raised",
                "--sunk",
            ]
        );
        assert_eq!(dark.bg_hex(), "#161616");
    }
}
