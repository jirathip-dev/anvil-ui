use crate::components::{Icon, icon};
use anvil_client::{
    CheckClass, CheckRun, ClientError, CommitSummary, DiffMode, HELP_ENTRIES, MergeConfirmation,
    PrTab, PromotionStep, Route, SchemeChoice, classify_check_state, is_protected_base, plural,
    promotion_pair, sort_checks,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::state::{ActiveSheet, AppCtx};
use crate::views::search::SearchModal;

struct MergeSheetArgs {
    repo: String,
    pr_number: u64,
    base_branch: String,
    head_branch: String,
    head_sha: String,
    pr_title: String,
    checks_note: String,
    checks_warn: bool,
}

struct PromoteSheetArgs {
    repo: String,
    base_branch: String,
    head_branch: String,
    head_sha: String,
    ahead_by: u64,
    open_pr_number: Option<u64>,
    commits: Vec<CommitSummary>,
}

/// Summary of head-commit checks rendered in the promotion confirmation sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadChecksSummary {
    Unavailable(String),
    Empty,
    Runs {
        non_ok: Vec<(bool, String, String)>,
        ok_count: u64,
    },
}

/// Returns `true` when `typed` authorizes merging into `base_branch`.  Protected branches (`main`, `master`) require an exact verbatim match — leading or trailing whitespace is rejected rather than trimmed.
#[must_use]
pub fn confirmation_matches(base_branch: &str, typed: &str) -> bool {
    !is_protected_base(base_branch) || typed == base_branch
}

/// Builds a [`MergeConfirmation`] passing `typed` verbatim to the shared client validator.
pub fn build_merge_confirmation(
    base_branch: &str,
    typed: &str,
    actor: Option<String>,
) -> Result<MergeConfirmation, ClientError> {
    let input = if is_protected_base(base_branch) {
        typed
    } else {
        ""
    };
    MergeConfirmation::build(base_branch, input, actor)
}

/// Formats the promotion commit count using `cmp.ahead_by` (never `commits.len()`).
#[must_use]
pub fn promote_commit_count_text(ahead_by: u64) -> String {
    plural(ahead_by, "commit")
}

/// Summarizes head-commit checks for the promotion confirmation sheet while preserving request errors as an explicit unavailable state.
#[must_use]
pub fn summarize_head_checks(checks: &Result<Vec<CheckRun>, ClientError>) -> HeadChecksSummary {
    let runs = match checks {
        Err(err) => return HeadChecksSummary::Unavailable(err.to_string()),
        Ok(runs) if runs.is_empty() => return HeadChecksSummary::Empty,
        Ok(runs) => runs,
    };
    let sorted = sort_checks(runs);
    let mut non_ok = Vec::new();
    let mut ok_count = 0_u64;
    for run in sorted {
        match classify_check_state(&run.state) {
            CheckClass::Ok => ok_count += 1,
            CheckClass::Bad => non_ok.push((true, run.name, run.state)),
            CheckClass::Warn | CheckClass::Other => non_ok.push((false, run.name, run.state)),
        }
    }
    HeadChecksSummary::Runs { non_ok, ok_count }
}

#[derive(Clone, Copy)]
struct ConfirmSignals {
    typed: RwSignal<String>,
    busy: RwSignal<bool>,
    err: RwSignal<Option<String>>,
    protected: bool,
    base: StoredValue<String>,
}

impl ConfirmSignals {
    fn new(ctx: AppCtx, base_branch: &str) -> Self {
        let sig = Self {
            typed: RwSignal::new(String::new()),
            busy: RwSignal::new(false),
            err: RwSignal::new(None),
            protected: is_protected_base(base_branch),
            base: StoredValue::new(base_branch.to_owned()),
        };
        ctx.guard_sheet(move || {
            !sig.busy.get_untracked()
                && (sig.typed.get_untracked().is_empty()
                    || crate::browser::confirm_exit("Discard the typed confirmation?"))
        });
        sig
    }

