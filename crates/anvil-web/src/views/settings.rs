//! Repository Settings view (`/:repo/settings`): branch protection and mirror push.

use crate::components::{Icon, icon};
use anvil_client::{
    MirrorPushRequest, MirrorPushResult, UpdateProtectionRequest, parse_leak_hits,
    parse_settings_list, short_sha,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::state::AppCtx;

#[derive(Clone, Copy)]
struct ProtectionState {
    branches: RwSignal<String>,
    checks: RwSignal<String>,
    reject_coauthor: RwSignal<bool>,
    loaded: RwSignal<bool>,
    busy: RwSignal<bool>,
    msg: RwSignal<Option<Result<String, String>>>,
}

#[derive(Clone, Copy)]
struct MirrorState {
    remote: RwSignal<String>,
    branch: RwSignal<String>,
    busy: RwSignal<bool>,
    result: RwSignal<Option<Result<MirrorPushResult, String>>>,
}

/// Renders `/:repo/settings` (branch protection form + mirror push with always-on `leak_check`).
#[component]
pub fn SettingsView(repo: String) -> impl IntoView {
    let Some(ctx) = use_context::<AppCtx>() else {
        return view! { <div class="empty">"context unavailable"</div> }.into_any();
    };
    let repo_stored = StoredValue::new(repo);
    let prot = ProtectionState {
        branches: RwSignal::new(String::new()),
        checks: RwSignal::new(String::new()),
        reject_coauthor: RwSignal::new(false),
        loaded: RwSignal::new(false),
        busy: RwSignal::new(false),
        msg: RwSignal::new(None),
    };
    let mirror = MirrorState {
        remote: RwSignal::new(String::new()),
        branch: RwSignal::new(String::new()),
        busy: RwSignal::new(false),
        result: RwSignal::new(None),
    };
    let data = LocalResource::new(move || {
        let _tick = ctx.tick.get();
        let can_prot = ctx.caps.get().supports_protection();
        let r = repo_stored.get_value();
        async move { load_settings(ctx, &r, can_prot, prot, mirror).await }
    });

    view! {
        <div class="settings">
            {move || render_protection_section(ctx, repo_stored, data.get(), prot)}
            {render_mirror_form(ctx, repo_stored, mirror)}
        </div>
    }
    .into_any()
}

async fn load_settings(
    ctx: AppCtx,
    repo: &str,
    can_prot: bool,
    prot: ProtectionState,
    mirror: MirrorState,
) -> Result<Option<anvil_client::BranchProtection>, anvil_client::ClientError> {
    let def_branch = ctx.resolve_default_branch(repo).await;
    if mirror.branch.get_untracked().is_empty() {
        mirror.branch.set(def_branch);
    }
    if !can_prot {
        return Ok(None);
    }
    let cfg = ctx.client().get_protection(repo).await?;
    if !prot.loaded.get_untracked() {
        prot.branches.set(cfg.protected_branches.join(", "));
        prot.checks.set(cfg.require_checks.join(", "));
        prot.reject_coauthor.set(cfg.reject_co_authored_by);
        prot.loaded.set(true);
    }
    Ok(Some(cfg))
}

fn spawn_save_protection(ctx: AppCtx, repo: String, prot: ProtectionState) {
    if prot.busy.get_untracked() {
        return;
    }
    let patch = UpdateProtectionRequest {
        protected_branches: Some(parse_settings_list(&prot.branches.get_untracked())),
        require_checks: Some(parse_settings_list(&prot.checks.get_untracked())),
        reject_co_authored_by: Some(prot.reject_coauthor.get_untracked()),
    };
    let client = ctx.client();
    prot.busy.set(true);
    prot.msg.set(None);
    spawn_local(async move {
        match client.update_protection(&repo, &patch).await {
            Ok(updated) => {
                let _ = prot.branches.try_set(updated.protected_branches.join(", "));
                let _ = prot.checks.try_set(updated.require_checks.join(", "));
                let _ = prot.reject_coauthor.try_set(updated.reject_co_authored_by);
                let _ = prot
                    .msg
                    .try_set(Some(Ok("branch protection saved".to_owned())));
                let _ = prot.busy.try_set(false);
                ctx.bump_tick();
            }
            Err(e) => {
                let _ = prot.msg.try_set(Some(Err(e.to_string())));
                let _ = prot.busy.try_set(false);
            }
        }
    });
}

fn render_protection_section(
    ctx: AppCtx,
    repo: StoredValue<String>,
    loaded: Option<Result<Option<anvil_client::BranchProtection>, anvil_client::ClientError>>,
    prot: ProtectionState,
) -> AnyView {
    if !ctx.caps.get().supports_protection() {
        return view! {
            <h3>{icon(Icon::Branch)}"Branch protection"</h3>
            <div class="empty">"branch protection API is not enabled on this server"</div>
        }
        .into_any();
    }
    match loaded {
        None => view! { <div class="empty">"loading settings..."</div> }.into_any(),
        Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
        Some(Ok(_)) => render_protection_form(ctx, repo, prot),
    }
}

fn render_protection_form(
    ctx: AppCtx,
    repo: StoredValue<String>,
    prot: ProtectionState,
) -> AnyView {
    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        spawn_save_protection(ctx, repo.get_value(), prot);
    };
    view! {
        <form on:submit=on_submit>
            <h3>{icon(Icon::Branch)}"Branch protection"</h3>
            <div class="set">
                <span class="m">"protected branches"</span>
                <input
                    class="num wide"
                    type="text"
                    placeholder="main, master"
                    prop:value=move || prot.branches.get()
                    on:input=move |ev| prot.branches.set(event_target_value(&ev))
                />
            </div>
            <div class="set">
                <span class="m">"required checks"</span>
                <input
                    class="num wide"
                    type="text"
                    placeholder="ci, gatekeeper"
                    prop:value=move || prot.checks.get()
                    on:input=move |ev| prot.checks.set(event_target_value(&ev))
                />
            </div>
            <div class="set">
                <span class="m">"reject Co-Authored-By"</span>
                <label>
                    <input
                        type="checkbox"
                        prop:checked=move || prot.reject_coauthor.get()
                        on:change=move |ev| prot.reject_coauthor.set(event_target_checked(&ev))
                    />
                    " enabled"
                </label>
            </div>
            {move || match prot.msg.get() {
                Some(Ok(ok)) => Some(view! { <div class="ok small">{ok}</div> }.into_any()),
                Some(Err(e)) => Some(view! { <div class="err">{e}</div> }.into_any()),
                None => None,
            }}
            <div class="acts">
                <button type="submit" data-submit="1" disabled=move || prot.busy.get()>
                    {move || if prot.busy.get() { "saving..." } else { "save protection" }}
                </button>
            </div>
        </form>
    }
    .into_any()
}

