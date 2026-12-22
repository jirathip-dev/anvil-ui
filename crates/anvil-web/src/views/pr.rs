//! Pull Request detail view (`/:repo/pulls/:n`, `/files`, `/checks`).

use crate::components::{Icon, icon};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use anvil_client::{
    CheckClass, CheckRun, ClientError, DiffFile, ForgeEvent, IssueComment, LineAnchor, MdContext,
    PrDiffCache, PrTab, PrTimelineEntry, PrTimelineKind, PullRequest, Route, UpdatePrRequest, ago,
    classify_check_state, diff_totals, is_protected_base, pr_timeline, short_sha, sort_checks,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::components::{
    CheckDots, DiffView, EditLifecycle, MarkdownView, MdComposer, StateTag, TitleBodyEditor,
    render_comment_card,
};
use crate::state::{ActiveSheet, AppCtx};

#[derive(Clone)]
struct PrBundle {
    pr: PullRequest,
    comments: Result<Vec<IssueComment>, ClientError>,
    checks: Result<Vec<CheckRun>, ClientError>,
    events: Result<Vec<ForgeEvent>, ClientError>,
}

type DiffLoadState = Option<Result<Arc<Vec<DiffFile>>, String>>;

#[derive(Clone)]
struct PrEditKeys {
    title: String,
    body: String,
}

impl PrEditKeys {
    fn new(repo: &str, number: u64) -> Self {
        Self {
            title: format!("pr-edit-title-{repo}-{number}"),
            body: format!("pr-edit-body-{repo}-{number}"),
        }
    }

    fn clear(&self, ctx: AppCtx) {
        ctx.clear_draft(&self.title);
        ctx.clear_draft(&self.body);
    }

    /// Clears each draft that still holds the value that was saved, returning `false` when typing
    /// entered during the save survives in either field.
    fn clear_if_unchanged(&self, ctx: AppCtx, title: &str, body: &str) -> bool {
        [(&self.title, title), (&self.body, body)].into_iter().fold(
            true,
            |settled, (key, saved)| {
                let field =
                    ctx.read_draft_opt(key).is_none() || ctx.clear_draft_if_unchanged(key, saved);
                settled && field
            },
        )
    }

    fn has_any(&self, ctx: AppCtx) -> bool {
        ctx.read_draft_opt(&self.title).is_some() || ctx.read_draft_opt(&self.body).is_some()
    }
}

#[derive(Clone, Copy)]
struct PrEditSignals {
    editing: RwSignal<bool>,
    hydrated: RwSignal<bool>,
    title: RwSignal<String>,
    body: RwSignal<String>,
    /// Title and body as the PR stood when the editor opened; only changed fields are sent.
    opened: StoredValue<(String, String)>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
    keys: StoredValue<PrEditKeys>,
}

#[derive(Clone, Copy)]
struct PrComposerSignals {
    text: RwSignal<String>,
    preview: RwSignal<bool>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
    draft_key: StoredValue<String>,
    active_anchor: RwSignal<Option<LineAnchor>>,
}

/// Returns `true` only when the PR is open AND the comments endpoint succeeded.
#[must_use]
pub fn can_comment_inline(
    pr_state: &str,
    comments: &Result<Vec<IssueComment>, ClientError>,
) -> bool {
    pr_state == "open" && comments.is_ok()
}

/// Formats the `checks` tab label without misrepresenting a failed checks request as `checks 0`.
#[must_use]
pub fn pr_checks_tab_label(checks: &Result<Vec<CheckRun>, ClientError>) -> String {
    match checks {
        Ok(runs) => format!("checks {}", runs.len()),
        Err(_) => "checks !".to_owned(),
    }
}

/// Computes `(warn_style, message)` describing head-commit check evidence with every class counted
/// (failed, pending and unclassified), shared by the merge card and the merge confirmation sheet.
#[must_use]
pub fn pr_checks_evidence(checks: &Result<Vec<CheckRun>, ClientError>) -> (bool, String) {
    let runs = checks.as_deref().ok();
    let note = anvil_client::presentation::check_note(runs);
    let warn = anvil_client::presentation::check_warning(runs);
    match checks {
        Err(err) => (warn, format!("{note} · {err}")),
        Ok(_) => (warn, note),
    }
}

/// Computes `(warn_style, message)` for the PR merge readiness banner.
#[must_use]
pub fn pr_merge_card_banner(
    base_branch: &str,
    checks: &Result<Vec<CheckRun>, ClientError>,
) -> (bool, String) {
    let protected = is_protected_base(base_branch);
    let (check_warn, mut note) = pr_checks_evidence(checks);
    let warn = protected || check_warn;
    if protected {
        note = format!("{note} · {base_branch} is protected. Type the branch name to confirm.");
    }
    (warn, note)
}

/// Loads a PR diff only when `tab == PrTab::Files`, reusing `cache` when `(repo, number, head_sha)`
/// already exists and storing newly fetched diffs by `head_sha`.
pub async fn load_pr_diff_if_needed<F, Fut>(
    tab: PrTab,
    cache: &Mutex<PrDiffCache>,
    repo: &str,
    number: u64,
    head_sha: &str,
    fetch_diff: F,
) -> DiffLoadState
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Vec<DiffFile>, String>>,
{
    if tab != PrTab::Files {
        return None;
    }
    if let Some(cached) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(repo, number, head_sha)
    {
        return Some(Ok(cached));
    }
    match fetch_diff().await {
        Ok(parsed) => {
            let arc = Arc::new(parsed);
            cache.lock().unwrap_or_else(PoisonError::into_inner).insert(
                repo.to_owned(),
                number,
                head_sha.to_owned(),
                Arc::clone(&arc),
            );
            Some(Ok(arc))
        }
        Err(err) => Some(Err(err)),
    }
}

fn init_pr_edit_signals(ctx: AppCtx, repo: &str, number: u64) -> PrEditSignals {
    let keys = PrEditKeys::new(repo, number);
    PrEditSignals {
        editing: RwSignal::new(keys.has_any(ctx)),
        hydrated: RwSignal::new(false),
        title: RwSignal::new(ctx.read_draft(&keys.title)),
        body: RwSignal::new(ctx.read_draft(&keys.body)),
        opened: StoredValue::new((String::new(), String::new())),
        busy: RwSignal::new(false),
        err: RwSignal::new(None),
        keys: StoredValue::new(keys),
    }
}

fn init_pr_composer_signals(ctx: AppCtx, repo: &str, number: u64) -> PrComposerSignals {
    let draft_key = format!("pr-{repo}-{number}");
    PrComposerSignals {
        text: RwSignal::new(ctx.read_draft(&draft_key)),
        preview: RwSignal::new(false),
        busy: RwSignal::new(false),
        err: RwSignal::new(Option::<String>::None),
        draft_key: StoredValue::new(draft_key),
        active_anchor: RwSignal::new(Option::<LineAnchor>::None),
    }
}

/// Renders `/:repo/pulls/:number[/files|/checks]` with zero eager `/api/v1/repos` calls and
/// lazy, head-SHA-cached diff loading on the Files tab only.
#[component]
pub fn PrDetailView(
    repo: String,
    number: u64,
    tab: PrTab,
    target_comment: Option<i64>,
) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    let edit = init_pr_edit_signals(ctx, &repo, number);
    let composer = init_pr_composer_signals(ctx, &repo, number);
    let repo_stored = StoredValue::new(repo);
    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
        let client = ctx.client();
        let r = repo_stored.get_value();
        async move { fetch_pr_bundle(&client, &r, number, tab).await }
    });
    let head_sha_memo =
        Memo::new(move |_| data.get().and_then(|res| res.ok().map(|b| b.pr.head_sha)));
    let diff_data: LocalResource<DiffLoadState> = LocalResource::new(move || {
        let sha_opt = head_sha_memo.get();
        let client = ctx.client();
        let cache = ctx.pr_diff_cache();
        let r = repo_stored.get_value();
        async move {
            let sha = sha_opt?;
            load_pr_diff_if_needed(tab, &cache, &r, number, &sha, || async {
                client
                    .get_pr_diff_parsed(&r, number)
                    .await
                    .map(|(_, parsed)| parsed)
                    .map_err(|err| err.to_string())
            })
            .await
        }
    });
    wire_pr_merge_shortcut(ctx, data);
    Effect::new(move |_| {
        let _ = check_pr_anchor_ready(
            ctx,
            || data.get().is_some(),
            || diff_data.get().flatten().is_some(),
        );
    });

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading pull request..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(bundle)) => {
                render_pr_bundle(ctx, bundle, number, tab, target_comment, edit, composer, diff_data)
            }
        }}
    }
    .into_any()
}

