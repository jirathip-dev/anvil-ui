use std::collections::{BTreeMap, HashSet};

use anvil_client::markdown::display::{MdBlock, MdListItem, Run, parse_markdown};
use anvil_client::{
    BarSegment, Branch, CheckClass, CheckRun, DiffFile, DiffFileStatus, DiffLine, DiffLineKind,
    DiffMode, EmphasisSpan, IssueComment, LineAnchor, MdContext, MdImage, MdLinkTarget, Route, ago,
    anchor_of, diff_totals, file_line_count, group_inline_comments, split_rows,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::state::AppCtx;

pub use anvil_client::icons::Icon;

pub fn icon(key: Icon) -> impl IntoView {
    view! {<svg class="icon" width="16" height="16" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d=anvil_client::icons::named(key)/></svg>}
}

/// Schedule only the expiry of this check. The page's coarse age clock is independent.
#[component]
pub fn Working(runs: Vec<CheckRun>) -> impl IntoView {
    use anvil_client::presentation::{STALE_SECONDS, check_active};
    let Some(ctx) = use_context::<AppCtx>() else {
        return ().into_any();
    };
    let now = crate::browser::now_secs();
    let Some(latest) = runs
        .iter()
        .filter(|r| check_active(r, true, now))
        .max_by_key(|r| r.updated_at)
        .cloned()
    else {
        return ().into_any();
    };
    let expired = RwSignal::new(false);
    let ms = u64::try_from(STALE_SECONDS + 1 - now.saturating_sub(latest.updated_at))
        .unwrap_or_default()
        * 1000;
    let _expiry = StoredValue::new_local(crate::browser::set_timeout(ms, move || {
        expired.try_set(true);
    }));
    view! {{move || (!expired.get() && check_active(&latest,ctx.conn.get()==anvil_client::ConnectionState::Live,crate::browser::now_secs())).then(|| view! {
        <span class="working" title="Checks running" role="img" aria-label="Checks running"><i></i><i></i><i></i></span>
    })}}.into_any()
}

#[component]
pub fn WorkRow(
    href: String,
    glyph: Icon,
    number: u64,
    title: String,
    age: String,
    state: String,
    children: Children,
) -> impl IntoView {
    view! {
        <a class="row work" href=href title=title.clone()>
            <span class=format!("mark {state}")>{icon(glyph)}</span>
            <span class="main">
                <span class="work-title"><b>{format!("#{number}")}</b><span class="clip">{title.clone()}</span></span>
                <span class="facts"><StateTag state=state/>{children()}</span>
            </span>
            <span class="age">{age}</span>
        </a>
    }
}

pub fn check_class(runs: Option<&[CheckRun]>) -> &'static str {
    match anvil_client::presentation::check_tone(runs) {
        CheckClass::Ok => "ok",
        CheckClass::Bad => "ba",
        CheckClass::Warn => "wa",
        CheckClass::Other => "m",
    }
}

/// Renders a state badge (`open`, `merged`, `closed`, `pass`, `fail`, `pending`, etc.).
#[component]
pub fn StateTag(#[prop(into)] state: String) -> impl IntoView {
    let cls = match state.as_str() {
        "open" => "tag open",
        "merged" => "tag merged",
        "closed" | "fail" | "failed" | "failure" | "error" => "tag bad",
        "pass" | "passed" | "success" => "tag ok",
        "pending" | "running" | "queued" | "warn" => "tag warn",
        _ => "tag",
    };
    view! { <span class=cls>{state}</span> }
}

/// Renders issue/PR labels as `.lbl` pills.
#[component]
pub fn Labels(labels: Vec<String>) -> impl IntoView {
    view! {
        {labels
            .into_iter()
            .map(|l| view! { <span class="lbl">{l}</span> })
            .collect_view()}
    }
}

/// Renders a stacked `0..100` SVG progress/language bar (`svg.sb`).
#[component]
pub fn StatsBar(segments: Vec<BarSegment>, #[prop(into)] aria_label: String) -> impl IntoView {
    view! {
        <svg
            class="sb"
            viewBox="0 0 100 8"
            preserveAspectRatio="none"
            role="img"
            aria-label=aria_label
        >
            {segments
                .into_iter()
                .map(|seg| {
                    let cls = format!("k-{}", seg.cls);
                    let x = seg.x.to_string();
                    let w = seg.w.to_string();
                    let title = seg.label;
                    view! {
                        <rect class=cls x=x y="0" width=w height="8">
                            <title>{title}</title>
                        </rect>
                    }
                })
                .collect_view()}
        </svg>
    }
}

/// Safe pure-DOM Markdown renderer using `anvil_client::markdown::display::parse_markdown` (zero `inner_html`).
#[component]
pub fn MarkdownView(#[prop(into)] text: String, ctx: MdContext) -> impl IntoView {
    let blocks = parse_markdown(&text, &ctx);
    view! {
        <div class="md">
            {blocks
                .into_iter()
                .map(render_md_block)
                .collect_view()}
        </div>
    }
}

fn render_md_block(block: MdBlock) -> AnyView {
    match block {
        MdBlock::Heading { level, spans } => render_md_heading(level, spans),
        MdBlock::Paragraph(spans) => view! { <p>{render_md_spans(spans)}</p> }.into_any(),
        MdBlock::CodeBlock { lang, code } => {
            let cls = (!lang.is_empty()).then(|| format!("lang-{lang}"));
            view! { <pre><code class=cls>{render_source(anvil_client::SyntaxLang::from_path_or_tag(&lang), &code, None)}</code></pre> }.into_any()
        }
        MdBlock::Blockquote(spans) => {
            view! { <blockquote><p>{render_md_spans(spans)}</p></blockquote> }.into_any()
        }
        MdBlock::List { ordered, items } => render_md_list(ordered, items),
        MdBlock::Table { headers, rows } => render_md_table(headers, rows),
        MdBlock::Rule => view! { <hr /> }.into_any(),
    }
}