    fn can_submit(self) -> bool {
        if self.busy.get() {
            return false;
        }
        confirmation_matches(&self.base.get_value(), &self.typed.get())
    }

    fn build_confirmation(self, ctx: AppCtx) -> Option<MergeConfirmation> {
        let base = self.base.get_value();
        let confirm_text = self.typed.get_untracked();
        match build_merge_confirmation(&base, &confirm_text, Some(ctx.prefs.get_untracked().actor))
        {
            Ok(c) => Some(c),
            Err(e) => {
                self.err.set(Some(e.to_string()));
                None
            }
        }
    }
}

/// Renders the active modal sheet + backdrop scrim when `ctx.sheet` is `Some(_)`.
#[component]
pub fn SheetHost() -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div></div> }.into_any();
    };
    view! {
        {move || {
            let active = ctx.sheet.get()?;
            let sheet_cls = if matches!(active, ActiveSheet::Search) { "sheet find" } else { "sheet" };
            ctx.sheet_guard.set_value(None);
            if !matches!(active, ActiveSheet::Search) {
                crate::browser::schedule_next_frame(|| { let _ = crate::browser::focus_selector(".sheet"); });
            }
            let body = render_active_sheet(ctx, active);
            Some(view! {
                <div class="scrim" on:click=move |_| ctx.dismiss_sheet()></div>
                <div class=sheet_cls tabindex="-1" role="dialog" aria-modal="true">{body}</div>
            })
        }}
    }
    .into_any()
}

fn render_active_sheet(ctx: AppCtx, active: ActiveSheet) -> AnyView {
    match active {
        ActiveSheet::NewPull { repo } => super::pr_new::new_pull(ctx, repo),
        ActiveSheet::Help => render_help_sheet(ctx),
        ActiveSheet::Settings => render_prefs_sheet(ctx),
        ActiveSheet::Search => view! { <SearchModal /> }.into_any(),
        ActiveSheet::Merge {
            repo,
            pr_number,
            base_branch,
            head_branch,
            head_sha,
            pr_title,
            checks_note,
            checks_warn,
        } => render_merge_sheet(
            ctx,
            MergeSheetArgs {
                repo,
                pr_number,
                base_branch,
                head_branch,
                head_sha,
                pr_title,
                checks_note,
                checks_warn,
            },
        ),
        ActiveSheet::Promote {
            repo,
            base_branch,
            head_branch,
            head_sha,
            ahead_by,
            open_pr_number,
            commits,
        } => render_promote_sheet(
            ctx,
            PromoteSheetArgs {
                repo,
                base_branch,
                head_branch,
                head_sha,
                ahead_by,
                open_pr_number,
                commits,
            },
        ),
    }
}

fn render_help_sheet(ctx: AppCtx) -> AnyView {
    view! {
        <h3>{icon(Icon::Help)}"Keyboard shortcuts"</h3>
        <table class="keys">
            <tbody>
                {HELP_ENTRIES
                    .into_iter()
                    .map(|(k, desc)| view! { <tr><td><kbd>{k}</kbd></td><td class="m">{desc}</td></tr> })
                    .collect_view()}
            </tbody>
        </table>
        <div class="acts">
            <button type="button" on:click=move |_| ctx.dismiss_sheet() aria-label="Close" title="Close" class="tool">{icon(Icon::Close)}</button>
        </div>
    }
    .into_any()
}