/// Evaluates both `read_pr` and `read_diff` unconditionally (avoiding short-circuit `||`
/// untrack bugs) and notifies pending hash-anchor scrolling whenever either resource resolves.
fn check_pr_anchor_ready(
    ctx: AppCtx,
    read_pr: impl FnOnce() -> bool,
    read_diff: impl FnOnce() -> bool,
) -> bool {
    let pr_ready = read_pr();
    let diff_ready = read_diff();
    if pr_ready || diff_ready {
        ctx.notify_anchor_ready();
        true
    } else {
        false
    }
}

async fn fetch_pr_bundle(
    client: &anvil_client::AnvilClient,
    repo: &str,
    number: u64,
    tab: PrTab,
) -> Result<PrBundle, ClientError> {
    let pr = client.get_pr(repo, number).await?;
    let (comments_res, checks_res, events_res) = tokio::join!(
        client.list_pr_comments(repo, number),
        async {
            if pr.head_sha.is_empty() {
                Ok(Vec::new())
            } else {
                client.list_checks(repo, &pr.head_sha).await
            }
        },
        async {
            if tab == PrTab::Conversation {
                client
                    .list_events(Some(repo), anvil_client::PR_TIMELINE_EVENT_LIMIT)
                    .await
            } else {
                Ok(Vec::new())
            }
        },
    );
    Ok(PrBundle {
        pr,
        comments: comments_res,
        checks: checks_res,
        events: events_res,
    })
}