fn render_md_heading(level: u8, spans: Vec<Run>) -> AnyView {
    let children = render_md_spans(spans);
    match level {
        1 => view! { <h1>{children}</h1> }.into_any(),
        2 => view! { <h2>{children}</h2> }.into_any(),
        3 => view! { <h3>{children}</h3> }.into_any(),
        4 => view! { <h4>{children}</h4> }.into_any(),
        5 => view! { <h5>{children}</h5> }.into_any(),
        _ => view! { <h6>{children}</h6> }.into_any(),
    }
}

fn render_md_list(ordered: bool, items: Vec<MdListItem>) -> AnyView {
    let list_items = items
        .into_iter()
        .map(|item| {
            let cls = item.checked.map(|_| "task");
            let prefix = match item.checked {
                Some(true) => Some("[x] "),
                Some(false) => Some("[ ] "),
                None => None,
            };
            view! {
                <li class=cls>
                    {prefix.map(|p| view! { <span class="m">{p}</span> })}
                    {render_md_spans(item.spans)}
                </li>
            }
        })
        .collect_view();
    if ordered {
        view! { <ol>{list_items}</ol> }.into_any()
    } else {
        view! { <ul>{list_items}</ul> }.into_any()
    }
}

fn render_md_table(headers: Vec<Vec<Run>>, rows: Vec<Vec<Vec<Run>>>) -> AnyView {
    view! {
        <div class="tw">
            <table>
                <thead>
                    <tr>
                        {headers
                            .into_iter()
                            .map(|cell| view! { <th>{render_md_spans(cell)}</th> })
                            .collect_view()}
                    </tr>
                </thead>
                <tbody>
                    {rows
                        .into_iter()
                        .map(|row| {
                            view! {
                                <tr>
                                    {row.into_iter()
                                        .map(|cell| view! { <td>{render_md_spans(cell)}</td> })
                                        .collect_view()}
                                </tr>
                            }
                        })
                        .collect_view()}
                </tbody>
            </table>
        </div>
    }
    .into_any()
}

fn render_md_image(image: MdImage, alt: String) -> AnyView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return alt.into_any();
    };
    let drawn = RwSignal::new(None::<(String, String, String)>);
    spawn_local(async move {
        if let Ok(svg) = ctx.client().get_image(&image).await {
            let (w, h) = svg.drawn_size(image.width, image.height);
            drawn.try_set(Some((svg.data_url(), format!("{w:.0}"), format!("{h:.0}"))));
        }
    });
    (move || match drawn.get() {
        Some((src, width, height)) => view! {
            <img src=src alt=alt.clone() width=width height=height on:error=move |_| drawn.set(None) />
        }
        .into_any(),
        None => alt.clone().into_any(),
    })
    .into_any()
}

fn render_md_spans(spans: Vec<Run>) -> Vec<AnyView> {
    spans
        .into_iter()
        .map(|span| {
            let mut label = match span.image {
                Some(image) => render_md_image(image, span.text),
                None => span.text.into_any(),
            };
            if span.code {
                label = view! {<code>{label}</code>}.into_any();
            }
            if span.emphasis.italic {
                label = view! {<em>{label}</em>}.into_any();
            }
            if span.emphasis.bold {
                label = view! {<strong>{label}</strong>}.into_any();
            }
            if span.emphasis.strike {
                label = view! {<del>{label}</del>}.into_any();
            }
            let Some(target) = span.target else {
                return label;
            };
            match target {
                MdLinkTarget::External(url) => view! {
                    <a href=url target="_blank" rel="noopener noreferrer">{label}</a>
                }
                .into_any(),
                MdLinkTarget::Fragment(frag) => {
                    let href = format!("#{frag}");
                    view! { <a href=href>{label}</a> }.into_any()
                }
                other => {
                    if let Some(route) = Route::from_md_link(&other) {
                        let href = route.to_href();
                        view! { <a href=href>{label}</a> }.into_any()
                    } else {
                        label
                    }
                }
            }
        })
        .collect()
}

/// Branch/ref dropdown selector (`select.ref`).
#[component]
pub fn RefPicker(
    branches: Vec<Branch>,
    #[prop(into)] current: String,
    on_pick: Callback<String>,
) -> impl IntoView {
    let mut names: Vec<String> = branches.into_iter().map(|b| b.name).collect();
    if !current.is_empty() && !names.iter().any(|n| n == &current) {
        names.insert(0, current.clone());
    }
    view! {
        <select
            class="ref"
            aria-label="branch or ref"
            on:change=move |ev| {
                let val = event_target_value(&ev);
                if !val.is_empty() {
                    on_pick.run(val);
                }
            }
        >
            {names
                .into_iter()
                .map(|name| {
                    let selected = name == current;
                    let val = name.clone();
                    view! {
                        <option value=val selected=selected>
                            {name}
                        </option>
                    }
                })
                .collect_view()}
        </select>
    }
}

/// File path breadcrumbs for tree and blob views (`.crumbs`).
#[component]
pub fn Crumbs(
    #[prop(into)] repo: String,
    #[prop(into)] git_ref: String,
    #[prop(into)] path: String,
) -> impl IntoView {
    let root_href = Route::tree(&repo, &git_ref, "").to_href();
    let segments: Vec<(String, String)> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .scan(String::new(), |acc, seg| {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            Some((seg.to_owned(), Route::tree(&repo, &git_ref, acc).to_href()))
        })
        .collect();
    let last_idx = segments.len().saturating_sub(1);
    view! {
        <div class="crumbs">
            <a href=root_href>{repo}</a>
            {segments
                .into_iter()
                .enumerate()
                .map(|(i, (seg, href))| {
                    let is_last = i == last_idx;
                    view! {
                        <span class="sep">"/"</span>
                        {if is_last {
                            view! { <b>{seg}</b> }.into_any()
                        } else {
                            view! { <a href=href>{seg}</a> }.into_any()
                        }}
                    }
                })
                .collect_view()}
        </div>
    }
}

