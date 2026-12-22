//! Code search results view (`/:repo/search?q=`, `/?view=search&q=`) and Search modal (`.sheet.find`).

use crate::components::{Icon, icon};
use std::collections::BTreeMap;

use anvil_client::{
    ClientError, FileHit, LineMatch, RepoFailure, RepoInfo, Route, SearchEnterAction,
    match_segments, resolve_search_enter,
};
use leptos::prelude::*;

use crate::browser;
use crate::state::AppCtx;

#[derive(Clone)]
struct SearchPayload {
    files: Vec<FileHit>,
    matches: Vec<LineMatch>,
    truncated: bool,
    repos_failed: Vec<RepoFailure>,
    explicit_ref: Option<String>,
    repo_refs: BTreeMap<String, String>,
    scope_repo: Option<String>,
}

impl SearchPayload {
    fn has_hits(&self) -> bool {
        !self.files.is_empty() || !self.matches.is_empty()
    }

    fn hit_count(&self) -> usize {
        self.files.len() + self.matches.len()
    }
}

/// Resolves the Git ref used for a search result link in `repo`:
/// prefers the search response's explicit ref (single-repo search), then the repository's
/// default branch from `repo_refs`, and finally `"HEAD"` (never hardcoding `"main"`).
#[must_use]
pub fn resolve_search_ref<'a>(
    repo: &str,
    explicit_ref: Option<&'a str>,
    repo_refs: &'a BTreeMap<String, String>,
) -> &'a str {
    if let Some(r) = explicit_ref.map(str::trim).filter(|s| !s.is_empty()) {
        return r;
    }
    if let Some(r) = repo_refs
        .get(repo)
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return r;
    }
    "HEAD"
}

fn repo_refs_from_list(repos: &[RepoInfo]) -> BTreeMap<String, String> {
    repos
        .iter()
        .filter(|r| !r.default_branch.trim().is_empty())
        .map(|r| (r.name.clone(), r.default_branch.clone()))
        .collect()
}

/// Renders highlighted `<mark>` segments for a search needle.
pub fn render_highlighted(text: &str, needle: &str) -> AnyView {
    match_segments(text, needle)
        .into_iter()
        .map(|(seg, hit)| {
            if hit {
                view! { <mark>{seg}</mark> }.into_any()
            } else {
                seg.into_any()
            }
        })
        .collect_view()
        .into_any()
}

async fn fetch_search_payload(
    ctx: AppCtx,
    scope_repo: Option<String>,
    query: &str,
    min_len: usize,
    limit: usize,
) -> Result<Option<SearchPayload>, ClientError> {
    let trimmed = query.trim();
    if trimmed.len() < min_len {
        return Ok(None);
    }
    let client = ctx.client();
    let cached_repos = ctx.repos_cache.get_untracked();
    if let Some(r) = scope_repo {
        let res = client.search_repo(&r, trimmed, None, Some(limit)).await?;
        let explicit_ref = (!res.git_ref.trim().is_empty()).then_some(res.git_ref);
        let repo_refs = cached_repos.as_deref().map_or_default(repo_refs_from_list);
        Ok(Some(SearchPayload {
            files: res.files,
            matches: res.matches,
            truncated: res.truncated,
            repos_failed: Vec::new(),
            explicit_ref,
            repo_refs,
            scope_repo: Some(r),
        }))
    } else {
        let (search_res, repo_refs) = if let Some(repos) = cached_repos {
            let res = client.search_all(trimmed, Some(limit)).await?;
            (res, repo_refs_from_list(&repos))
        } else {
            let (search_out, repos_out) =
                tokio::join!(client.search_all(trimmed, Some(limit)), client.list_repos());
            let map = if let Ok(repos) = repos_out {
                let m = repo_refs_from_list(&repos);
                ctx.repos_cache.set(Some(repos));
                m
            } else {
                BTreeMap::new()
            };
            (search_out?, map)
        };
        Ok(Some(SearchPayload {
            files: search_res.files,
            matches: search_res.matches,
            truncated: search_res.truncated,
            repos_failed: search_res.repos_failed,
            explicit_ref: None,
            repo_refs,
            scope_repo: None,
        }))
    }
}