fn open_merge_sheet(ctx: AppCtx, pr: &PullRequest, checks: &Result<Vec<CheckRun>, ClientError>) {
    if !pr.can_request_merge() {
        return;
    }
    let (checks_warn, checks_note) = pr_checks_evidence(checks);
    ctx.sheet.set(Some(ActiveSheet::Merge {
        repo: pr.repo.clone(),
        pr_number: pr.number,
        base_branch: pr.base_branch.clone(),
        head_branch: pr.head_branch.clone(),
        pr_title: pr.title.clone(),
        checks_note,
        checks_warn,
    }));
}

fn wire_pr_merge_shortcut(ctx: AppCtx, data: LocalResource<Result<PrBundle, ClientError>>) {
    let last_trigger = RwSignal::new(ctx.pr_merge_trigger.get_untracked());
    Effect::new(move |_| {
        let trig = ctx.pr_merge_trigger.get();
        if trig == last_trigger.get_untracked() {
            return;
        }
        last_trigger.set(trig);
        if let Some(Ok(bundle)) = data.get_untracked()
            && bundle.pr.can_request_merge()
        {
            open_merge_sheet(ctx, &bundle.pr, &bundle.checks);
        }
    });
}

fn hydrate_pr_edit_fields(ctx: AppCtx, pr: &PullRequest, edit: PrEditSignals) {
    let keys = edit.keys.get_value();
    edit.opened.set_value((pr.title.clone(), pr.body.clone()));
    edit.title.set(
        ctx.read_draft_opt(&keys.title)
            .unwrap_or_else(|| pr.title.clone()),
    );
    edit.body.set(
        ctx.read_draft_opt(&keys.body)
            .unwrap_or_else(|| pr.body.clone()),
    );
}

fn spawn_save_pr_edit(ctx: AppCtx, repo: String, number: u64, edit: PrEditSignals) {
    let (opened_title, opened_body) = edit.opened.get_value();
    let (title, body) = (edit.title.get_untracked(), edit.body.get_untracked());
    let Ok(patch) = UpdatePrRequest::from_edits(&opened_title, &opened_body, &title, &body) else {
        return;
    };
    if edit.busy.get_untracked() {
        return;
    }
    let client = ctx.client();
    let keys = edit.keys.get_value();
    let lifecycle = EditLifecycle {
        editing: edit.editing,
        hydrated: edit.hydrated,
        busy: edit.busy,
        err: edit.err,
    };
    edit.busy.set(true);
    edit.err.set(None);
    spawn_local(async move {
        let res = client.update_pr(&repo, number, &patch).await;
        lifecycle.finish_save(ctx, res, || keys.clear_if_unchanged(ctx, &title, &body));
    });
}

#[allow(
    clippy::too_many_arguments,
    reason = "renders resolved PR bundle with view-owned reactive signals"
)]
fn render_pr_bundle(
    ctx: AppCtx,
    bundle: PrBundle,
    number: u64,
    tab: PrTab,
    target_comment: Option<i64>,
    edit: PrEditSignals,
    composer: PrComposerSignals,
    diff_data: LocalResource<DiffLoadState>,
) -> AnyView {
    let now = ctx.now_secs.get();
    if edit.editing.get_untracked() && !edit.hydrated.get_untracked() {
        hydrate_pr_edit_fields(ctx, &bundle.pr, edit);
        edit.hydrated.set(true);
    }
    let cached_diff = ctx.cached_pr_diff(&bundle.pr.repo, number, &bundle.pr.head_sha);
    let checks_label = pr_checks_tab_label(&bundle.checks);
    let header = render_pr_header(ctx, &bundle.pr, now, edit);
    let tabs = render_pr_tabs(
        &bundle.pr.repo,
        number,
        tab,
        cached_diff.as_ref().map(|f| f.len()),
        diff_data,
        checks_label,
    );
    let repo_save = bundle.pr.repo.clone();
    let on_save = Callback::new(move |()| spawn_save_pr_edit(ctx, repo_save.clone(), number, edit));
    let on_cancel = Callback::new(move |()| {
        edit.keys.get_value().clear(ctx);
        edit.hydrated.set(false);
        edit.err.set(None);
        edit.editing.set(false);
    });
    let edit_keys = edit.keys.get_value();

    let tab_body = match tab {
        PrTab::Conversation => render_pr_conversation(ctx, bundle, cached_diff, composer, now),
        PrTab::Files => render_pr_files(bundle, diff_data, target_comment, composer.active_anchor),
        PrTab::Checks => render_pr_checks(&bundle.checks, now, bundle.pr.state == "open"),
    };

    view! {
        {header}
        {move || edit.editing.get().then(|| view! {
            <TitleBodyEditor
                title=edit.title
                body=edit.body
                title_draft_key=edit_keys.title.clone()
                body_draft_key=edit_keys.body.clone()
                busy=edit.busy
                error=edit.err
                on_save=on_save
                on_cancel=on_cancel
            />
        })}
        {tabs}
        {tab_body}
    }
    .into_any()
}

