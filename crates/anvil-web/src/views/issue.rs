//! Issue detail, edit, state toggle, and comment thread view (`/:repo/issues/:n`).

use crate::components::{Icon, icon};
use std::collections::BTreeSet;

use anvil_client::{
    ClientError, Issue, IssueComment, MdContext, UpdateIssueRequest, ago, parse_labels,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::components::{
    EditLifecycle, Labels, MarkdownView, StateTag, TitleBodyEditor, render_comment_card,
    render_composer_body, render_write_preview_tabs,
};
use crate::state::AppCtx;

/// Resolved initial edit-form values combining optional saved drafts (including deliberately
/// emptied `Some("")`) with server fallbacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEditFields {
    pub title: String,
    pub body: String,
    pub labels: String,
    pub has_draft: bool,
}

/// Resolves issue edit fields from optional persisted drafts and server values.
#[must_use]
pub fn resolve_issue_edit_fields(
    server_title: &str,
    server_body: &str,
    server_labels: &[String],
    draft_title: Option<String>,
    draft_body: Option<String>,
    draft_labels: Option<String>,
) -> ResolvedEditFields {
    let has_draft = draft_title.is_some() || draft_body.is_some() || draft_labels.is_some();
    ResolvedEditFields {
        title: draft_title.unwrap_or_else(|| server_title.to_owned()),
        body: draft_body.unwrap_or_else(|| server_body.to_owned()),
        labels: draft_labels.unwrap_or_else(|| server_labels.join(", ")),
        has_draft,
    }
}

#[derive(Clone)]
struct IssueEditKeys {
    title: String,
    body: String,
    labels: String,
}

impl IssueEditKeys {
    fn new(repo: &str, number: u64) -> Self {
        Self {
            title: format!("issue-edit-title-{repo}-{number}"),
            body: format!("issue-edit-body-{repo}-{number}"),
            labels: format!("issue-edit-labels-{repo}-{number}"),
        }
    }

    fn clear(&self, ctx: AppCtx) {
        ctx.clear_draft(&self.title);
        ctx.clear_draft(&self.body);
        ctx.clear_draft(&self.labels);
    }

    fn has_any(&self, ctx: AppCtx) -> bool {
        ctx.read_draft_opt(&self.title).is_some()
            || ctx.read_draft_opt(&self.body).is_some()
            || ctx.read_draft_opt(&self.labels).is_some()
    }
}

#[derive(Clone, Copy)]
struct IssueEditState {
    editing: RwSignal<bool>,
    hydrated: RwSignal<bool>,
    title: RwSignal<String>,
    body: RwSignal<String>,
    labels: RwSignal<String>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
    keys: StoredValue<IssueEditKeys>,
}

#[derive(Clone, Copy)]
struct IssueCommentState {
    text: RwSignal<String>,
    preview: RwSignal<bool>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
    draft_key: StoredValue<String>,
}

/// Renders `/:repo/issues/:number`.
#[component]
pub fn IssueDetailView(repo: String, number: u64) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };

    let repo_stored = StoredValue::new(repo.clone());
    let edit_keys = IssueEditKeys::new(&repo, number);
    let restored_editing = edit_keys.has_any(ctx);
    let edit = IssueEditState {
        editing: RwSignal::new(restored_editing),
        hydrated: RwSignal::new(false),
        title: RwSignal::new(ctx.read_draft(&edit_keys.title)),
        body: RwSignal::new(ctx.read_draft(&edit_keys.body)),
        labels: RwSignal::new(ctx.read_draft(&edit_keys.labels)),
        busy: RwSignal::new(false),
        err: RwSignal::new(Option::<String>::None),
        keys: StoredValue::new(edit_keys),
    };
    let draft_key = format!("issue-{repo}-{number}");
    let comment = IssueCommentState {
        text: RwSignal::new(ctx.read_draft(&draft_key)),
        preview: RwSignal::new(false),
        busy: RwSignal::new(false),
        err: RwSignal::new(Option::<String>::None),
        draft_key: StoredValue::new(draft_key),
    };

    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
        let client = ctx.client();
        let r = repo_stored.get_value();
        async move {
            let (issue_res, comments_res) = tokio::join!(
                client.get_issue(&r, number),
                client.list_issue_comments(&r, number)
            );
            Ok::<_, ClientError>((issue_res?, comments_res))
        }
    });

    Effect::new(move |_| {
        if data.get().is_some() {
            ctx.notify_anchor_ready();
        }
    });

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading issue..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok((issue, comments))) => {
                render_issue_detail(ctx, issue, comments, edit, comment)
            }
        }}
    }
    .into_any()
}