/// Shared inline title + body (+ optional labels) editor card used by Issue and PR detail views.
#[component]
pub fn TitleBodyEditor(
    title: RwSignal<String>,
    body: RwSignal<String>,
    #[prop(optional)] labels: Option<RwSignal<String>>,
    #[prop(optional, into)] title_draft_key: Option<String>,
    #[prop(optional, into)] body_draft_key: Option<String>,
    #[prop(optional, into)] labels_draft_key: Option<String>,
    busy: RwSignal<bool>,
    error: RwSignal<Option<String>>,
    on_save: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    let ctx = use_context::<AppCtx>();
    let tk = StoredValue::new(title_draft_key);
    let bk = StoredValue::new(body_draft_key);
    let lk = StoredValue::new(labels_draft_key);

    view! {
        <div class="edit card">
            <input
                class="filter"
                type="text"
                placeholder="title"
                prop:value=move || title.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    title.set(v.clone());
                    if let (Some(c), Some(key)) = (ctx, tk.get_value()) {
                        c.write_draft(&key, &v);
                    }
                }
            />
            <textarea
                placeholder="description (markdown)"
                prop:value=move || body.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    body.set(v.clone());
                    if let (Some(c), Some(key)) = (ctx, bk.get_value()) {
                        c.write_draft(&key, &v);
                    }
                }
            ></textarea>
            {labels.map(|lbl| view! {
                <input
                    class="filter"
                    type="text"
                    placeholder="labels (comma separated)"
                    prop:value=move || lbl.get()
                    on:input=move |ev| {
                        let v = event_target_value(&ev);
                        lbl.set(v.clone());
                        if let (Some(c), Some(key)) = (ctx, lk.get_value()) {
                            c.write_draft(&key, &v);
                        }
                    }
                />
            })}
            {move || error.get().map(|m| view! { <div class="err">{m}</div> })}
            <div class="acts">
                <button type="button" on:click=move |_| on_cancel.run(())>"cancel"</button>
                <button
                    type="button"
                    data-submit="1"
                    disabled=move || busy.get() || title.get().trim().is_empty()
                    on:click=move |_| on_save.run(())
                >
                    "save"
                </button>
            </div>
        </div>
    }
}

/// Shared reactive flags for an inline edit form (Issue or PR).
#[derive(Clone, Copy)]
pub struct EditLifecycle {
    pub editing: RwSignal<bool>,
    pub hydrated: RwSignal<bool>,
    pub busy: RwSignal<bool>,
    pub err: RwSignal<Option<String>>,
}

impl EditLifecycle {
    /// Applies the outcome of saving an edit form.
    pub fn finish_save<T>(
        self,
        ctx: AppCtx,
        res: Result<T, anvil_client::ClientError>,
        clear_drafts: impl FnOnce() -> bool,
    ) {
        match res {
            Ok(_) => {
                let settled = clear_drafts();
                let _ = self.hydrated.try_set(false);
                let _ = self.busy.try_set(false);
                if settled {
                    let _ = self.editing.try_set(false);
                }
                ctx.bump_tick();
            }
            Err(e) => {
                let _ = self.err.try_set(Some(e.to_string()));
                let _ = self.busy.try_set(false);
            }
        }
    }
}

/// Reusable write/preview Markdown composer with `sessionStorage` draft persistence.
#[component]
pub fn MdComposer(
    #[prop(into)] draft_key: String,
    #[prop(into)] placeholder: String,
    #[prop(into)] submit_label: String,
    md_ctx: MdContext,
    #[prop(optional)] text: Option<RwSignal<String>>,
    #[prop(optional)] preview: Option<RwSignal<bool>>,
    #[prop(optional)] busy: Option<RwSignal<bool>>,
    #[prop(optional)] error: Option<RwSignal<Option<String>>>,
    #[prop(optional)] cancel: Option<Callback<()>>,
    on_submit: Callback<String>,
) -> impl IntoView {
    let ctx = use_context::<AppCtx>();
    let text = text.unwrap_or_else(|| {
        RwSignal::new(ctx.map_or_else(String::new, |c| c.read_draft(&draft_key)))
    });
    let preview = preview.unwrap_or_else(|| RwSignal::new(false));
    let local_busy = busy.unwrap_or_else(|| RwSignal::new(false));
    let local_err = error.unwrap_or_else(|| RwSignal::new(None));

    let do_submit = move || {
        let body = text.get_untracked();
        if !body.trim().is_empty() && !local_busy.get_untracked() {
            on_submit.run(body);
        }
    };

    view! {
        <div class="composer">
            {render_write_preview_tabs(preview)}
            {move || render_composer_body(ctx, text, preview.get(), &draft_key, &placeholder, &md_ctx)}
            {move || local_err.get().map(|msg| view! { <div class="err">{msg}</div> })}
            <div class="acts">
                {cancel.map(|cb| view! { <button type="button" on:click=move |_| cb.run(())>"cancel"</button> })}
                <button
                    type="button"
                    data-submit="1"
                    disabled=move || local_busy.get() || text.get().trim().is_empty()
                    on:click=move |_| do_submit()
                >
                    {submit_label.clone()}
                </button>
            </div>
        </div>
    }
}

pub(crate) fn render_write_preview_tabs(preview: RwSignal<bool>) -> AnyView {
    view! {
        <div class="bar tight">
            <button type="button" class:on=move || !preview.get() on:click=move |_| preview.set(false)>"write"</button>
            <button type="button" class:on=move || preview.get() on:click=move |_| preview.set(true)>"preview"</button>
        </div>
    }
    .into_any()
}

