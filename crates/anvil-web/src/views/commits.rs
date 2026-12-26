use crate::components::{Icon, icon};
use crate::marks::StateTag;
use anvil_client::{
    Branch, CommitDetail, CommitLog, CommitSummary, Compare, Moved, PrTab, PromotionPair,
    PullRequest, Route, ago, day, open_promotion_pr, parse_diff, plural, promotion_pair, short_sha,
};
use leptos::prelude::*;

use crate::components::{DiffView, RefPicker};
use crate::state::{ActiveSheet, AppCtx};
use crate::views::code::resolve_ref_or_default;

const COMMITS_PAGE: usize = 50;

/// Computes `(newer_href, older_href)` pagination links for `/:repo/commits[/*ref]?skip=N`.
#[must_use]
pub fn commit_page_hrefs(
    repo: &str,
    git_ref: &str,
    skip: usize,
    has_more: bool,
) -> (Option<String>, Option<String>) {
    let ref_opt = (!git_ref.is_empty()).then(|| git_ref.to_owned());
    let newer = (skip > 0).then(|| {
        Route::Commits {
            repo: repo.to_owned(),
            git_ref: ref_opt.clone(),
            skip: skip.saturating_sub(COMMITS_PAGE),
        }
        .to_href()
    });
    let older = has_more.then(|| {
        Route::Commits {
            repo: repo.to_owned(),
            git_ref: ref_opt,
            skip: skip.saturating_add(COMMITS_PAGE),
        }
        .to_href()
    });
    (newer, older)
}

/// Renders `/:repo/commits[/*ref]?skip=N` grouped by UTC day with URL-routed pagination links.
#[component]
pub fn CommitsView(repo: String, git_ref: Option<String>, skip: usize) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    if !ctx.caps.get_untracked().supports_browse() {
        return view! { <div class="empty">"commit history is not enabled on this server"</div> }
            .into_any();
    }

    let repo_stored = StoredValue::new(repo);
    let ref_stored = StoredValue::new(git_ref);

    let reload = RwSignal::new(0);
    let followed = ctx.follow_default(reload, repo_stored.get_value());
    let data = ctx.code_resource(
        reload,
        move || {
            let client = ctx.client();
            let r = repo_stored.get_value();
            let ref_opt = ref_stored.get_value();
            async move {
                let chosen_ref = resolve_ref_or_default(ctx, &r, ref_opt, followed).await;
                client
                    .list_commits(&r, &chosen_ref, skip, COMMITS_PAGE)
                    .await
            }
        },
        move |log| {
            let (client, r) = (ctx.client(), repo_stored.get_value());
            async move { client.has_moved(&r, &log.git_ref, &log.commit).await }
        },
    );
    let branches = ctx.ref_choices(repo_stored.get_value());

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading commits..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(log)) => {
                render_commits_body(ctx, &repo_stored.get_value(), skip, log, branches)
            }
        }}
    }
    .into_any()
}

fn render_commits_body(
    ctx: AppCtx,
    repo: &str,
    skip: usize,
    log: CommitLog,
    branches: Signal<Vec<Branch>>,
) -> AnyView {
    let current_ref = log.git_ref;
    let r_pick = repo.to_owned();
    let on_pick = Callback::new(move |next_ref: String| {
        ctx.navigate_route(&Route::Commits {
            repo: r_pick.clone(),
            git_ref: Some(next_ref),
            skip: 0,
        });
    });

    let (newer_href, older_href) = commit_page_hrefs(repo, &current_ref, skip, log.has_more);
    let show_pager = newer_href.is_some() || older_href.is_some();
    let grouped = render_grouped_commits(repo, &log.commits, ctx.now_secs.get());

    view! {
        <div class="bar"><RefPicker branches=branches current=current_ref on_pick=on_pick /></div>
        {if grouped.is_empty() {
            view! { <div class="empty">"no commits"</div> }.into_any()
        } else {
            grouped.into_view().into_any()
        }}
        {show_pager.then(|| view! {
            <div class="bar tight">
                {newer_href.map(|href| view! { <a class="btn" href=href>"← newer"</a> })}
                <span class="grow"></span>
                {older_href.map(|href| view! { <a class="btn" href=href>"older →"</a> })}
            </div>
        })}
    }
    .into_any()
}