fn render_search_results(
    payload: SearchPayload,
    query: &str,
    more_href: Option<String>,
) -> AnyView {
    if !payload.has_hits() {
        return view! { <div class="empty">"no matches"</div> }.into_any();
    }
    let hit_count = payload.hit_count();
    let truncated = payload.truncated;
    let files_sec = (!payload.files.is_empty()).then(|| {
        render_file_hits(
            payload.files,
            payload.explicit_ref.as_deref(),
            &payload.repo_refs,
            payload.scope_repo.as_deref(),
            query,
        )
    });
    let lines_sec = (!payload.matches.is_empty()).then(|| {
        render_line_hits(
            payload.matches,
            payload.explicit_ref.as_deref(),
            &payload.repo_refs,
            payload.scope_repo.as_deref(),
            query,
        )
    });
    let more_link = more_href.map(|href| {
        let label = if truncated {
            "all results →".to_owned()
        } else {
            format!("all {hit_count} results →")
        };
        view! { <a class="row more" data-hit="" href=href>{label}</a> }
    });
    let trunc = (truncated && more_link.is_none()).then(|| {
        view! { <div class="empty small">"results truncated — refine your query to see more"</div> }
    });
    let failed = (!payload.repos_failed.is_empty()).then(|| {
        let names = payload
            .repos_failed
            .iter()
            .map(|f| format!("{} ({})", f.repo, f.error))
            .collect::<Vec<_>>()
            .join(", ");
        view! { <div class="err small">{format!("skipped repos: {names}")}</div> }
    });
    view! {
        {files_sec}
        {lines_sec}
        {more_link}
        {trunc}
        {failed}
    }
    .into_any()
}

fn render_file_hits(
    files: Vec<FileHit>,
    explicit_ref: Option<&str>,
    repo_refs: &BTreeMap<String, String>,
    scope_repo: Option<&str>,
    query: &str,
) -> AnyView {
    let count = files.len();
    view! {
        <h3 class="hits">{icon(Icon::File)}{format!("Files ({count})")}</h3>
        {files
            .into_iter()
            .map(|f| {
                let r = if f.repo.is_empty() { scope_repo.unwrap_or("").to_owned() } else { f.repo };
                let git_ref = resolve_search_ref(&r, explicit_ref, repo_refs);
                let href = Route::blob(&r, git_ref, &f.path, None).to_href();
                let show_repo = scope_repo.is_none() && !r.is_empty();
                let path_hl = render_highlighted(&f.path, query);
                view! {
                    <a class="row hit" data-hit="" href=href>
                        <span class="main">
                            <span class="rt">
                                {show_repo.then(|| view! { <span class="m">{format!("{r}/")}</span> })}
                                {path_hl}
                            </span>
                        </span>
                    </a>
                }
            })
            .collect_view()}
    }
    .into_any()
}

fn render_line_hits(
    matches: Vec<LineMatch>,
    explicit_ref: Option<&str>,
    repo_refs: &BTreeMap<String, String>,
    scope_repo: Option<&str>,
    query: &str,
) -> AnyView {
    let mut by_file: BTreeMap<(String, String), Vec<LineMatch>> = BTreeMap::new();
    for m in matches {
        let r = if m.repo.is_empty() {
            scope_repo.unwrap_or("").to_owned()
        } else {
            m.repo.clone()
        };
        by_file.entry((r, m.path.clone())).or_default().push(m);
    }
    let line_count: usize = by_file.values().map(Vec::len).sum();
    let show_repo = scope_repo.is_none();
    view! {
        <h3 class="hits">{icon(Icon::Code)}{format!("Lines ({line_count})")}</h3>
        {by_file
            .into_iter()
            .map(|((r, path), lines)| {
                let git_ref = resolve_search_ref(&r, explicit_ref, repo_refs);
                render_line_hit_group(&r, &path, lines, git_ref, show_repo, query)
            })
            .collect_view()}
    }
    .into_any()
}

fn render_line_hit_group(
    repo: &str,
    path: &str,
    lines: Vec<LineMatch>,
    def_ref: &str,
    show_repo: bool,
    query: &str,
) -> AnyView {
    let file_href = Route::blob(repo, def_ref, path, None).to_href();
    let header = if show_repo && !repo.is_empty() {
        format!("{repo}/{path}")
    } else {
        path.to_owned()
    };
    let rows = lines
        .into_iter()
        .map(|m| {
            let href = Route::blob(repo, def_ref, &m.path, Some(m.line)).to_href();
            let hl = render_highlighted(&m.text, query);
            view! {
                <a class="row hit line" data-hit="" href=href>
                    <span class="ln">{m.line}</span>
                    <code>{hl}</code>
                </a>
            }
        })
        .collect_view();
    view! {
        <div class="hitfile"><a href=file_href>{header}</a></div>
        {rows}
    }
    .into_any()
}