pub(crate) fn render_composer_body(
    ctx: Option<AppCtx>,
    text: RwSignal<String>,
    is_preview: bool,
    draft_key: &str,
    placeholder: &str,
    md_ctx: &MdContext,
) -> AnyView {
    if is_preview {
        let body = text.get();
        if body.trim().is_empty() {
            return view! { <div class="preview"><span class="m">"nothing to preview"</span></div> }
                .into_any();
        }
        return view! { <div class="preview"><MarkdownView text=body ctx=md_ctx.clone() /></div> }
            .into_any();
    }
    let key = draft_key.to_owned();
    let ph = placeholder.to_owned();
    view! {
        <textarea
            placeholder=ph
            prop:value=move || text.get()
            on:input=move |ev| {
                let v = event_target_value(&ev);
                text.set(v.clone());
                if let Some(c) = ctx {
                    c.write_draft(&key, &v);
                }
            }
        ></textarea>
    }
    .into_any()
}

/// Renders the write/preview body of a form that belongs to `repo` but to no commit yet.
pub fn render_repo_composer_body(
    ctx: AppCtx,
    text: RwSignal<String>,
    preview: RwSignal<bool>,
    draft_key: &str,
    placeholder: &str,
    repo: &str,
) -> AnyView {
    let is_preview = preview.get();
    let md_ctx = if is_preview {
        ctx.repo_md_ctx(repo)
    } else {
        MdContext::default()
    };
    render_composer_body(Some(ctx), text, is_preview, draft_key, placeholder, &md_ctx)
}

type FileCommentMap = BTreeMap<(anvil_client::DiffSide, u64), Vec<IssueComment>>;

#[derive(Clone, Copy)]
struct FileDiffContext<'a> {
    ctx: AppCtx,
    repo: &'a str,
    git_ref: Option<&'a str>,
    commit: &'a str,
    pr_number: Option<u64>,
    can_comment: bool,
    split: bool,
    active_anchor: RwSignal<Option<LineAnchor>>,
}

/// Unified + Split diff viewer with auto-collapse, intra-line `<em>` emphasis, and inline PR comments.
#[component]
pub fn DiffView(
    files: Vec<DiffFile>,
    #[prop(into)] repo: String,
    #[prop(optional)] git_ref: Option<String>,
    #[prop(optional, into)] commit: String,
    #[prop(optional)] pr_number: Option<u64>,
    #[prop(optional)] can_comment: bool,
    #[prop(optional)] comments: Vec<IssueComment>,
    #[prop(default = None)] target_comment: Option<i64>,
    #[prop(optional)] truncated: bool,
    #[prop(optional)] active_anchor: Option<RwSignal<Option<LineAnchor>>>,
) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    let trunc_banner = truncated.then(render_truncation_banner);
    if files.is_empty() {
        return view! {
            {trunc_banner}
            <div class="empty">"no diff"</div>
        }
        .into_any();
    }

    let (total_add, total_del) = diff_totals(&files);
    let per_file = group_comments_by_file(&comments);
    let collapse_limit = ctx.prefs.get_untracked().collapse_lines;
    let initial = initial_collapsed_set(&files, &comments, target_comment, collapse_limit);
    let collapsed = RwSignal::new(initial);
    let active_anchor = active_anchor.unwrap_or_else(|| RwSignal::new(Option::<LineAnchor>::None));
    let file_count = files.len();

    let files_stored = StoredValue::new(files);
    let grouped_stored = StoredValue::new(per_file);
    let repo_stored = StoredValue::new(repo);
    let ref_stored = StoredValue::new(git_ref);
    let commit_stored = StoredValue::new(commit);

    view! {
        {trunc_banner}
        {render_diff_toolbar(ctx, file_count, total_add, total_del, collapsed)}
        {move || {
            let split = ctx.prefs.get().diff == DiffMode::Split && ctx.wide.get();
            let collapsed_set = collapsed.get();
            let grouped_map = grouped_stored.get_value();
            let repo_name = repo_stored.get_value();
            let head_ref = ref_stored.get_value();
            let commit = commit_stored.get_value();
            let fctx = FileDiffContext {
                ctx,
                repo: &repo_name,
                git_ref: head_ref.as_deref(),
                commit: &commit,
                pr_number,
                can_comment,
                split,
                active_anchor,
            };
            files_stored
                .get_value()
                .into_iter()
                .enumerate()
                .map(|(idx, file)| {
                    let fc = grouped_map.get(&file.path).cloned().unwrap_or_default();
                    render_diff_file_card(&fctx, idx, &file, collapsed_set.contains(&idx), collapsed, &fc)
                })
                .collect_view()
        }}
    }
    .into_any()
}

fn render_truncation_banner() -> impl IntoView {
    view! {
        <div class="card warn" role="alert">
            "diff truncated by the server — displayed changes are incomplete"
        </div>
    }
}

fn group_comments_by_file(comments: &[IssueComment]) -> BTreeMap<String, FileCommentMap> {
    let mut per_file: BTreeMap<String, FileCommentMap> = BTreeMap::new();
    for list in group_inline_comments(comments).into_values() {
        if let Some(anchor) = list.first().and_then(IssueComment::anchor) {
            per_file
                .entry(anchor.file_path)
                .or_default()
                .insert((anchor.side, anchor.line), list);
        }
    }
    per_file
}

fn initial_collapsed_set(
    files: &[DiffFile],
    comments: &[IssueComment],
    target_comment: Option<i64>,
    collapse_limit: u64,
) -> HashSet<usize> {
    let target_file = target_comment.and_then(|cid| {
        comments
            .iter()
            .find(|c| c.id == cid)
            .and_then(|c| c.file_path.clone())
    });
    files
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            file_line_count(f) > collapse_limit && target_file.as_deref() != Some(f.path.as_str())
        })
        .map(|(i, _)| i)
        .collect()
}