fn hydrate_edit_fields(ctx: AppCtx, issue: &Issue, edit: IssueEditState) {
    let keys = edit.keys.get_value();
    let resolved = resolve_issue_edit_fields(
        &issue.title,
        &issue.body,
        &issue.labels,
        ctx.read_draft_opt(&keys.title),
        ctx.read_draft_opt(&keys.body),
        ctx.read_draft_opt(&keys.labels),
    );
    edit.title.set(resolved.title);
    edit.body.set(resolved.body);
    edit.labels.set(resolved.labels);
}

fn render_issue_comments(
    comments: Result<Vec<IssueComment>, ClientError>,
    now: i64,
    md_ctx: &MdContext,
) -> AnyView {
    match comments {
        Ok(list) => list
            .into_iter()
            .map(|c| render_comment_card(&c, now, md_ctx))
            .collect_view()
            .into_any(),
        Err(err) => view! {
            <div class="err" role="alert">{format!("comments unavailable: {err}")}</div>
        }
        .into_any(),
    }
}

fn render_issue_editor(ctx: AppCtx, repo: String, number: u64, edit: IssueEditState) -> AnyView {
    let on_save = build_save_issue_cb(ctx, repo, number, edit);
    let on_cancel = Callback::new(move |()| {
        edit.keys.get_value().clear(ctx);
        edit.hydrated.set(false);
        edit.err.set(None);
        edit.editing.set(false);
    });
    let edit_keys = edit.keys.get_value();
    view! {
        {move || edit.editing.get().then(|| view! {
            <TitleBodyEditor
                title=edit.title
                body=edit.body
                labels=edit.labels
                title_draft_key=edit_keys.title.clone()
                body_draft_key=edit_keys.body.clone()
                labels_draft_key=edit_keys.labels.clone()
                busy=edit.busy
                error=edit.err
                on_save=on_save
                on_cancel=on_cancel
            />
        })}
    }
    .into_any()
}

fn render_issue_detail(
    ctx: AppCtx,
    issue: Issue,
    comments: Result<Vec<IssueComment>, ClientError>,
    edit: IssueEditState,
    comment: IssueCommentState,
) -> AnyView {
    let now = ctx.now_secs.get();
    if edit.editing.get_untracked() && !edit.hydrated.get_untracked() {
        hydrate_edit_fields(ctx, &issue, edit);
        edit.hydrated.set(true);
    }
    let default_branch = ctx
        .cached_repo(&issue.repo)
        .map(|r| r.default_branch)
        .filter(|b| !b.is_empty());
    let md_ctx = ctx.md_ctx(
        Some(&issue.repo),
        default_branch.as_deref(),
        "",
        BTreeSet::new(),
    );
    let issue_for_edit = issue.clone();
    let start_edit = move |_| {
        hydrate_edit_fields(ctx, &issue_for_edit, edit);
        edit.hydrated.set(true);
        edit.err.set(None);
        edit.editing.set(true);
    };
    let comments_view = render_issue_comments(comments, now, &md_ctx);
    let editor_view = render_issue_editor(ctx, issue.repo.clone(), issue.number, edit);

    view! {
        <h1 class="title">
            {issue.title.clone()}
            " "
            <span class="m">{format!("#{}", issue.number)}</span>
        </h1>
        <div class="meta">
            <StateTag state=issue.state.clone() />
            <Labels labels=issue.labels.clone() />
            <span>{format!("opened {}", ago(issue.created_at, now))}</span>
            <span class="grow"></span>
            <button type="button" on:click=start_edit>{icon(Icon::Edit)}"Edit"</button>
        </div>
        {editor_view}
        {if issue.body.trim().is_empty() {
            view! { <div class="empty">"no description"</div> }.into_any()
        } else {
            view! { <MarkdownView text=issue.body.clone() ctx=md_ctx.clone() /> }.into_any()
        }}
        {comments_view}
        {render_issue_composer(ctx, &issue, comment, md_ctx)}
    }
    .into_any()
}

fn build_save_issue_cb(
    ctx: AppCtx,
    repo: String,
    number: u64,
    edit: IssueEditState,
) -> Callback<()> {
    Callback::new(move |()| {
        let title = edit.title.get_untracked();
        if title.trim().is_empty() || edit.busy.get_untracked() {
            return;
        }
        let patch = UpdateIssueRequest {
            title: Some(title),
            body: Some(edit.body.get_untracked()),
            state: None,
            labels: Some(parse_labels(&edit.labels.get_untracked())),
        };
        let (client, r, keys) = (ctx.client(), repo.clone(), edit.keys.get_value());
        let lifecycle = EditLifecycle {
            editing: edit.editing,
            hydrated: edit.hydrated,
            busy: edit.busy,
            err: edit.err,
        };
        edit.busy.set(true);
        edit.err.set(None);
        spawn_local(async move {
            let res = client.update_issue(&r, number, &patch).await;
            lifecycle.finish_save(ctx, res, || {
                keys.clear(ctx);
                true
            });
        });
    })
}