fn render_grouped_commits(repo: &str, commits: &[CommitSummary], now: i64) -> Vec<AnyView> {
    commits
        .chunk_by(|a, b| day(a.author_time) == day(b.author_time))
        .map(|group| {
            let date = group.first().map(|c| day(c.author_time));
            let rows = group
                .iter()
                .map(|c| render_commit_row(repo, c.clone(), now))
                .collect_view();
            view! { <div class="day">{date}</div><div class="soft">{rows}</div> }.into_any()
        })
        .collect()
}

fn render_commit_row(repo: &str, c: CommitSummary, now: i64) -> AnyView {
    let href = Route::Commit {
        repo: repo.to_owned(),
        sha: c.sha,
    }
    .to_href();
    let sub = format!("{} · {}", c.author_name, ago(c.author_time, now));
    view! {
        <a class="row" href=href>
            <span class="main">
                <span class="rt"><b>{c.summary}</b></span>
                <span class="rs">{icon(Icon::Commit)}{sub}</span>
            </span>
            <span class="rv sha">{c.short_sha}</span>
        </a>
    }
    .into_any()
}

/// Renders `/:repo/commit/:sha`.
#[component]
pub fn CommitDetailView(repo: String, sha: String) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    if !ctx.caps.get_untracked().supports_browse() {
        return view! { <div class="empty">"commit view is not enabled on this server"</div> }
            .into_any();
    }

    let repo_stored = StoredValue::new(repo);
    let sha_stored = StoredValue::new(sha);
    let data = ctx.code_resource(
        RwSignal::new(0),
        move || {
            let client = ctx.client();
            let (r, s) = (repo_stored.get_value(), sha_stored.get_value());
            async move { client.get_commit(&r, &s).await }
        },
        |_| std::future::ready(Moved::No),
    );

    Effect::new(move |_| {
        if data.get().is_some() {
            ctx.notify_anchor_ready();
        }
    });

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading commit..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(detail)) => {
                render_commit_detail_body(&repo_stored.get_value(), detail, ctx.now_secs.get())
            }
        }}
    }
    .into_any()
}

fn render_commit_detail_body(repo: &str, detail: CommitDetail, now: i64) -> AnyView {
    let c = detail.commit;
    let files = parse_diff(&detail.diff);
    let truncated = detail.diff_truncated;
    let tree_href = Route::tree(repo, &c.sha, "").to_href();
    let parents: Vec<(String, String)> = c
        .parents
        .iter()
        .map(|p| {
            let href = Route::Commit {
                repo: repo.to_owned(),
                sha: p.clone(),
            }
            .to_href();
            (short_sha(p), href)
        })
        .collect();

    view! {
        <h1 class="title">{c.summary}</h1>
        <div class="meta">
            <b>{c.author_name}</b>
            <span>{ago(c.author_time, now)}</span>
            <span class="sha">{c.short_sha}</span>
            {(!parents.is_empty()).then(|| view! {
                <span>
                    "parents: "
                    {parents.into_iter().map(|(lbl, href)| view! { <a class="sha" href=href>{lbl}</a> " " }).collect_view()}
                </span>
            })}
            <span class="grow"></span>
            <a class="btn" href=tree_href>"browse tree"</a>
        </div>
        {(!c.body.trim().is_empty()).then(|| view! { <pre class="msg">{c.body}</pre> })}
        <DiffView files=files repo=repo.to_owned() git_ref=c.sha truncated=truncated />
    }
    .into_any()
}

/// Returns the validated [`PromotionPair`] only when `(base, head)` is a supported promotion pair (`staging` → `main`/`master`) and `ahead_by > 0`.
#[must_use]
pub fn eligible_promotion_pair(base: &str, head: &str, ahead_by: u64) -> Option<PromotionPair> {
    if ahead_by == 0 {
        return None;
    }
    promotion_pair(base, head)
}

#[derive(Debug, Clone, Default, PartialEq)]
struct LinkedPr {
    checked: bool,
    open: Option<PullRequest>,
}