fn render_prefs_sheet(ctx: AppCtx) -> AnyView {
    let initial = ctx.prefs.get_untracked();
    let actor_input = RwSignal::new(initial.actor);
    let actor_invalid = RwSignal::new(false);
    let collapse_input = RwSignal::new(initial.collapse_lines.to_string());
    let idle_input = RwSignal::new(initial.idle_pause_mins.to_string());
    ctx.guard_sheet(move || {
        let saved = ctx.prefs.get_untracked();
        (actor_input.get_untracked().trim() == saved.actor
            && collapse_input.get_untracked() == saved.collapse_lines.to_string()
            && idle_input.get_untracked() == saved.idle_pause_mins.to_string())
            || crate::browser::confirm_exit("Discard unsaved preference values?")
    });
    view! {
        <h3>{icon(Icon::Preferences)}"Preferences"</h3>
        <div class="set">
            <span class="m">"actor"</span>
            <input
                class="num wide"
                type="text"
                placeholder="ui"
                autocapitalize="off"
                spellcheck="false"
                prop:value=move || actor_input.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    actor_input.set(v.clone());
                    if let Some(valid) = anvil_client::validate_actor(&v) {
                        actor_invalid.set(false);
                        ctx.update_prefs(|p| p.actor = valid);
                    } else {
                        actor_invalid.set(!v.trim().is_empty());
                    }
                }
            />
        </div>
        {move || actor_invalid.get().then(|| view! {
            <div class="err small">"actor must be 1–64 chars (letters, digits, _, ., @, /, -, space)"</div>
        })}
        {render_prefs_scheme_and_diff(ctx)}
        {render_prefs_number_rows(ctx, collapse_input, idle_input)}
        <div class="acts">
            <button type="button" on:click=move |_| ctx.dismiss_sheet() aria-label="Close" title="Close" class="tool">{icon(Icon::Close)}</button>
        </div>
    }
    .into_any()
}

fn render_prefs_number_rows(
    ctx: AppCtx,
    collapse_input: RwSignal<String>,
    idle_input: RwSignal<String>,
) -> AnyView {
    view! {
        <div class="set">
            <span class="m">"auto-collapse lines"</span>
            <input
                class="num"
                type="number"
                min="20"
                max="100000"
                prop:value=move || collapse_input.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    collapse_input.set(v.clone());
                    if let Ok(n) = v.trim().parse::<u64>() {
                        ctx.update_prefs(|p| p.collapse_lines = n);
                    }
                }
            />
        </div>
        <div class="set">
            <span class="m">"pause live after hidden"</span>
            <input
                class="num"
                type="number"
                min="0"
                max="1440"
                prop:value=move || idle_input.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    idle_input.set(v.clone());
                    if let Ok(n) = v.trim().parse::<u64>() {
                        ctx.update_prefs(|p| p.idle_pause_mins = n);
                    }
                }
            />
            <span class="m">"min (0 never)"</span>
        </div>
    }
    .into_any()
}

fn render_prefs_scheme_and_diff(ctx: AppCtx) -> AnyView {
    view! {
        <div class="set">
            <span class="m">"color scheme"</span>
            {SchemeChoice::ALL
                .into_iter()
                .map(|choice| view! {
                    <button
                        type="button"
                        class:on=move || ctx.prefs.get().scheme == choice
                        on:click=move |_| ctx.update_prefs(|p| p.scheme = choice)
                    >
                        {choice.display_name()}
                    </button>
                })
                .collect_view()}
        </div>
        <div class="set">
            <span class="m">"diff view"</span>
            <button
                type="button"
                class:on=move || ctx.prefs.get().diff == DiffMode::Unified
                on:click=move |_| ctx.update_prefs(|p| p.diff = DiffMode::Unified)
            >
                "unified"
            </button>
            <button
                type="button"
                class:on=move || ctx.prefs.get().diff == DiffMode::Split
                on:click=move |_| ctx.update_prefs(|p| p.diff = DiffMode::Split)
            >
                "split"
            </button>
        </div>
    }
    .into_any()
}

fn render_protected_confirm_box(sig: ConfirmSignals, action: &str) -> Option<AnyView> {
    sig.protected.then(|| {
        let base = sig.base.get_value();
        let prompt = format!("`{base}` is protected. Type `{base}` to confirm {action}:");
        view! {
            <div class="card warn">
                <div class="small">{prompt}</div>
                <input
                    class="filter"
                    type="text"
                    autofocus=true
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    placeholder=base
                    prop:value=move || sig.typed.get()
                    on:input=move |ev| sig.typed.set(event_target_value(&ev))
                />
            </div>
        }
        .into_any()
    })
}