fn render_pr_header(ctx: AppCtx, pr: &PullRequest, now: i64, edit: PrEditSignals) -> AnyView {
    let compare_href = ctx.caps.get().supports_browse().then(|| {
        Route::Compare {
            repo: pr.repo.clone(),
            base: pr.base_branch.clone(),
            head: pr.head_branch.clone(),
            three_dot: true,
        }
        .to_href()
    });
    let issue_href = pr.issue.map(|n| {
        (
            n,
            Route::IssueDetail {
                repo: pr.repo.clone(),
                number: n,
            }
            .to_href(),
        )
    });
    let pr_for_edit = pr.clone();
    let start_edit = move |_| {
        hydrate_pr_edit_fields(ctx, &pr_for_edit, edit);
        edit.hydrated.set(true);
        edit.err.set(None);
        edit.editing.set(true);
    };
    view! {
        <h1 class="title">
            {pr.title.clone()}
            " "
            <span class="ref">{icon(Icon::Pull)}{format!("#{}", pr.number)}</span>
        </h1>
        <div class="meta">
            <StateTag state=pr.display_state().to_owned() />
            <b>{pr.head_branch.clone()}</b>
            " → "
            <b>{pr.base_branch.clone()}</b>
            {compare_href.map(|h| view! { <a href=h>"compare"</a> })}
            {issue_href.map(|(n, h)| view! { <a href=h>{format!("issue #{n}")}</a> })}
            <span>{ago(pr.created_at, now)}</span>
            <span class="grow"></span>
            <button type="button" on:click=start_edit>{icon(Icon::Edit)}"Edit"</button>
        </div>
    }
    .into_any()
}

fn render_pr_tabs(
    repo: &str,
    number: u64,
    active: PrTab,
    cached_count: Option<usize>,
    diff_data: LocalResource<DiffLoadState>,
    checks_label: String,
) -> AnyView {
    let href = |tab: PrTab| {
        Route::PrDetail {
            repo: repo.to_owned(),
            number,
            tab,
            target_comment: None,
        }
        .to_href()
    };
    let files_label = move || {
        let loaded_count = diff_data
            .get()
            .flatten()
            .and_then(Result::ok)
            .map(|files| files.len());
        match loaded_count.or(cached_count) {
            Some(n) => format!("files {n}"),
            None => "files".to_owned(),
        }
    };
    view! {
        <div class="bar">
            <a class="btn" class:on=active == PrTab::Conversation href=href(PrTab::Conversation)>"conversation"</a>
            <a class="btn" class:on=active == PrTab::Files href=href(PrTab::Files)>{files_label}</a>
            <a class="btn" class:on=active == PrTab::Checks href=href(PrTab::Checks)>{checks_label}</a>
        </div>
    }
    .into_any()
}

fn render_pr_conversation(
    ctx: AppCtx,
    bundle: PrBundle,
    cached_diff: Option<Arc<Vec<DiffFile>>>,
    composer: PrComposerSignals,
    now: i64,
) -> AnyView {
    let pr = &bundle.pr;
    let md_ctx = ctx.md_ctx(Some(&pr.repo), Some(&pr.head_branch), "", BTreeSet::new());
    let body_view = if pr.body.trim().is_empty() {
        view! { <div class="empty">"no description"</div> }.into_any()
    } else {
        view! { <MarkdownView text=pr.body.clone() ctx=md_ctx.clone() /> }.into_any()
    };
    let timeline = bundle
        .events
        .as_ref()
        .map_or_default(|evs| pr_timeline(evs, pr));
    let has_merged_event = timeline
        .iter()
        .any(|entry| matches!(entry.kind, PrTimelineKind::Merged { .. }));
    let timeline_view = (!timeline.is_empty()).then(|| render_pr_timeline(&timeline, now));
    let merge_card = (pr.state == "open").then(|| render_pr_merge_card(ctx, pr, &bundle.checks));
    let merge_banner =
        (pr.state == "merged" && !has_merged_event).then(|| render_pr_merge_banner(pr, now));
    let rail = render_pr_rail(&bundle, cached_diff.as_deref().map(Vec::as_slice), now);
    let comments_section =
        render_pr_comments_section(ctx, pr, &bundle.comments, composer, now, &md_ctx);

    view! {
        <div class="wrap">
            <div>
                {body_view}
                {merge_card}
                {merge_banner}
                {timeline_view}
                {comments_section}
            </div>
            {rail}
        </div>
    }
    .into_any()
}