fn render_diff_toolbar(
    ctx: AppCtx,
    file_count: usize,
    total_add: u64,
    total_del: u64,
    collapsed: RwSignal<HashSet<usize>>,
) -> AnyView {
    let toggle_all = move |_| {
        if collapsed.get_untracked().is_empty() {
            collapsed.set((0..file_count).collect());
        } else {
            collapsed.set(HashSet::new());
        }
    };
    view! {
        <div class="bar">
            <span class="m">
                {format!("{} ", anvil_client::plural(u64::try_from(file_count).unwrap_or(0), "file"))}
            </span>
            <span class="ok">{format!("+{total_add}")}</span>
            <span class="ba">{format!("-{total_del}")}</span>
            <span class="grow"></span>
            <button type="button" on:click=move |_| ctx.toggle_diff()>
                {move || match ctx.prefs.get().diff {
                    DiffMode::Unified => "split",
                    DiffMode::Split => "unified",
                }}
            </button>
            <button type="button" on:click=toggle_all>
                {move || if collapsed.get().is_empty() { "collapse all" } else { "expand all" }}
            </button>
        </div>
    }
    .into_any()
}

fn diff_file_status_tag(status: DiffFileStatus) -> Option<&'static str> {
    match status {
        DiffFileStatus::Added => Some("new"),
        DiffFileStatus::Deleted => Some("deleted"),
        DiffFileStatus::Renamed => Some("renamed"),
        DiffFileStatus::Copied => Some("copied"),
        DiffFileStatus::Mode => Some("mode"),
        DiffFileStatus::Modified => None,
    }
}

fn render_diff_file_card(
    fctx: &FileDiffContext<'_>,
    idx: usize,
    file: &DiffFile,
    is_collapsed: bool,
    collapsed: RwSignal<HashSet<usize>>,
    file_comments: &FileCommentMap,
) -> AnyView {
    let path = file.path.clone();
    let status_tag = diff_file_status_tag(file.status);
    let blob_href = fctx
        .git_ref
        .filter(|_| file.status != DiffFileStatus::Deleted && fctx.ctx.caps.get().supports_browse())
        .map(|r| Route::blob(fctx.repo, r, &path, None).to_href());
    let toggle_one = move |_| {
        collapsed.update(|set| {
            if !set.remove(&idx) {
                set.insert(idx);
            }
        });
    };
    let body = render_diff_file_body(fctx, file, is_collapsed, file_comments);

    view! {
        <section class="file">
            <div class="fh">
                <button
                    type="button"
                    class="ftog"
                    aria-expanded=if is_collapsed { "false" } else { "true" }
                    on:click=toggle_one
                >
                    {if is_collapsed { "+" } else { "−" }}
                </button>
                <span class="path">
                    {if let Some(href) = blob_href {
                        view! { <a href=href>{path}</a> }.into_any()
                    } else {
                        view! { <span>{path}</span> }.into_any()
                    }}
                </span>
                {status_tag.map(|st| view! { <span class="tag">{st}</span> })}
                {file.binary.then(|| view! { <span class="tag">"binary"</span> })}
                <span class="grow"></span>
                <span class="ok small">{format!("+{}", file.additions)}</span>
                <span class="ba small">{format!("-{}", file.deletions)}</span>
            </div>
            {body}
        </section>
    }
    .into_any()
}

fn render_diff_file_body(
    fctx: &FileDiffContext<'_>,
    file: &DiffFile,
    is_collapsed: bool,
    file_comments: &FileCommentMap,
) -> AnyView {
    if is_collapsed {
        let label = format!(
            "{} (collapsed)",
            anvil_client::plural(file_line_count(file), "line")
        );
        view! { <div class="fmeta">{label}</div> }.into_any()
    } else if file.binary {
        view! { <div class="fmeta">"binary file changed"</div> }.into_any()
    } else if file.hunks.is_empty() {
        view! { <div class="fmeta">"no text hunks"</div> }.into_any()
    } else {
        render_file_diff(fctx, file, file_comments)
    }
}

fn render_file_diff(
    fctx: &FileDiffContext<'_>,
    file: &DiffFile,
    file_comments: &FileCommentMap,
) -> AnyView {
    let mut rendered_keys: HashSet<(anvil_client::DiffSide, u64)> = HashSet::new();
    let md_ctx = fctx
        .ctx
        .md_ctx(
            Some(fctx.repo),
            fctx.git_ref,
            "",
            std::collections::BTreeSet::new(),
        )
        .at_commit(fctx.commit);
    let rows_view = file
        .hunks
        .iter()
        .flat_map(|hunk| {
            let mut out: Vec<AnyView> = vec![
                view! { <tr class="hk"><td colspan="4">{hunk.header.clone()}</td></tr> }.into_any(),
            ];
            if fctx.split {
                append_split_hunk_rows(
                    fctx,
                    &file.path,
                    hunk,
                    file_comments,
                    &mut rendered_keys,
                    &md_ctx,
                    &mut out,
                );
            } else {
                append_unified_hunk_rows(
                    fctx,
                    &file.path,
                    hunk,
                    file_comments,
                    &mut rendered_keys,
                    &md_ctx,
                    &mut out,
                );
            }
            out
        })
        .collect_view();
    let colgroup = if fctx.split {
        view! { <colgroup><col class="lnc" /><col /><col class="lnc" /><col /></colgroup> }
            .into_any()
    } else {
        view! { <colgroup><col class="lnc" /><col class="lnc" /><col class="sgc" /><col /></colgroup> }.into_any()
    };
    let stray_view = render_stray_comments(fctx.ctx, file_comments, &rendered_keys, &md_ctx);
    view! {
        <table class="diff">
            {colgroup}
            <tbody>{rows_view}</tbody>
        </table>
        {stray_view}
    }
    .into_any()
}