fn render_search_state(
    res: Option<Result<Option<SearchPayload>, ClientError>>,
    live_query: &str,
    active_query: &str,
    min_len: usize,
    empty_hint: &'static str,
    small: bool,
    more_href: Option<String>,
) -> AnyView {
    let cls = if small { "empty small" } else { "empty" };
    if live_query.trim().len() < min_len {
        return view! { <div class=cls>{empty_hint}</div> }.into_any();
    }
    if live_query != active_query {
        return view! { <div class=cls>"searching..."</div> }.into_any();
    }
    match res {
        None => view! { <div class=cls>"searching..."</div> }.into_any(),
        Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
        Some(Ok(None)) => view! { <div class=cls>{empty_hint}</div> }.into_any(),
        Some(Ok(Some(payload))) => render_search_results(payload, active_query, more_href),
    }
}

fn payload_loaded_hits(res: Option<Result<Option<SearchPayload>, ClientError>>) -> (bool, bool) {
    match res {
        Some(Ok(Some(payload))) => (true, payload.has_hits()),
        _ => (false, false),
    }
}

fn schedule_debounced(
    delay_ms: u64,
    timer: StoredValue<Option<browser::TimeoutHandle>, LocalStorage>,
    immediate: bool,
    apply: impl FnOnce() + 'static,
) {
    timer.set_value(None);
    if immediate || delay_ms == 0 {
        apply();
    } else {
        timer.set_value(Some(browser::set_timeout(delay_ms, apply)));
    }
}

fn handle_search_keydown(
    ev: &leptos::ev::KeyboardEvent,
    live_query: &str,
    active_query: &str,
    loaded: bool,
    has_hit: bool,
    cancel_timer: impl FnOnce(),
    open_full: impl FnOnce(),
) {
    let key = ev.key();
    if key == "ArrowDown" || key == "ArrowUp" {
        if browser::step_search_focus_dom(ev, key == "ArrowDown") {
            ev.prevent_default();
        }
        return;
    }
    if key != "Enter" || !browser::is_search_input_event(ev) || ev.is_composing() {
        return;
    }
    ev.prevent_default();
    cancel_timer();
    match resolve_search_enter(live_query, active_query, loaded, has_hit) {
        SearchEnterAction::OpenFirstHit => {
            if !browser::click_first_search_hit(ev) {
                open_full();
            }
        }
        SearchEnterAction::OpenFullSearch => open_full(),
        SearchEnterAction::None => {}
    }
}

type SearchTimer = StoredValue<Option<browser::TimeoutHandle>, LocalStorage>;

fn new_search_timer() -> SearchTimer {
    let timer: SearchTimer = StoredValue::new_local(None);
    on_cleanup(move || timer.set_value(None));
    timer
}

fn build_search_keydown(
    live: RwSignal<String>,
    active: RwSignal<String>,
    data: LocalResource<Result<Option<SearchPayload>, ClientError>>,
    timer: SearchTimer,
    open_full: impl Fn(String) + 'static,
) -> impl Fn(leptos::ev::KeyboardEvent) + 'static {
    move |ev: leptos::ev::KeyboardEvent| {
        let live_q = live.get_untracked();
        let active_q = active.get_untracked();
        let (loaded, has_hit) = payload_loaded_hits(data.get_untracked());
        handle_search_keydown(
            &ev,
            &live_q,
            &active_q,
            loaded,
            has_hit,
            || timer.set_value(None),
            || open_full(live_q.clone()),
        );
    }
}