fn render_confirm_actions(
    ctx: AppCtx,
    sig: ConfirmSignals,
    idle_label: &'static str,
    busy_label: &'static str,
) -> AnyView {
    view! {
        {move || sig.err.get().map(|e| view! { <div class="err">{e}</div> })}
        <div class="acts">
            <button type="button" disabled=move || sig.busy.get() on:click=move |_| ctx.dismiss_sheet()>"cancel"</button>
            <button
                type="submit"
                data-submit="1"
                class=if sig.protected { "warn" } else { "" }
                disabled=move || !sig.can_submit()
            >
                {move || if sig.busy.get() { busy_label } else { idle_label }}
            </button>
        </div>
    }
    .into_any()
}

fn render_merge_sheet(ctx: AppCtx, args: MergeSheetArgs) -> AnyView {
    let sig = ConfirmSignals::new(ctx, &args.base_branch);
    let head_moved = RwSignal::new(false);
    let pinned = StoredValue::new((args.repo, args.head_sha));
    let pr_number = args.pr_number;
    let do_merge = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if sig.busy.get_untracked() {
            return;
        }
        let Some(confirmation) = sig.build_confirmation(ctx) else {
            return;
        };
        let client = ctx.client();
        let (repo, head_sha) = pinned.get_value();
        sig.busy.set(true);
        sig.err.set(None);
        spawn_local(async move {
            let merged = client
                .merge_pr(&repo, pr_number, &head_sha, &confirmation)
                .await;
            match merged {
                Ok(_) => {
                    ctx.sheet.set(None);
                    ctx.bump_tick();
                }
                Err(e) => {
                    if e == ClientError::HeadChanged {
                        let _ = sig.typed.try_set(String::new());
                        let _ = head_moved.try_set(true);
                    }
                    let _ = sig.err.try_set(Some(e.to_string()));
                    let _ = sig.busy.try_set(false);
                }
            }
        });
    };
    let heading = format!("merge PR #{pr_number}");
    let summary = format!(
        "{} → {} · {}",
        args.head_branch, args.base_branch, args.pr_title
    );
    view! {
        <form on:submit=do_merge>
            <h3>{icon(Icon::Merge)}{heading}</h3>
            <div class="m small">{summary}</div>
            <div class=if args.checks_warn { "wa small" } else { "m small" } role="status">{args.checks_note}</div>
            {move || if head_moved.get() {
                render_head_moved(ctx, sig)
            } else {
                view! {
                    {render_protected_confirm_box(sig, "merge")}
                    {render_confirm_actions(ctx, sig, "confirm merge", "merging...")}
                }
                .into_any()
            }}
        </form>
    }
    .into_any()
}

fn render_head_moved(ctx: AppCtx, sig: ConfirmSignals) -> AnyView {
    let load = move |_| {
        ctx.sheet.set(None);
        ctx.bump_tick();
    };
    view! {
        <div class="err" role="alert">{move || sig.err.get()}</div>
        <div class="acts">
            <button type="button" on:click=move |_| ctx.dismiss_sheet()>"cancel"</button>
            <button type="button" on:click=load>"load new commits"</button>
        </div>
    }
    .into_any()
}

fn render_head_checks_view(summary: HeadChecksSummary) -> AnyView {
    match summary {
        HeadChecksSummary::Unavailable(err) => {
            view! { <div class="err" role="alert">{format!("checks unavailable: {err}")}</div> }
                .into_any()
        }
        HeadChecksSummary::Empty => {
            view! { <div class="meta"><span class="m">"no checks"</span></div> }.into_any()
        }
        HeadChecksSummary::Runs { non_ok, ok_count } => view! {
            <div class="meta">
                {non_ok
                    .into_iter()
                    .map(|(is_bad, name, state)| {
                        let cls = if is_bad { "ba" } else { "wa" };
                        let mark = if is_bad { "✕" } else { "○" };
                        view! { <span class=cls>{format!("{mark} {name} · {state}")}</span> }
                    })
                    .collect_view()}
                {(ok_count > 0).then(|| view! {
                    <span class="ok">{format!("✓ {} passed", plural(ok_count, "check"))}</span>
                })}
            </div>
        }
        .into_any(),
    }
}