/// Resolved display line numbers and comment anchors for a single split-diff table row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitRowPlan {
    pub left_line_num: Option<u64>,
    pub right_line_num: Option<u64>,
    pub left_anchor: Option<LineAnchor>,
    pub right_anchor: Option<LineAnchor>,
}

/// Computes split-diff line numbers and inline-comment anchors for `pair`.  - The left side always displays `old_line`, and the right side always displays `new_line`. - Context rows attach comment buttons, threads, and composers only on the right (`DiffSide::New`) so unchanged context lines never render duplicate comments or composers.
#[must_use]
pub fn plan_split_row(file_path: &str, pair: &anvil_client::SplitRow) -> SplitRowPlan {
    let left_line_num = pair.left.as_ref().and_then(|l| l.old_line);
    let right_line_num = pair.right.as_ref().and_then(|r| r.new_line);
    let left_anchor = pair
        .left
        .as_ref()
        .filter(|l| l.kind == DiffLineKind::Del)
        .and_then(|l| anchor_of(file_path, l));
    let right_anchor = pair.right.as_ref().and_then(|r| anchor_of(file_path, r));
    SplitRowPlan {
        left_line_num,
        right_line_num,
        left_anchor,
        right_anchor,
    }
}

fn append_split_hunk_rows(
    fctx: &FileDiffContext<'_>,
    file_path: &str,
    hunk: &anvil_client::DiffHunk,
    file_comments: &FileCommentMap,
    rendered_keys: &mut HashSet<(anvil_client::DiffSide, u64)>,
    md_ctx: &MdContext,
    out: &mut Vec<AnyView>,
) {
    for pair in split_rows(hunk) {
        if let Some(meta) = pair.meta {
            out.push(view! { <tr class="nl"><td colspan="4">{meta}</td></tr> }.into_any());
            continue;
        }
        let plan = plan_split_row(file_path, &pair);
        let left_td = render_split_side(
            file_path,
            pair.left.as_ref(),
            plan.left_line_num,
            plan.left_anchor.clone(),
            fctx.can_comment,
            fctx.active_anchor,
        );
        let right_td = render_split_side(
            file_path,
            pair.right.as_ref(),
            plan.right_line_num,
            plan.right_anchor.clone(),
            fctx.can_comment,
            fctx.active_anchor,
        );
        out.push(view! { <tr>{left_td}{right_td}</tr> }.into_any());
        for anchor in [plan.left_anchor, plan.right_anchor].into_iter().flatten() {
            if let Some(row) =
                render_inline_comment_row(fctx, &anchor, file_comments, rendered_keys, md_ctx)
            {
                out.push(row);
            }
        }
    }
}

fn append_unified_hunk_rows(
    fctx: &FileDiffContext<'_>,
    file_path: &str,
    hunk: &anvil_client::DiffHunk,
    file_comments: &FileCommentMap,
    rendered_keys: &mut HashSet<(anvil_client::DiffSide, u64)>,
    md_ctx: &MdContext,
    out: &mut Vec<AnyView>,
) {
    for line in &hunk.lines {
        if line.kind == DiffLineKind::NoNewline {
            out.push(
                view! { <tr class="nl"><td colspan="4">{line.text.clone()}</td></tr> }.into_any(),
            );
            continue;
        }
        let anchor = anchor_of(file_path, line);
        out.push(render_unified_line_row(
            file_path,
            line,
            anchor.clone(),
            fctx.can_comment,
            fctx.active_anchor,
        ));
        if let Some(a) = anchor
            && let Some(row) =
                render_inline_comment_row(fctx, &a, file_comments, rendered_keys, md_ctx)
        {
            out.push(row);
        }
    }
}

fn render_unified_line_row(
    file_path: &str,
    line: &DiffLine,
    anchor: Option<LineAnchor>,
    can_comment: bool,
    active_anchor: RwSignal<Option<LineAnchor>>,
) -> AnyView {
    let old_num = line.old_line.map_or_else(String::new, |n| n.to_string());
    let new_num = line.new_line.map_or_else(String::new, |n| n.to_string());
    let (cls, sign) = match line.kind {
        DiffLineKind::Add => ("a", "+"),
        DiffLineKind::Del => ("d", "−"),
        DiffLineKind::Context | DiffLineKind::NoNewline => ("", " "),
    };
    let (old_anchor, new_anchor) = if line.kind == DiffLineKind::Del {
        (anchor, None)
    } else {
        (None, anchor)
    };
    let old_btn = render_line_comment_button(can_comment, old_anchor, active_anchor);
    let new_btn = render_line_comment_button(can_comment, new_anchor, active_anchor);
    let content = render_source(
        anvil_client::SyntaxLang::from_path_or_tag(file_path),
        &line.text,
        line.emphasis,
    );
    view! {
        <tr>
            <td class="ln">{old_btn}{old_num}</td>
            <td class="ln">{new_btn}{new_num}</td>
            <td class=format!("sg {cls}")>{sign}</td>
            <td class=cls>{content}</td>
        </tr>
    }
    .into_any()
}

fn render_stray_comments(
    ctx: AppCtx,
    file_comments: &FileCommentMap,
    rendered_keys: &HashSet<(anvil_client::DiffSide, u64)>,
    md_ctx: &MdContext,
) -> Option<AnyView> {
    let stray: Vec<IssueComment> = file_comments
        .iter()
        .filter(|(k, _)| !rendered_keys.contains(*k))
        .flat_map(|(_, list)| list.iter().cloned())
        .collect();
    if stray.is_empty() {
        return None;
    }
    let now = ctx.now_secs.get();
    Some(
        view! {
            <div class="fmeta lcs">
                <div class="m small">"comments on other lines:"</div>
                {stray.into_iter().map(|c| render_comment_card(&c, now, md_ctx)).collect_view()}
            </div>
        }
        .into_any(),
    )
}