/// Renders full-page search (`/:repo/search?q=` or `/?view=search&q=`).
#[component]
pub fn SearchView(repo: Option<String>, query: String) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    if !ctx.caps.get().supports_browse() {
        return view! { <div class="empty">"code search is not enabled on this server"</div> }
            .into_any();
    }
    let input = RwSignal::new(query.clone());
    let submitted = RwSignal::new(query);
    let repo_stored = StoredValue::new(repo.clone());
    let timer = new_search_timer();
    let data = LocalResource::new(move || {
        let q = submitted.get();
        let r_opt = repo_stored.get_value();
        async move { fetch_search_payload(ctx, r_opt, &q, 1, 100).await }
    });
    let commit = move |q: String| commit_page_search(repo_stored, submitted, q);
    let on_keydown = build_search_keydown(input, submitted, data, timer, commit);
    let on_input = move |ev: leptos::ev::Event| {
        let val = event_target_value(&ev);
        input.set(val.clone());
        let delay = ctx.prefs.get_untracked().search_delay_ms;
        let immediate = val.trim().is_empty();
        schedule_debounced(delay, timer, immediate, move || commit(val));
    };
    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        timer.set_value(None);
        commit(input.get_untracked());
    };
    let placeholder = match repo {
        Some(ref r) => format!("search in {r}..."),
        None => "search across all repos...".to_owned(),
    };
    view! {
        <div on:keydown=on_keydown>
            <form class="bar" on:submit=on_submit>
                <input
                    class="filter grow"
                    type="search"
                    data-search="page"
                    placeholder=placeholder
                    prop:value=move || input.get()
                    on:input=on_input
                />
                <button type="submit" data-submit="1">"search"</button>
            </form>
            {move || render_search_state(
                data.get(), &input.get(), &submitted.get(), 1, "type a query to search code", false, None,
            )}
        </div>
    }
    .into_any()
}

fn commit_page_search(
    repo_stored: StoredValue<Option<String>>,
    submitted: RwSignal<String>,
    q: String,
) {
    let href = Route::Search {
        repo: repo_stored.get_value(),
        query: q.clone(),
    }
    .to_href();
    browser::set_url(&href, true);
    let _ = submitted.try_set(q);
}

/// Top-dropping Search modal sheet (`.sheet.find`) opened via `/` or `⌘K`.
#[component]
pub fn SearchModal() -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    let current_repo = ctx.web_route.get_untracked().repo().map(str::to_owned);
    let scope_all = RwSignal::new(current_repo.is_none());
    let query = RwSignal::new(String::new());
    let debounced_query = RwSignal::new(String::new());
    let repo_stored = StoredValue::new(current_repo.clone());
    let timer = new_search_timer();
    let data = LocalResource::new(move || {
        let q = debounced_query.get();
        let all = scope_all.get();
        let r_opt = if all { None } else { repo_stored.get_value() };
        async move { fetch_search_payload(ctx, r_opt, &q, 2, 30).await }
    });
    let navigate_full = move |q: String| {
        let target_repo = (!scope_all.get_untracked())
            .then(|| repo_stored.get_value())
            .flatten();
        ctx.navigate_route(&Route::Search {
            repo: target_repo,
            query: q,
        });
    };
    let on_keydown = build_search_keydown(query, debounced_query, data, timer, navigate_full);
    let on_input = move |ev: leptos::ev::Event| {
        let val = event_target_value(&ev);
        query.set(val.clone());
        let delay = ctx.prefs.get_untracked().search_delay_ms;
        let immediate = val.trim().len() < 2;
        schedule_debounced(delay, timer, immediate, move || {
            let _ = debounced_query.try_set(val);
        });
    };
    let open_full = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        timer.set_value(None);
        navigate_full(query.get_untracked());
    };
    view! {
        <div on:keydown=on_keydown>
            <form on:submit=open_full>
                <div class="bar tight">
                    <input
                        class="filter grow"
                        type="search"
                        data-search="sheet"
                        autofocus=true
                        placeholder="search code (enter for first hit / full results)..."
                        prop:value=move || query.get()
                        on:input=on_input
                    />
                    {render_modal_scope_button(current_repo, scope_all)}
                    <button type="button" on:click=move |_| ctx.sheet.set(None)>"esc"</button>
                </div>
            </form>
            {move || render_modal_results(data, query, debounced_query, scope_all, repo_stored)}
        </div>
    }
    .into_any()
}

fn render_modal_scope_button(
    current_repo: Option<String>,
    scope_all: RwSignal<bool>,
) -> Option<AnyView> {
    current_repo.map(|r| {
        view! {
            <button
                type="button"
                class:on=move || !scope_all.get()
                on:click=move |_| scope_all.update(|v| *v = !*v)
            >
                {move || if scope_all.get() { "all repos".to_owned() } else { r.clone() }}
            </button>
        }
        .into_any()
    })
}