fn render_issue_composer(
    ctx: AppCtx,
    issue: &Issue,
    comment: IssueCommentState,
    md_ctx: MdContext,
) -> AnyView {
    let is_open = issue.state == "open";
    let next_state = if is_open { "closed" } else { "open" };
    let toggle_label = if is_open { "close" } else { "reopen" };
    let (repo, number) = (issue.repo.clone(), issue.number);

    let post = move |also_toggle: bool| {
        submit_issue_comment(ctx, repo.clone(), number, next_state, also_toggle, comment);
    };
    let post_only = post.clone();
    let draft_key = comment.draft_key.get_value();

    view! {
        <div class="composer">
            {render_write_preview_tabs(comment.preview)}
            {move || render_composer_body(
                Some(ctx),
                comment.text,
                comment.preview.get(),
                &draft_key,
                "write a comment (markdown supported)...",
                &md_ctx,
            )}
            {move || comment.err.get().map(|e| view! { <div class="err">{e}</div> })}
            <div class="acts">
                <button
                    type="button"
                    class=if is_open { "bad" } else { "" }
                    disabled=move || comment.busy.get()
                    on:click=move |_| post(true)
                >
                    {move || if comment.text.get().trim().is_empty() {
                        toggle_label.to_owned()
                    } else {
                        format!("comment & {toggle_label}")
                    }}
                </button>
                <button
                    type="button"
                    data-submit="1"
                    disabled=move || comment.busy.get() || comment.text.get().trim().is_empty()
                    on:click=move |_| post_only(false)
                >
                    "comment"
                </button>
            </div>
        </div>
    }
    .into_any()
}

/// Outcome of a combined issue comment + optional state toggle mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentToggleOutcome {
    pub comment_created: bool,
    pub state_updated: bool,
    pub error: Option<String>,
}

/// Executes optional comment creation followed by optional issue state toggle.
///
/// Clears the submitted draft via `clear_draft` immediately after comment creation succeeds —
/// before attempting the state toggle — so retrying after a toggle failure never posts a
/// duplicate comment.
pub async fn execute_comment_and_toggle<FC, FutC, FT, FutT, FClear>(
    has_body: bool,
    also_toggle: bool,
    create_comment: FC,
    toggle_state: FT,
    mut clear_draft: FClear,
) -> CommentToggleOutcome
where
    FC: FnOnce() -> FutC,
    FutC: std::future::Future<Output = Result<(), String>>,
    FT: FnOnce() -> FutT,
    FutT: std::future::Future<Output = Result<(), String>>,
    FClear: FnMut(),
{
    let mut comment_created = false;
    if has_body {
        if let Err(err) = create_comment().await {
            return CommentToggleOutcome {
                comment_created: false,
                state_updated: false,
                error: Some(err),
            };
        }
        comment_created = true;
        clear_draft();
    }
    let mut state_updated = false;
    if also_toggle {
        if let Err(err) = toggle_state().await {
            return CommentToggleOutcome {
                comment_created,
                state_updated: false,
                error: Some(err),
            };
        }
        state_updated = true;
    }
    CommentToggleOutcome {
        comment_created,
        state_updated,
        error: None,
    }
}