fn render_promote_unavailable(ctx: AppCtx, head: &str, base: &str) -> AnyView {
    let msg =
        format!("promotion is only supported for staging → main/master (got {head} → {base})");
    view! {
        <h3>"promotion unavailable"</h3>
        <div class="err" role="alert">{msg}</div>
        <div class="acts">
            <button type="button" on:click=move |_| ctx.dismiss_sheet() aria-label="Close" title="Close" class="tool">{icon(Icon::Close)}</button>
        </div>
    }
    .into_any()
}

fn render_promote_pr_detail(repo: String, open_pr_number: Option<u64>) -> AnyView {
    match open_pr_number {
        Some(n) => {
            let href = Route::PrDetail {
                repo,
                number: n,
                tab: PrTab::Conversation,
                target_comment: None,
            }
            .to_href();
            view! { <span>" · merges open "<a href=href>{format!("#{n}")}</a></span> }.into_any()
        }
        None => view! { <span>" · opens a promotion PR, then merges it"</span> }.into_any(),
    }
}

fn render_promote_sheet(ctx: AppCtx, args: PromoteSheetArgs) -> AnyView {
    let Some(pair) = promotion_pair(&args.base_branch, &args.head_branch) else {
        return render_promote_unavailable(ctx, &args.head_branch, &args.base_branch);
    };
    let sig = ConfirmSignals::new(ctx, &pair.to);
    let step_msg = RwSignal::new(Option::<String>::None);
    let repo_stored = StoredValue::new(args.repo.clone());
    let head_stored = StoredValue::new(pair.from.clone());
    let head_sha_stored = StoredValue::new(args.head_sha);
    let commits_stored = StoredValue::new(args.commits);

    let head_checks = LocalResource::new(move || {
        let client = ctx.client();
        let (r, sha) = (repo_stored.get_value(), head_sha_stored.get_value());
        async move {
            if sha.is_empty() {
                Ok(Vec::new())
            } else {
                client.list_checks(&r, &sha).await
            }
        }
    });

    let do_promote = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        spawn_promote(ctx, repo_stored, head_stored, commits_stored, sig, step_msg);
    };
    let heading = format!("promote {} → {}", pair.from, pair.to);
    let count_text = promote_commit_count_text(args.ahead_by);
    let pr_detail = render_promote_pr_detail(args.repo, args.open_pr_number);
    view! {
        <form on:submit=do_promote>
            <h3>{icon(Icon::Merge)}{heading}</h3>
            {move || match head_checks.get() {
                None => view! { <div class="meta"><span class="m">"loading checks..."</span></div> }.into_any(),
                Some(res) => render_head_checks_view(summarize_head_checks(&res)),
            }}
            <div class="m small">{count_text}{pr_detail}</div>
            {render_protected_confirm_box(sig, "promotion")}
            {move || step_msg.get().map(|m| view! { <div class="ev">{m}</div> })}
            {render_confirm_actions(ctx, sig, "confirm promote", "promoting...")}
        </form>
    }
    .into_any()
}