fn spawn_mirror_push(ctx: AppCtx, repo: String, mirror: MirrorState) {
    if mirror.busy.get_untracked() {
        return;
    }
    let raw_remote = mirror.remote.get_untracked();
    let branch = mirror.branch.get_untracked().trim().to_owned();
    if branch.is_empty() {
        return;
    }
    let remote_url = match anvil_client::validate_git_remote_url(&raw_remote) {
        Ok(valid) => valid,
        Err(msg) => {
            mirror.result.set(Some(Err(msg.to_owned())));
            return;
        }
    };
    let client = ctx.client();
    mirror.busy.set(true);
    mirror.result.set(None);
    spawn_local(async move {
        // AnvilClient::mirror_push unconditionally enforces `leak_check: true`.
        let req = MirrorPushRequest { remote_url, branch };
        match client.mirror_push(&repo, &req).await {
            Ok(res) => {
                let _ = mirror.result.try_set(Some(Ok(res)));
                let _ = mirror.busy.try_set(false);
                ctx.bump_tick();
            }
            Err(e) => {
                let _ = mirror.result.try_set(Some(Err(e.to_string())));
                let _ = mirror.busy.try_set(false);
            }
        }
    });
}

fn render_mirror_form(ctx: AppCtx, repo: StoredValue<String>, mirror: MirrorState) -> AnyView {
    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        spawn_mirror_push(ctx, repo.get_value(), mirror);
    };
    let disabled = move || {
        mirror.busy.get()
            || mirror.remote.get().trim().is_empty()
            || mirror.branch.get().trim().is_empty()
    };
    view! {
        <form on:submit=on_submit>
            <h3>{icon(Icon::Refresh)}"Mirror push"</h3>
            <div class="m small">"secret leak scan (leak_check) is always enabled"</div>
            <div class="set">
                <span class="m">"remote url"</span>
                <input
                    class="num wide"
                    type="text"
                    autocomplete="off"
                    autocapitalize="off"
                    spellcheck="false"
                    placeholder="git@host:owner/repo.git"
                    prop:value=move || mirror.remote.get()
                    on:input=move |ev| mirror.remote.set(event_target_value(&ev))
                />
            </div>
            <div class="set">
                <span class="m">"branch"</span>
                <input
                    class="num wide"
                    type="text"
                    placeholder="main"
                    prop:value=move || mirror.branch.get()
                    on:input=move |ev| mirror.branch.set(event_target_value(&ev))
                />
            </div>
            {move || mirror.result.get().map(|res| render_mirror_result(res, mirror))}
            <div class="acts">
                <button type="submit" class="warn" disabled=disabled>
                    {move || if mirror.busy.get() { "pushing..." } else { "mirror push" }}
                </button>
            </div>
        </form>
    }
    .into_any()
}

fn render_mirror_result(res: Result<MirrorPushResult, String>, mirror: MirrorState) -> AnyView {
    match res {
        Ok(ok) => {
            let lead = format!("pushed {} (", mirror.branch.get_untracked());
            let tail = format!(") → {}", mirror.remote.get_untracked());
            let sha = short_sha(&ok.sha);
            view! {
                <div class="card"><div class="ok">{lead}<span class="sha">{sha}</span>{tail}</div></div>
            }
            .into_any()
        }
        Err(err) => {
            let hits = parse_leak_hits(&err).unwrap_or_default();
            view! {
                <div class="card warn">
                    <div class="err">{err}</div>
                    {(!hits.is_empty()).then(|| view! {
                        <div class="small">
                            <b>"secret scan hits:"</b>
                            {hits.into_iter().map(|h| view! { <div class="ev">{h}</div> }).collect_view()}
                        </div>
                    })}
                </div>
            }
            .into_any()
        }
    }
}