fn render_pr_timeline(entries: &[PrTimelineEntry], now: i64) -> AnyView {
    entries
        .iter()
        .map(|entry| render_pr_timeline_entry(entry, now))
        .collect_view()
        .into_any()
}

fn render_pr_timeline_entry(entry: &PrTimelineEntry, now: i64) -> AnyView {
    let when = ago(entry.ts, now);
    let actor = entry.actor.clone();
    match &entry.kind {
        PrTimelineKind::Opened => {
            view! { <div class="ev">"opened by "<b>{actor}</b>" · "{when}</div> }.into_any()
        }
        PrTimelineKind::Synchronize { sha } => {
            let short = short_sha(sha);
            view! {
                <div class="ev"><b>{actor}</b>" pushed "<span class="sha">{short}</span>" · "{when}</div>
            }
            .into_any()
        }
        PrTimelineKind::Merged { merge_sha } => {
            let short = short_sha(merge_sha);
            view! {
                <div class="ev">"merged by "<b>{actor}</b>" "<span class="sha">{short}</span>" · "{when}</div>
            }
            .into_any()
        }
        PrTimelineKind::CheckUpdated { name, state, class } => {
            let cls = match class {
                CheckClass::Ok => "ok",
                CheckClass::Bad => "ba",
                CheckClass::Warn => "wa",
                CheckClass::Other => "m",
            };
            let label = format!("{name} {state}");
            view! {
                <div class="ev">"check "<span class=cls>{label}</span>" · "{when}</div>
            }
            .into_any()
        }
    }
}

fn render_pr_comments_section(
    ctx: AppCtx,
    pr: &PullRequest,
    comments: &Result<Vec<IssueComment>, ClientError>,
    composer: PrComposerSignals,
    now: i64,
    md_ctx: &MdContext,
) -> AnyView {
    let draft_key = composer.draft_key.get_value();
    let on_comment = build_pr_comment_cb(ctx, pr.repo.clone(), pr.number, composer);
    match comments {
        Ok(list) => {
            let general: Vec<_> = list
                .iter()
                .filter(|c| c.anchor().is_none())
                .cloned()
                .collect();
            let inline: Vec<_> = list
                .iter()
                .filter(|c| c.anchor().is_some())
                .cloned()
                .collect();
            let inline_block = (!inline.is_empty())
                .then(|| render_pr_inline_comments(&pr.repo, pr.number, inline, now, md_ctx));
            view! {
                {general.into_iter().map(|c| render_comment_card(&c, now, md_ctx)).collect_view()}
                {inline_block}
                <MdComposer
                    draft_key=draft_key
                    placeholder="write a comment (markdown supported)..."
                    submit_label="comment"
                    md_ctx=md_ctx.clone()
                    text=composer.text
                    preview=composer.preview
                    busy=composer.busy
                    error=composer.err
                    on_submit=on_comment
                />
            }
            .into_any()
        }
        Err(err) => {
            let msg = if err.is_not_found() {
                "PR comments are not available on this server".to_owned()
            } else {
                format!("comments unavailable: {err}")
            };
            view! {
                <div class="err" role="alert">{msg}</div>
            }
            .into_any()
        }
    }
}

fn build_pr_comment_cb(
    ctx: AppCtx,
    repo: String,
    number: u64,
    composer: PrComposerSignals,
) -> Callback<String> {
    Callback::new(move |body: String| {
        let client = ctx.client();
        let r = repo.clone();
        let dk = composer.draft_key.get_value();
        composer.busy.set(true);
        composer.err.set(None);
        spawn_local(async move {
            match client.create_pr_comment(&r, number, &body, None).await {
                Ok(_) => {
                    if ctx.clear_composer_if_unchanged(&dk, composer.text, &body) {
                        let _ = composer.preview.try_set(false);
                    }
                    let _ = composer.busy.try_set(false);
                    ctx.bump_tick();
                }
                Err(e) => {
                    let _ = composer.err.try_set(Some(e.to_string()));
                    let _ = composer.busy.try_set(false);
                }
            }
        });
    })
}

fn render_pr_merge_card(
    ctx: AppCtx,
    pr: &PullRequest,
    checks: &Result<Vec<CheckRun>, ClientError>,
) -> AnyView {
    let protected = is_protected_base(&pr.base_branch);
    let (warn, note) = pr_merge_card_banner(&pr.base_branch, checks);
    if pr.draft {
        return view! {<div class="draft-note">"Draft · Mark ready before merging"</div>}
            .into_any();
    }
    let warn_cls = if warn { "card warn" } else { "card" };
    let btn_cls = if protected { "warn" } else { "" };
    let pr_m = pr.clone();
    let checks_m = checks.clone();
    view! {
        <div class=warn_cls>
            <div class="line">
                <span class="grow">{note}</span>
                <button type="button" class=btn_cls on:click=move |_| open_merge_sheet(ctx, &pr_m, &checks_m)>
                    {icon(Icon::Merge)}"Merge"
                </button>
            </div>
        </div>
    }
    .into_any()
}