fn render_line_comment_button(
    can_comment: bool,
    anchor: Option<LineAnchor>,
    active_anchor: RwSignal<Option<LineAnchor>>,
) -> Option<AnyView> {
    if !can_comment {
        return None;
    }
    let a = anchor?;
    Some(
        view! {
            <button
                type="button"
                class="lc"
                title="comment on line"
                on:click=move |_| active_anchor.set(Some(a.clone()))
            >
                "+"
            </button>
        }
        .into_any(),
    )
}

fn render_split_side(
    file_path: &str,
    line: Option<&DiffLine>,
    line_num: Option<u64>,
    anchor: Option<LineAnchor>,
    can_comment: bool,
    active_anchor: RwSignal<Option<LineAnchor>>,
) -> AnyView {
    let Some(l) = line else {
        return view! { <td class="ln e"></td><td class="e"></td> }.into_any();
    };
    let num = line_num.map_or_else(String::new, |n| n.to_string());
    let cls = match l.kind {
        DiffLineKind::Add => "a",
        DiffLineKind::Del => "d",
        DiffLineKind::Context | DiffLineKind::NoNewline => "",
    };
    let add_btn = render_line_comment_button(can_comment, anchor, active_anchor);
    let content = render_source(
        anvil_client::SyntaxLang::from_path_or_tag(file_path),
        &l.text,
        l.emphasis,
    );
    view! {
        <td class="ln">{add_btn}{num}</td>
        <td class=cls>{content}</td>
    }
    .into_any()
}

fn render_inline_comment_row(
    fctx: &FileDiffContext<'_>,
    anchor: &LineAnchor,
    file_comments: &FileCommentMap,
    rendered_keys: &mut HashSet<(anvil_client::DiffSide, u64)>,
    md_ctx: &MdContext,
) -> Option<AnyView> {
    let key = (anchor.side, anchor.line);
    let existing = file_comments.get(&key).cloned().unwrap_or_default();
    if !existing.is_empty() {
        rendered_keys.insert(key);
    }
    if existing.is_empty() && fctx.pr_number.is_none() {
        return None;
    }
    let anchor_owned = anchor.clone();
    let repo_owned = fctx.repo.to_owned();
    let mc = md_ctx.clone();
    let ctx = fctx.ctx;
    let active_anchor = fctx.active_anchor;
    let pr_number = fctx.pr_number;
    let now = ctx.now_secs.get();
    let has_existing = !existing.is_empty();

    let view_row = move || {
        let is_open = active_anchor.get().as_ref() == Some(&anchor_owned);
        if !has_existing && !is_open {
            return None;
        }
        let existing_views = existing
            .iter()
            .map(|c| render_comment_card(c, now, &mc))
            .collect_view();
        let composer = is_open.then_some(pr_number).flatten().map(|pr_num| {
            render_inline_composer(ctx, &repo_owned, pr_num, &anchor_owned, active_anchor, &mc)
        });
        Some(view! {
            <tr class="lcm">
                <td colspan="4">{existing_views}{composer}</td>
            </tr>
        })
    };
    Some(view_row.into_any())
}

fn render_inline_composer(
    ctx: AppCtx,
    repo: &str,
    pr_num: u64,
    anchor: &LineAnchor,
    active_anchor: RwSignal<Option<LineAnchor>>,
    md_ctx: &MdContext,
) -> AnyView {
    let draft_key = format!(
        "pr-{repo}-{pr_num}-{}-{}-{}",
        anchor.file_path,
        anchor.side.as_str(),
        anchor.line
    );
    let text = RwSignal::new(ctx.read_draft(&draft_key));
    let preview = RwSignal::new(false);
    let busy = RwSignal::new(false);
    let err = RwSignal::new(Option::<String>::None);
    let r = repo.to_owned();
    let a = anchor.clone();
    let dk = draft_key.clone();
    let on_submit = Callback::new(move |body: String| {
        let client = ctx.client();
        let (r, a, dk) = (r.clone(), a.clone(), dk.clone());
        busy.set(true);
        err.set(None);
        spawn_local(async move {
            let res = client.create_pr_comment(&r, pr_num, &body, Some(&a)).await;
            finish_inline_comment_submit(
                ctx,
                &dk,
                &body,
                &a,
                InlineComposerSignals {
                    text,
                    preview,
                    busy,
                    err,
                    active_anchor,
                },
                res.map(|_| ()).map_err(|e| e.to_string()),
            );
        });
    });
    let on_cancel = Callback::new(move |()| active_anchor.set(None));
    let placeholder = format!(
        "comment on {}:{} ({})...",
        anchor.file_path,
        anchor.line,
        anchor.side.as_str()
    );
    view! {
        <MdComposer
            draft_key=draft_key
            placeholder=placeholder
            submit_label="comment"
            md_ctx=md_ctx.clone()
            text=text
            preview=preview
            busy=busy
            error=err
            cancel=on_cancel
            on_submit=on_submit
        />
    }
    .into_any()
}

#[derive(Clone, Copy)]
struct InlineComposerSignals {
    text: RwSignal<String>,
    preview: RwSignal<bool>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
    active_anchor: RwSignal<Option<LineAnchor>>,
}

fn finish_inline_comment_submit(
    ctx: AppCtx,
    draft_key: &str,
    submitted_body: &str,
    anchor: &LineAnchor,
    sig: InlineComposerSignals,
    res: Result<(), String>,
) {
    match res {
        Ok(()) => {
            let cleared = ctx.clear_composer_if_unchanged(draft_key, sig.text, submitted_body);
            let _ = sig.busy.try_set(false);
            if cleared {
                let _ = sig.preview.try_set(false);
                let _ = sig.active_anchor.try_update(|cur| {
                    if cur.as_ref() == Some(anchor) {
                        *cur = None;
                    }
                });
            }
            ctx.bump_tick();
        }
        Err(msg) => {
            let _ = sig.err.try_set(Some(msg));
            let _ = sig.busy.try_set(false);
        }
    }
}