fn spawn_promote(
    ctx: AppCtx,
    repo_stored: StoredValue<String>,
    head_stored: StoredValue<String>,
    commits_stored: StoredValue<Vec<CommitSummary>>,
    sig: ConfirmSignals,
    step_msg: RwSignal<Option<String>>,
) {
    if sig.busy.get_untracked() {
        return;
    }
    let base = sig.base.get_value();
    let head = head_stored.get_value();
    let Some(pair) = promotion_pair(&base, &head) else {
        sig.err.set(Some(format!(
            "promotion is only supported for staging → main/master (got {head} → {base})"
        )));
        return;
    };
    let Some(confirmation) = sig.build_confirmation(ctx) else {
        return;
    };
    let client = ctx.client();
    let r = repo_stored.get_value();
    let cs = commits_stored.get_value();
    sig.busy.set(true);
    sig.err.set(None);
    spawn_local(async move {
        let res = client
            .promote(&r, &confirmation, &cs, &pair, |step| {
                let msg = match step {
                    PromotionStep::Find => "checking for open promotion PR...".to_owned(),
                    PromotionStep::Open => "opening promotion PR...".to_owned(),
                    PromotionStep::Merge { pr_number } => format!("merging PR #{pr_number}..."),
                    PromotionStep::Done { pr_number, .. } => format!("merged PR #{pr_number}"),
                };
                let _ = step_msg.try_set(Some(msg));
            })
            .await;
        match res {
            Ok(merged) => {
                ctx.sheet.set(None);
                ctx.bump_tick();
                ctx.navigate_route(&Route::PrDetail {
                    repo: r,
                    number: merged.number,
                    tab: PrTab::Conversation,
                    target_comment: None,
                });
            }
            Err(e) => {
                let _ = sig.err.try_set(Some(e.to_string()));
                let _ = sig.busy.try_set(false);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_check(name: &str, state: &str) -> CheckRun {
        CheckRun {
            repo: "anvil-ui".into(),
            sha: "abc1234".into(),
            name: name.into(),
            state: state.into(),
            summary: String::new(),
            updated_at: 0,
        }
    }

    #[test]
    fn protected_confirmation_rejects_leading_and_trailing_whitespace() {
        for base in ["main", "master"] {
            assert!(confirmation_matches(base, base));
            assert!(build_merge_confirmation(base, base, Some("ui".into())).is_ok());

            for invalid in [
                format!(" {base}"),
                format!("{base} "),
                format!(" {base} "),
                format!("\t{base}"),
                base.to_ascii_uppercase(),
                String::new(),
            ] {
                assert!(
                    !confirmation_matches(base, &invalid),
                    "expected `{invalid:?}` to be rejected for `{base}`"
                );
                assert!(
                    build_merge_confirmation(base, &invalid, Some("ui".into())).is_err(),
                    "expected MergeConfirmation::build to reject `{invalid:?}` for `{base}`"
                );
            }
        }

        assert!(confirmation_matches("staging", ""));
        let conf = build_merge_confirmation("staging", "", Some("ui".into())).ok();
        assert_eq!(
            conf.as_ref().map(MergeConfirmation::allow_main),
            Some(false)
        );
    }

    #[test]
    fn promote_commit_count_uses_ahead_by_not_truncated_commit_list() {
        assert_eq!(promote_commit_count_text(1), "1 commit");
        assert_eq!(promote_commit_count_text(150), "150 commits");
    }

    #[test]
    fn head_checks_summary_preserves_errors_and_classifies_runs() {
        let err: Result<Vec<CheckRun>, ClientError> = Err(ClientError::Http {
            status: 503,
            message: "checks backend unavailable".into(),
        });
        assert!(matches!(
            summarize_head_checks(&err),
            HeadChecksSummary::Unavailable(msg) if msg.contains("503")
        ));

        assert_eq!(
            summarize_head_checks(&Ok(Vec::new())),
            HeadChecksSummary::Empty
        );

        let runs = vec![
            sample_check("lint", "success"),
            sample_check("build", "failure"),
            sample_check("deploy", "pending"),
            sample_check("unit", "pass"),
        ];
        assert_eq!(
            summarize_head_checks(&Ok(runs)),
            HeadChecksSummary::Runs {
                non_ok: vec![
                    (true, "build".into(), "failure".into()),
                    (false, "deploy".into(), "pending".into())
                ],
                ok_count: 2,
            }
        );
    }
}