fn render_pr_merge_banner(pr: &PullRequest, now: i64) -> AnyView {
    let sha = pr.merge_sha.as_deref().map_or_default(short_sha);
    let when = pr.merged_at.map_or_default(|ts| ago(ts, now));
    let lead = format!("merged into {} {when} ", pr.base_branch);
    view! { <div class="ev">{lead}<span class="sha">{sha}</span></div> }.into_any()
}

fn render_pr_inline_comments(
    repo: &str,
    number: u64,
    inline: Vec<IssueComment>,
    now: i64,
    md_ctx: &MdContext,
) -> AnyView {
    let count = inline.len();
    let repo_owned = repo.to_owned();
    let mc = md_ctx.clone();
    view! {
        <div class="day">{format!("inline review comments ({count})")}</div>
        {inline
            .into_iter()
            .map(|c| {
                let loc = format!("{}:{}", c.file_path.as_deref().unwrap_or(""), c.line.unwrap_or(0));
                let jump = Route::PrDetail {
                    repo: repo_owned.clone(),
                    number,
                    tab: PrTab::Files,
                    target_comment: Some(c.id),
                }
                .to_href();
                view! {
                    <div class="cm">
                        <div class="who">
                            <b>{c.author}</b>
                            " on "
                            <a href=jump>{loc}</a>
                            " · "
                            {ago(c.created_at, now)}
                        </div>
                        <MarkdownView text=c.body ctx=mc.clone() />
                    </div>
                }
            })
            .collect_view()}
    }
    .into_any()
}

fn render_pr_rail(bundle: &PrBundle, cached_diff: Option<&[DiffFile]>, now: i64) -> AnyView {
    let pr = &bundle.pr;
    let diff_row = cached_diff.map(|files| {
        let (total_add, total_del) = diff_totals(files);
        let files_count = files.len();
        view! {
            <div>
                <b>{icon(Icon::Diff)}"Changes"</b>
                <span class="ok">{format!("+{total_add}")}</span>
                " "
                <span class="ba">{format!("-{total_del}")}</span>
                {format!(" ({files_count} files)")}
            </div>
        }
    });
    let checks_row = match &bundle.checks {
        Ok(runs) if !runs.is_empty() => {
            Some(view! { <div><b>"Checks"</b>{(bundle.pr.state=="open").then(||view!{<crate::components::Working runs=runs.clone()/>})}<CheckDots checks=runs.clone() /></div> }.into_any())
        }
        Ok(_) => None,
        Err(_) => Some(
            view! { <div><b>"checks"</b><span class="wa">"unavailable"</span></div> }.into_any(),
        ),
    };
    let issue_href = pr.issue.map(|n| {
        (
            n,
            Route::IssueDetail {
                repo: pr.repo.clone(),
                number: n,
            }
            .to_href(),
        )
    });
    view! {
        <aside class="rail">
            <div><b>"branches"</b>{format!("{} → {}", pr.head_branch, pr.base_branch)}</div>
            <div><b>"head sha"</b><span class="sha">{short_sha(&pr.head_sha)}</span></div>
            {diff_row}
            {checks_row}
            {issue_href.map(|(n, href)| view! {
                <div><b>"issue"</b><a href=href>{format!("#{n}")}</a></div>
            })}
            <div><b>"updated"</b>{ago(pr.updated_at, now)}</div>
        </aside>
    }
    .into_any()
}