fn linked_pr(prs: Vec<PullRequest>, base: &str, head: &str) -> LinkedPr {
    let open = if let Some(pair) = promotion_pair(base, head) {
        open_promotion_pr(&prs, &pair).cloned()
    } else {
        prs.into_iter()
            .find(|p| p.state == "open" && p.base_branch == base && p.head_branch == head)
    };
    LinkedPr {
        checked: true,
        open,
    }
}

type CompareRefs = StoredValue<(String, String, String)>;

fn compare_resource(
    ctx: AppCtx,
    refs: CompareRefs,
    three_dot: bool,
) -> LocalResource<Result<Compare, anvil_client::ClientError>> {
    ctx.code_resource(
        RwSignal::new(0),
        move || {
            let (client, (r, b, h)) = (ctx.client(), refs.get_value());
            async move { client.compare(&r, &b, &h, three_dot).await }
        },
        move |cmp| {
            let (client, (r, b, h)) = (ctx.client(), refs.get_value());
            async move {
                let (base_moved, head_moved) = tokio::join!(
                    client.has_moved(&r, &b, &cmp.base_sha),
                    client.has_moved(&r, &h, &cmp.head_sha)
                );
                base_moved.or(head_moved)
            }
        },
    )
}

fn linked_pr_memo(ctx: AppCtx, refs: CompareRefs) -> Memo<LinkedPr> {
    let prs = ctx.live_resource(move || {
        let (client, (r, b, h)) = (ctx.client(), refs.get_value());
        async move { linked_pr(client.list_prs(&r, true).await.unwrap_or_default(), &b, &h) }
    });
    Memo::new(move |_| prs.get().unwrap_or_default())
}

/// Renders `/:repo/compare/:base...:head` with swap, linked PR, one-click Promote sheet, commits, and diff.
#[component]
pub fn CompareView(repo: String, base: String, head: String, three_dot: bool) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    if !ctx.caps.get_untracked().supports_browse() {
        return view! { <div class="empty">"compare view is not enabled on this server"</div> }
            .into_any();
    }

    let refs = StoredValue::new((repo.clone(), base.clone(), head.clone()));
    let data = compare_resource(ctx, refs, three_dot);
    let linked = linked_pr_memo(ctx, refs);

    Effect::new(move |_| {
        if data.get().is_some() {
            ctx.notify_anchor_ready();
        }
    });

    let sep = if three_dot { "..." } else { ".." };
    let swap_href = Route::Compare {
        repo,
        base: head.clone(),
        head: base.clone(),
        three_dot,
    }
    .to_href();

    view! {
        <h1 class="title">{format!("{base}{sep}{head}")}</h1>
        {move || match data.get() {
            None => view! { <div class="empty">"comparing refs..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(cmp)) => {
                let (repo, base, head) = refs.get_value();
                render_compare_body(ctx, &repo, &base, &head, &swap_href, cmp, linked)
            }
        }}
    }
    .into_any()
}

fn render_compare_body(
    ctx: AppCtx,
    repo: &str,
    base: &str,
    head: &str,
    swap_href: &str,
    cmp: Compare,
    linked: Memo<LinkedPr>,
) -> AnyView {
    let now = ctx.now_secs.get();
    let files = parse_diff(&cmp.diff);
    let truncated = cmp.diff_truncated;
    let pair = eligible_promotion_pair(base, head, cmp.ahead_by);
    let promo_btn = render_promote_button(ctx, repo.to_owned(), pair, &cmp, linked);
    let repo_card = repo.to_owned();
    let pr_card = move || {
        linked
            .get()
            .open
            .map(|pr| render_compare_pr_card(&repo_card, pr))
    };
    let commits_list = (!cmp.commits.is_empty()).then(|| {
        let count_lbl = plural(u64::try_from(cmp.commits.len()).unwrap_or(0), "commit");
        let rows = cmp
            .commits
            .into_iter()
            .map(|c| render_commit_row(repo, c, now))
            .collect_view();
        view! { <div class="day">{count_lbl}</div><div class="soft">{rows}</div> }
    });

    view! {
        <div class="bar">
            <span class="m">
                {format!("{} ahead · {} behind · {}", cmp.ahead_by, cmp.behind_by, plural(cmp.stats.files_changed, "file"))}
            </span>
            <span class="grow"></span>
            <a class="btn" href=swap_href.to_owned()>"swap"</a>
            {promo_btn}
        </div>
        {pr_card}
        {commits_list}
        <DiffView files=files repo=repo.to_owned() git_ref=head.to_owned() truncated=truncated />
    }
    .into_any()
}