/// Renders one comment block (`.cm` with `#c{id}` anchor).
pub fn render_comment_card(comment: &IssueComment, now_secs: i64, md_ctx: &MdContext) -> AnyView {
    let cid = format!("c{}", comment.id);
    let when = ago(comment.created_at, now_secs);
    let author = comment.author.clone();
    let body = comment.body.clone();
    let mc = md_ctx.clone();
    view! {
        <div class="cm" id=cid>
            <div class="who">
                <b>{author}</b>
                " · "
                {when}
            </div>
            <MarkdownView text=body ctx=mc />
        </div>
    }
    .into_any()
}

pub(crate) fn render_source(
    lang: anvil_client::SyntaxLang,
    text: &str,
    emphasis: Option<EmphasisSpan>,
) -> AnyView {
    use anvil_client::TokenKind;
    if lang == anvil_client::SyntaxLang::Plain && emphasis.is_none() {
        return text.to_owned().into_any();
    }
    anvil_client::highlight::code_runs(lang, text, emphasis)
        .into_iter()
        .map(|run| {
            let class = match run.kind {
                TokenKind::Keyword => "syn-keyword",
                TokenKind::Type => "syn-type",
                TokenKind::String => "syn-string",
                TokenKind::Comment => "syn-comment",
                TokenKind::Number => "syn-number",
                TokenKind::Macro => "syn-macro",
                TokenKind::Plain => "",
            };
            let value = run.text.to_owned();
            if run.emphasized {
                view! { <em class=class>{value}</em> }.into_any()
            } else if class.is_empty() {
                value.into_any()
            } else {
                view! { <span class=class>{value}</span> }.into_any()
            }
        })
        .collect_view()
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anvil_client::{DiffSide, parse_diff};

    fn anchor(side: DiffSide, line: u64) -> LineAnchor {
        LineAnchor {
            file_path: "src/lib.rs".into(),
            side,
            line,
        }
    }

    fn sample_split_plans() -> Result<[SplitRowPlan; 4], &'static str> {
        let raw = "diff --git a/src/lib.rs b/src/lib.rs\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -10,4 +20,5 @@\n ctx_before\n-old_val\n+new_val_1\n+new_val_2\n ctx_after\n";
        let files = parse_diff(raw);
        let hunk = files
            .first()
            .and_then(|file| file.hunks.first())
            .ok_or("expected a diff hunk")?;
        let rows = split_rows(hunk);
        rows.iter()
            .map(|r| plan_split_row("src/lib.rs", r))
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "expected four split rows")
    }

    #[test]
    fn split_context_row_shows_old_on_left_new_on_right_and_anchors_only_right()
    -> Result<(), &'static str> {
        let [before, pair, added, after] = sample_split_plans()?;

        assert_eq!(
            before,
            SplitRowPlan {
                left_line_num: Some(10),
                right_line_num: Some(20),
                left_anchor: None,
                right_anchor: Some(anchor(DiffSide::New, 20)),
            }
        );
        assert_eq!(
            after,
            SplitRowPlan {
                left_line_num: Some(12),
                right_line_num: Some(23),
                left_anchor: None,
                right_anchor: Some(anchor(DiffSide::New, 23)),
            }
        );

        assert_eq!(
            pair,
            SplitRowPlan {
                left_line_num: Some(11),
                right_line_num: Some(21),
                left_anchor: Some(anchor(DiffSide::Old, 11)),
                right_anchor: Some(anchor(DiffSide::New, 21)),
            }
        );
        assert_eq!(
            added,
            SplitRowPlan {
                left_line_num: None,
                right_line_num: Some(22),
                left_anchor: None,
                right_anchor: Some(anchor(DiffSide::New, 22)),
            }
        );
        Ok(())
    }

    #[test]
    fn inline_comment_submit_completion_handles_disposed_signals_without_panicking() {
        let root_owner = Owner::new();
        root_owner.with(|| {
            let ctx = AppCtx::init();
            let target_anchor = anchor(DiffSide::New, 20);
            let other_anchor = anchor(DiffSide::New, 42);
            let active_anchor = RwSignal::new(Some(other_anchor.clone()));

            let dk1 = "pr-demo-62-src/lib.rs-new-20";
            ctx.write_draft(dk1, "looks good");
            let composer_owner = Owner::new();
            let sig1 = composer_owner.with(|| InlineComposerSignals {
                text: RwSignal::new("looks good".to_owned()),
                preview: RwSignal::new(true),
                busy: RwSignal::new(true),
                err: RwSignal::new(None),
                active_anchor,
            });
            composer_owner.cleanup();

            let tick_before = ctx.tick.get_untracked();
            finish_inline_comment_submit(ctx, dk1, "looks good", &target_anchor, sig1, Ok(()));
            assert_eq!(ctx.read_draft_opt(dk1), None);
            assert_eq!(ctx.tick.get_untracked(), tick_before + 1);
            assert_eq!(active_anchor.get_untracked(), Some(other_anchor));

            let dk2 = "pr-demo-62-src/lib.rs-new-21";
            ctx.write_draft(dk2, "nit");
            let view_owner = Owner::new();
            let sig2 = view_owner.with(|| InlineComposerSignals {
                text: RwSignal::new("nit".to_owned()),
                preview: RwSignal::new(false),
                busy: RwSignal::new(true),
                err: RwSignal::new(None),
                active_anchor: RwSignal::new(Some(target_anchor.clone())),
            });
            view_owner.cleanup();

            finish_inline_comment_submit(
                ctx,
                dk2,
                "nit",
                &target_anchor,
                sig2,
                Err("network error".to_owned()),
            );
            assert_eq!(ctx.read_draft(dk2), "nit");
        });
    }
}