fn render_pr_files(
    bundle: PrBundle,
    diff_data: LocalResource<DiffLoadState>,
    target_comment: Option<i64>,
    active_anchor: RwSignal<Option<LineAnchor>>,
) -> AnyView {
    let repo = bundle.pr.repo;
    let head_branch = bundle.pr.head_branch;
    let pr_number = bundle.pr.number;
    let can_comment = can_comment_inline(&bundle.pr.state, &bundle.comments);
    let (comments, comments_banner) = match bundle.comments {
        Ok(list) => (list, None),
        Err(err) => {
            let banner = if err.is_not_found() {
                view! { <div class="m small">"inline comments are not available on this server"</div> }
                    .into_any()
            } else {
                view! { <div class="err" role="alert">{format!("inline comments unavailable: {err}")}</div> }
                    .into_any()
            };
            (Vec::new(), Some(banner))
        }
    };

    view! {
        {comments_banner}
        {move || match diff_data.get().flatten() {
            None => view! { <div class="empty">"loading diff..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err}</div> }.into_any(),
            Some(Ok(files)) => view! {
                <DiffView
                    files=(*files).clone()
                    repo=repo.clone()
                    git_ref=head_branch.clone()
                    pr_number=pr_number
                    can_comment=can_comment
                    comments=comments.clone()
                    target_comment=target_comment
                    active_anchor=active_anchor
                />
            }
            .into_any(),
        }}
    }
    .into_any()
}

fn render_pr_checks(checks: &Result<Vec<CheckRun>, ClientError>, now: i64, open: bool) -> AnyView {
    let runs = match checks {
        Ok(runs) => runs,
        Err(err) => {
            return view! {
                <div class="err" role="alert">{format!("checks unavailable: {err}")}</div>
            }
            .into_any();
        }
    };
    let sorted = sort_checks(runs);
    if sorted.is_empty() {
        return view! { <div class="empty">"no check runs recorded for this commit"</div> }
            .into_any();
    }
    sorted
        .into_iter()
        .map(|run| {
            let cls = match classify_check_state(&run.state) {
                CheckClass::Ok => "ok",
                CheckClass::Bad => "ba",
                CheckClass::Warn => "wa",
                CheckClass::Other => "m",
            };
            let activity =
                open.then(|| view! {<crate::components::Working runs=vec![run.clone()] />});
            let summary_text = (!run.summary.trim().is_empty()).then_some(run.summary);
            view! {
                <div class="card">
                    <div class="line">
                        <span class=cls>"●"</span>
                        <b>{run.name}</b>{activity}
                        <StateTag state=run.state />
                        <span class="grow"></span>
                        <span class="m small">{ago(run.updated_at, now)}</span>
                    </div>
                    {summary_text.map(|s| view! { <pre class="msg">{s}</pre> })}
                </div>
            }
        })
        .collect_view()
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on;
    use anvil_client::parse_diff;
    use std::cell::Cell;

    fn run_diff_load(
        tab: PrTab,
        cache: &Mutex<PrDiffCache>,
        sha: &str,
        fetch_count: &Cell<u32>,
        sample: &[DiffFile],
    ) -> Option<Result<Arc<Vec<DiffFile>>, String>> {
        let s = sample.to_vec();
        block_on(load_pr_diff_if_needed(
            tab,
            cache,
            "anvil-ui",
            62,
            sha,
            || {
                fetch_count.set(fetch_count.get() + 1);
                async move { Ok(s) }
            },
        ))
    }

    #[test]
    fn pr_diff_loads_only_on_files_tab_and_caches_by_head_sha() {
        let cache = Mutex::new(PrDiffCache::default());
        let fetch_count = Cell::new(0_u32);
        let sample = parse_diff(
            "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1 +1 @@\n-a\n+b\n",
        );

        // Conversation & Checks tabs never fetch the diff.
        for tab in [PrTab::Conversation, PrTab::Checks] {
            assert!(run_diff_load(tab, &cache, "sha1", &fetch_count, &sample).is_none());
        }
        assert_eq!(fetch_count.get(), 0);

        // First Files tab open fetches once and caches by head SHA.
        let first = run_diff_load(PrTab::Files, &cache, "sha1", &fetch_count, &sample);
        assert_eq!(fetch_count.get(), 1);
        assert_eq!(first.and_then(Result::ok).map(|f| f.len()), Some(1));

        // Revisiting Files tab at the same head SHA hits cache without refetching.
        let second = run_diff_load(PrTab::Files, &cache, "sha1", &fetch_count, &sample);
        assert_eq!(fetch_count.get(), 1);
        assert_eq!(second.and_then(Result::ok).map(|f| f.len()), Some(1));

        // Advancing head SHA invalidates cache and fetches the new diff.
        let third = run_diff_load(PrTab::Files, &cache, "sha2", &fetch_count, &sample);
        assert_eq!(fetch_count.get(), 2);
        assert_eq!(third.and_then(Result::ok).map(|f| f.len()), Some(1));
    }

    #[test]
    fn pr_save_preserves_typing_entered_while_the_patch_was_pending() {
        let owner = Owner::new();
        owner.with(|| {
            let ctx = AppCtx::init();
            let keys = PrEditKeys::new("anvil-ui", 69);

            // Title saved as typed; the body changed again while the PATCH was in flight.
            ctx.write_draft(&keys.title, "Fix cache");
            ctx.write_draft(&keys.body, "body v2");
            assert!(!keys.clear_if_unchanged(ctx, "Fix cache", "body v1"));
            assert_eq!(ctx.read_draft_opt(&keys.title), None);
            assert_eq!(ctx.read_draft_opt(&keys.body).as_deref(), Some("body v2"));

            let lifecycle = EditLifecycle {
                editing: RwSignal::new(true),
                hydrated: RwSignal::new(true),
                busy: RwSignal::new(true),
                err: RwSignal::new(None),
            };
            lifecycle.finish_save(ctx, Ok::<(), ClientError>(()), || {
                keys.clear_if_unchanged(ctx, "", "body v1")
            });
            assert!(
                lifecycle.editing.get_untracked(),
                "newer typing keeps the editor open"
            );
            assert!(
                !lifecycle.hydrated.get_untracked(),
                "editor rehydrates from the saved PR"
            );
            assert!(!lifecycle.busy.get_untracked());

            // Untouched fields (no draft) and drafts matching the save are settled.
            assert!(keys.clear_if_unchanged(ctx, "Fix cache", "body v2"));
            assert!(!keys.has_any(ctx));
            lifecycle.finish_save(ctx, Ok::<(), ClientError>(()), || true);
            assert!(!lifecycle.editing.get_untracked());
        });
    }

    #[test]
    fn inline_commenting_requires_open_pr_and_available_comments_endpoint() {
        let ok_comments: Result<Vec<IssueComment>, ClientError> = Ok(Vec::new());
        let failed_comments: Result<Vec<IssueComment>, ClientError> = Err(ClientError::Http {
            status: 500,
            message: "internal error".into(),
        });
        let missing_comments: Result<Vec<IssueComment>, ClientError> = Err(ClientError::Http {
            status: 404,
            message: "not found".into(),
        });

        assert!(can_comment_inline("open", &ok_comments));
        assert!(!can_comment_inline("merged", &ok_comments));
        assert!(!can_comment_inline("closed", &ok_comments));
        assert!(!can_comment_inline("open", &failed_comments));
        assert!(!can_comment_inline("open", &missing_comments));
    }

    #[test]
    fn checks_errors_do_not_present_as_zero_checks_or_ready_to_merge() {
        let empty_ok: Result<Vec<CheckRun>, ClientError> = Ok(Vec::new());
        let failed: Result<Vec<CheckRun>, ClientError> = Err(ClientError::Network {
            message: "timed out".into(),
            offline: false,
        });

        assert_eq!(pr_checks_tab_label(&empty_ok), "checks 0");
        assert_eq!(pr_checks_tab_label(&failed), "checks !");

        let (warn_ok, msg_ok) = pr_merge_card_banner("staging", &empty_ok);
        assert!(!warn_ok);
        assert_eq!(msg_ok, "No checks reported");

        let (warn_err, msg_err) = pr_merge_card_banner("staging", &failed);
        assert!(warn_err);
        assert!(msg_err.contains("Checks unavailable"));
        assert!(!msg_err.contains("ready to merge"));

        // The merge confirmation counts unclassified runs too, never only failed and pending.
        let mixed: Result<Vec<CheckRun>, ClientError> = Ok(["failure", "pending", "neutral"]
            .into_iter()
            .map(|state| CheckRun {
                repo: "anvil-ui".into(),
                sha: "abc".into(),
                name: state.into(),
                state: state.into(),
                summary: String::new(),
                updated_at: 0,
            })
            .collect());
        let (warn_mixed, msg_mixed) = pr_checks_evidence(&mixed);
        assert!(warn_mixed);
        assert_eq!(
            msg_mixed,
            "1 check failed · 1 check pending · 1 check unclassified"
        );
        let (warn_failed, msg_failed) = pr_checks_evidence(&failed);
        assert!(warn_failed);
        assert!(msg_failed.contains("Checks unavailable") && msg_failed.contains("timed out"));

        let (warn_prot_err, msg_prot_err) = pr_merge_card_banner("main", &failed);
        assert!(warn_prot_err);
        assert!(msg_prot_err.contains("protected"));
        assert!(msg_prot_err.contains("Checks unavailable"));
    }

    #[test]
    fn delayed_diff_response_retriggers_anchor_scroll_for_inline_comment_deep_link() {
        let owner = Owner::new();
        owner.with(|| {
            let ctx = AppCtx::init();
            ctx.navigate_route(&Route::PrDetail {
                repo: "anvil-ui".into(),
                number: 62,
                tab: PrTab::Files,
                target_comment: Some(42),
            });
            assert_eq!(ctx.target_hash.get_untracked().as_deref(), Some("c42"));

            let pr_ready = RwSignal::new(false);
            let diff_ready = RwSignal::new(false);
            let anchor_watch = Memo::new(move |_| {
                check_pr_anchor_ready(ctx, || pr_ready.get(), || diff_ready.get())
            });

            // Neither resource ready yet.
            assert!(!anchor_watch.get_untracked());
            assert_eq!(ctx.scroll_retry().get_untracked(), 0);

            // 1. PR metadata resolves first; diff is still in flight so #c42 is not in DOM yet.
            pr_ready.set(true);
            assert!(anchor_watch.get_untracked());
            assert_eq!(ctx.scroll_retry().get_untracked(), 1);
            assert!(!ctx.try_consume_anchor(|_| false));
            assert_eq!(ctx.target_hash.get_untracked().as_deref(), Some("c42"));

            // 2. Delayed diff response arrives; reactive subscriber must still track diff_ready
            // (not short-circuited by pr_ready == true) and retrigger anchor scrolling for #c42.
            diff_ready.set(true);
            assert!(anchor_watch.get_untracked());
            assert_eq!(ctx.scroll_retry().get_untracked(), 2);
            let mut scrolled = Vec::new();
            assert!(ctx.try_consume_anchor(|id| {
                scrolled.push(id.to_owned());
                id == "c42"
            }));
            assert_eq!(scrolled, vec!["c42"]);
            assert_eq!(ctx.target_hash.get_untracked(), None);
        });
    }
}