fn render_modal_results(
    data: LocalResource<Result<Option<SearchPayload>, ClientError>>,
    query: RwSignal<String>,
    debounced_query: RwSignal<String>,
    scope_all: RwSignal<bool>,
    repo_stored: StoredValue<Option<String>>,
) -> AnyView {
    let live = query.get();
    let active = debounced_query.get();
    let target_repo = (!scope_all.get())
        .then(|| repo_stored.get_value())
        .flatten();
    let more_href = (!active.trim().is_empty()).then(|| {
        Route::Search {
            repo: target_repo,
            query: active.clone(),
        }
        .to_href()
    });
    render_search_state(
        data.get(),
        &live,
        &active,
        2,
        "type at least 2 characters to search",
        true,
        more_href,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use anvil_client::{SearchFocusTarget, step_search_focus};

    #[test]
    fn global_search_resolves_repo_default_branch_or_head_never_main() {
        let mut refs = BTreeMap::new();
        refs.insert("legacy".to_owned(), "master".to_owned());
        refs.insert("deploy".to_owned(), "staging".to_owned());
        refs.insert("empty_branch".to_owned(), "   ".to_owned());

        assert_eq!(resolve_search_ref("legacy", None, &refs), "master");
        assert_eq!(resolve_search_ref("deploy", None, &refs), "staging");
        assert_eq!(resolve_search_ref("empty_branch", None, &refs), "HEAD");
        assert_eq!(resolve_search_ref("unknown", None, &refs), "HEAD");

        // Explicit ref from single-repo search takes precedence over repo default branch.
        assert_eq!(
            resolve_search_ref("legacy", Some("release/v2"), &refs),
            "release/v2"
        );
        // Empty explicit ref falls back to repo default branch, then HEAD.
        assert_eq!(resolve_search_ref("legacy", Some(""), &refs), "master");
        assert_eq!(resolve_search_ref("unknown", Some(""), &refs), "HEAD");
    }

    #[test]
    fn search_debounce_defers_nonzero_delay_and_flushes_immediately_when_zero_or_short() {
        let owner = Owner::new();
        owner.with(|| {
            let timer: StoredValue<Option<browser::TimeoutHandle>, LocalStorage> =
                StoredValue::new_local(None);
            let fired = RwSignal::new(0_u32);

            // Non-zero delay with qualifying input does not fire synchronously.
            schedule_debounced(200, timer, false, move || {
                fired.update(|n| *n += 1);
            });
            assert_eq!(fired.get_untracked(), 0);
            assert!(timer.with_value(Option::is_some));

            // Short/cleared input (`immediate = true`) cancels pending timer and applies now.
            schedule_debounced(200, timer, true, move || {
                fired.update(|n| *n += 1);
            });
            assert_eq!(fired.get_untracked(), 1);
            assert!(timer.with_value(Option::is_none));

            // Zero configured delay applies immediately.
            schedule_debounced(0, timer, false, move || {
                fired.update(|n| *n += 1);
            });
            assert_eq!(fired.get_untracked(), 2);
        });
    }

    #[test]
    fn search_enter_and_arrow_focus_match_loaded_freshness() {
        let loaded_with_hit = payload_loaded_hits(Some(Ok(Some(SearchPayload {
            files: vec![FileHit {
                repo: "anvil-ui".into(),
                path: "src/lib.rs".into(),
            }],
            matches: Vec::new(),
            truncated: false,
            repos_failed: Vec::new(),
            explicit_ref: None,
            repo_refs: BTreeMap::new(),
            scope_repo: Some("anvil-ui".into()),
        }))));
        assert_eq!(loaded_with_hit, (true, true));
        assert_eq!(
            resolve_search_enter("lib", "lib", loaded_with_hit.0, loaded_with_hit.1),
            SearchEnterAction::OpenFirstHit
        );
        // Typing while debounce is still pending (live != active) opens full search instead of stale hit.
        assert_eq!(
            resolve_search_enter("lib.rs", "lib", loaded_with_hit.0, loaded_with_hit.1),
            SearchEnterAction::OpenFullSearch
        );
        // Arrow navigation cycles between input and hit rows cleanly.
        assert_eq!(
            step_search_focus(None, 3, true),
            Some(SearchFocusTarget::Hit(0))
        );
        assert_eq!(
            step_search_focus(Some(0), 3, true),
            Some(SearchFocusTarget::Hit(1))
        );
        assert_eq!(
            step_search_focus(Some(0), 3, false),
            Some(SearchFocusTarget::Input)
        );
    }
}