fn render_promote_button(
    ctx: AppCtx,
    repo: String,
    pair: Option<PromotionPair>,
    cmp: &Compare,
    linked: Memo<LinkedPr>,
) -> AnyView {
    let (ahead_by, head_sha, promoted) = (cmp.ahead_by, cmp.head_sha.clone(), cmp.commits.clone());
    let button = move || {
        let LinkedPr { checked, open } = linked.get();
        let pair = pair
            .clone()
            .filter(|_| checked && !open.as_ref().is_some_and(|pr| pr.draft))?;
        let label = format!("promote {} → {}", pair.from, pair.to);
        let sheet = ActiveSheet::Promote {
            repo: repo.clone(),
            base_branch: pair.to,
            head_branch: pair.from,
            head_sha: head_sha.clone(),
            ahead_by,
            open_pr_number: open.map(|pr| pr.number),
            commits: promoted.clone(),
        };
        Some(view! {
            <button type="button" class="primary" on:click=move |_| ctx.sheet.set(Some(sheet.clone()))>
                {label}
            </button>
        })
    };
    button.into_any()
}

fn render_compare_pr_card(repo: &str, pr: PullRequest) -> AnyView {
    let href = Route::PrDetail {
        repo: repo.to_owned(),
        number: pr.number,
        tab: PrTab::Conversation,
        target_comment: None,
    }
    .to_href();
    view! {
        <a class="card link" href=href>
            <div class="line">
                <b>{icon(Icon::Pull)}{format!("#{} · {}", pr.number, pr.title)}</b>
                <span class="grow"></span>
                <StateTag state=pr.display_state().to_owned() />
            </div>
        </a>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anvil_client::{WebRoute, parse_url};

    #[test]
    fn commit_page_hrefs_roundtrip_skip_offsets() {
        let (newer, older) = commit_page_hrefs("anvil-ui", "staging", 0, true);
        assert_eq!(newer, None);
        assert_eq!(older.as_deref(), Some("/anvil-ui/commits/staging?skip=50"));

        let (newer2, older2) = commit_page_hrefs("anvil-ui", "staging", 50, true);
        assert_eq!(newer2.as_deref(), Some("/anvil-ui/commits/staging"));
        assert_eq!(
            older2.as_deref(),
            Some("/anvil-ui/commits/staging?skip=100")
        );

        let (newer3, older3) = commit_page_hrefs("anvil-ui", "staging", 100, false);
        assert_eq!(newer3.as_deref(), Some("/anvil-ui/commits/staging?skip=50"));
        assert_eq!(older3, None);

        let href = older.as_deref().unwrap_or("");
        let (path, search) = href.split_once('?').unwrap_or((href, ""));
        assert_eq!(
            parse_url(path, search, ""),
            WebRoute::Known(Route::Commits {
                repo: "anvil-ui".into(),
                git_ref: Some("staging".into()),
                skip: 50,
            })
        );
    }

    #[test]
    fn eligible_promotion_pair_restricts_to_staging_into_protected_base_with_commits() {
        assert_eq!(
            eligible_promotion_pair("main", "staging", 3),
            Some(PromotionPair {
                from: "staging".into(),
                to: "main".into(),
            })
        );
        assert_eq!(
            eligible_promotion_pair("master", "staging", 1),
            Some(PromotionPair {
                from: "staging".into(),
                to: "master".into(),
            })
        );

        assert_eq!(eligible_promotion_pair("main", "staging", 0), None);
        assert_eq!(eligible_promotion_pair("staging", "feat/x", 4), None);
        assert_eq!(eligible_promotion_pair("main", "feat/x", 4), None);
        assert_eq!(eligible_promotion_pair("staging", "main", 4), None);
        assert_eq!(eligible_promotion_pair("release", "staging", 4), None);
        assert_eq!(eligible_promotion_pair("feat/a", "feat/b", 4), None);
    }
}