fn submit_issue_comment(
    ctx: AppCtx,
    repo: String,
    number: u64,
    next_state: &'static str,
    also_toggle: bool,
    comment: IssueCommentState,
) {
    if comment.busy.get_untracked() {
        return;
    }
    let body = comment.text.get_untracked();
    let has_body = !body.trim().is_empty();
    if !has_body && !also_toggle {
        return;
    }
    let client = ctx.client();
    let dk = comment.draft_key.get_value();
    comment.busy.set(true);
    comment.err.set(None);
    spawn_local(async move {
        let client_comment = client.clone();
        let repo_comment = repo.clone();
        let body_comment = body.clone();
        let patch = UpdateIssueRequest {
            title: None,
            body: None,
            state: Some(next_state.to_owned()),
            labels: None,
        };
        let outcome = execute_comment_and_toggle(
            has_body,
            also_toggle,
            || async move {
                client_comment
                    .create_issue_comment(&repo_comment, number, &body_comment)
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            },
            || async move {
                client
                    .update_issue(&repo, number, &patch)
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            },
            || {
                if ctx.clear_composer_if_unchanged(&dk, comment.text, &body) {
                    let _ = comment.preview.try_set(false);
                }
            },
        )
        .await;
        if let Some(err) = outcome.error {
            let _ = comment.err.try_set(Some(err));
        }
        let _ = comment.busy.try_set(false);
        if outcome.comment_created || outcome.state_updated {
            ctx.bump_tick();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on;
    use crate::state::should_clear_after_submit;
    use std::cell::{Cell, RefCell};

    #[test]
    fn comment_and_close_clears_draft_before_close_so_retry_does_not_duplicate() {
        let mut draft = "closing note".to_owned();
        let posted = Cell::new(0_u32);
        let toggled = Cell::new(0_u32);

        // First attempt: comment succeeds, draft clears immediately, close fails.
        let first = block_on(execute_comment_and_toggle(
            !draft.trim().is_empty(),
            true,
            || {
                posted.set(posted.get() + 1);
                async { Ok(()) }
            },
            || {
                toggled.set(toggled.get() + 1);
                async { Err("close failed".to_owned()) }
            },
            || draft.clear(),
        ));
        assert_eq!(
            first,
            CommentToggleOutcome {
                comment_created: true,
                state_updated: false,
                error: Some("close failed".into()),
            }
        );
        assert!(draft.is_empty(), "draft must clear once comment succeeds");
        assert_eq!(posted.get(), 1);
        assert_eq!(toggled.get(), 1);

        // Retry with now-empty draft: only retries close, does not duplicate comment.
        let second = block_on(execute_comment_and_toggle(
            !draft.trim().is_empty(),
            true,
            || {
                posted.set(posted.get() + 1);
                async { Ok(()) }
            },
            || {
                toggled.set(toggled.get() + 1);
                async { Ok(()) }
            },
            || draft.clear(),
        ));
        assert_eq!(
            second,
            CommentToggleOutcome {
                comment_created: false,
                state_updated: true,
                error: None,
            }
        );
        assert_eq!(posted.get(), 1, "retry must not duplicate the comment");
        assert_eq!(toggled.get(), 2);
    }

    #[test]
    fn comment_creation_failure_preserves_draft_and_skips_close() {
        let mut draft = "keep me".to_owned();
        let toggled = Cell::new(false);

        let res = block_on(execute_comment_and_toggle(
            true,
            true,
            || async { Err("network down".to_owned()) },
            || {
                toggled.set(true);
                async { Ok(()) }
            },
            || draft.clear(),
        ));
        assert_eq!(
            res,
            CommentToggleOutcome {
                comment_created: false,
                state_updated: false,
                error: Some("network down".into()),
            }
        );
        assert_eq!(draft, "keep me");
        assert!(!toggled.get());
    }

    #[test]
    fn comment_submit_preserves_typing_entered_while_request_in_flight() {
        let live_text = RefCell::new("initial comment".to_owned());
        let submitted = live_text.borrow().clone();

        let res = block_on(execute_comment_and_toggle(
            true,
            false,
            || {
                // User continues typing while the POST is in flight.
                *live_text.borrow_mut() = "initial comment + more".to_owned();
                async { Ok(()) }
            },
            || async { Ok(()) },
            || {
                if should_clear_after_submit(&live_text.borrow(), &submitted) {
                    live_text.borrow_mut().clear();
                }
            },
        ));
        assert!(res.comment_created);
        assert_eq!(
            live_text.borrow().as_str(),
            "initial comment + more",
            "newer edits typed while request was in flight must survive completion"
        );
    }

    #[test]
    fn resolve_issue_edit_fields_preserves_deliberately_emptied_drafts_over_server_values() {
        let server_labels = vec!["bug".to_owned(), "ui".to_owned()];

        // No drafts -> server values used.
        let clean = resolve_issue_edit_fields(
            "Server title",
            "Server body",
            &server_labels,
            None,
            None,
            None,
        );
        assert!(!clean.has_draft);
        assert_eq!(clean.title, "Server title");
        assert_eq!(clean.body, "Server body");
        assert_eq!(clean.labels, "bug, ui");

        // User cleared body and labels to "" -> empty strings win over server values.
        let emptied = resolve_issue_edit_fields(
            "Server title",
            "Server body",
            &server_labels,
            None,
            Some(String::new()),
            Some(String::new()),
        );
        assert!(emptied.has_draft);
        assert_eq!(emptied.title, "Server title");
        assert_eq!(emptied.body, "");
        assert_eq!(emptied.labels, "");
    }
}
