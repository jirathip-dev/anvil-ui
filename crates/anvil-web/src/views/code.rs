use crate::components::{Icon, icon};
use std::collections::BTreeSet;

use anvil_client::{
    Branch, MdContext, MdSource, Route, TreeEntry, format_count, format_size, plural,
};
use leptos::prelude::*;

use crate::components::{Crumbs, MarkdownView, RefPicker};
use crate::state::AppCtx;

/// Sorts tree entries directories-first, then alphabetically by name.
#[must_use]
pub fn sort_tree_entries(mut entries: Vec<TreeEntry>) -> Vec<TreeEntry> {
    entries.sort_by(|a, b| {
        let rank = |k: &str| match k {
            "tree" => 0_u8,
            "commit" => 1_u8,
            _ => 2_u8,
        };
        rank(&a.kind)
            .cmp(&rank(&b.kind))
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
            .then_with(|| a.name.cmp(&b.name))
    });
    entries
}

fn is_markdown_path(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("md")
            || ext.eq_ignore_ascii_case("markdown")
            || ext.eq_ignore_ascii_case("mdown")
    })
}

fn require_browse_ctx() -> Result<AppCtx, AnyView> {
    let Some(ctx) = use_context::<AppCtx>() else {
        return Err(view! { <div class="empty">"context unavailable"</div> }.into_any());
    };
    if !ctx.caps.get_untracked().supports_browse() {
        return Err(
            view! { <div class="empty">"code browsing is not enabled on this server"</div> }
                .into_any(),
        );
    }
    Ok(ctx)
}

/// Renders `/:repo/tree[/*rest]` with ref picker, breadcrumbs, sorted entries, and README.
#[component]
pub fn TreeView(repo: String, rest: Option<String>) -> impl IntoView {
    let ctx = match require_browse_ctx() {
        Ok(c) => c,
        Err(v) => return v,
    };

    let repo_stored = StoredValue::new(repo);
    let rest_stored = StoredValue::new(rest);
    let reload = RwSignal::new(0);
    let followed = ctx.follow_default(reload, repo_stored.get_value());
    let data = ctx.code_resource(
        reload,
        move || {
            let client = ctx.client();
            let r = repo_stored.get_value();
            let rest_val = rest_stored.get_value();
            async move {
                let target = resolve_ref_or_default(ctx, &r, rest_val, followed).await;
                client.get_tree(&r, &target).await
            }
        },
        move |tree| {
            let (client, r) = (ctx.client(), repo_stored.get_value());
            async move { client.has_moved(&r, &tree.git_ref, &tree.commit).await }
        },
    );
    let branches = ctx.ref_choices(repo_stored.get_value());

    Effect::new(move |_| {
        if data.get().is_some() {
            ctx.notify_anchor_ready();
        }
    });

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading tree..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(tree)) => render_tree_body(ctx, &repo_stored.get_value(), tree, branches),
        }}
    }
    .into_any()
}

pub(crate) async fn resolve_ref_or_default(
    ctx: AppCtx,
    repo: &str,
    preferred: Option<String>,
    followed: StoredValue<Option<String>>,
) -> String {
    if let Some(tail) = preferred.filter(|s| !s.is_empty()) {
        return tail;
    }
    let branch = match ctx.known_default(repo) {
        Some(branch) => branch,
        None => ctx.resolve_default_branch(repo).await,
    };
    followed.try_set_value(Some(branch.clone()));
    branch
}

fn render_tree_body(
    ctx: AppCtx,
    repo: &str,
    tree: anvil_client::Tree,
    branches: Signal<Vec<Branch>>,
) -> AnyView {
    let current_ref = tree.git_ref;
    let commit = tree.commit;
    let current_path = tree.path;
    let (r_pick, p_pick) = (repo.to_owned(), current_path.clone());
    let on_pick = Callback::new(move |next_ref: String| {
        ctx.navigate_route(&Route::tree(&r_pick, &next_ref, &p_pick));
    });
    let commits_href = Route::Commits {
        repo: repo.to_owned(),
        git_ref: Some(current_ref.clone()),
        skip: 0,
    }
    .to_href();
    let parent_href = (!current_path.is_empty()).then(|| {
        let parent = current_path.rsplit_once('/').map_or("", |(dir, _)| dir);
        Route::tree(repo, &current_ref, parent).to_href()
    });
    let entries = sort_tree_entries(tree.entries);
    let readme_view = render_tree_readme(ctx, repo, (&current_ref, &commit), &entries, tree.readme);

    view! {
        <div class="bar">
            <RefPicker branches=branches current=current_ref.clone() on_pick=on_pick />
            <span class="grow"></span>
            <a class="btn" href=commits_href>"commits"</a>
        </div>
        <Crumbs repo=repo.to_owned() git_ref=current_ref.clone() path=current_path />
        <div class="soft">
            {parent_href.map(|href| view! {
                <a class="row" href=href><span class="main"><span class="rt">{icon(Icon::Back)}"Parent directory"</span></span></a>
            })}
            {if entries.is_empty() {
                view! { <div class="empty">"empty directory"</div> }.into_any()
            } else {
                entries.into_iter().map(|e| render_tree_entry(repo, &current_ref, e)).collect_view().into_any()
            }}
        </div>
        {readme_view}
    }
    .into_any()
}

fn render_tree_readme(
    ctx: AppCtx,
    repo: &str,
    (current_ref, commit): (&str, &str),
    entries: &[TreeEntry],
    readme: Option<anvil_client::Readme>,
) -> Option<AnyView> {
    let rd = readme?;
    let known_dirs: BTreeSet<String> = entries
        .iter()
        .filter(|e| e.kind == "tree")
        .map(|e| e.path.clone())
        .collect();
    let base_dir = rd.path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mc = MdContext {
        source: MdSource::File,
        ..ctx.md_ctx(Some(repo), Some(current_ref), base_dir, known_dirs)
    }
    .at_commit(commit);
    let blob_href = Route::blob(repo, current_ref, &rd.path, None).to_href();
    Some(
        view! {
            <section class="readme card">
                <div class="meta"><a href=blob_href><b>{rd.name}</b></a></div>
                <MarkdownView text=rd.content ctx=mc />
            </section>
        }
        .into_any(),
    )
}

fn render_tree_entry(repo: &str, current_ref: &str, entry: TreeEntry) -> AnyView {
    let is_dir = entry.kind == "tree";
    let display = if is_dir {
        format!("{}/", entry.name)
    } else {
        entry.name
    };
    if entry.kind == "commit" {
        return view! {
            <div class="row">
                <span class="main">
                    <span class="rt">{icon(Icon::Commit)}{display}</span>
                    <span class="rs">"submodule"</span>
                </span>
                <span class="rv sha">{anvil_client::short_sha(&entry.sha)}</span>
            </div>
        }
        .into_any();
    }
    let href = if is_dir {
        Route::tree(repo, current_ref, &entry.path).to_href()
    } else {
        Route::blob(repo, current_ref, &entry.path, None).to_href()
    };
    let size_str = entry.size.map(format_size);
    view! {
        <a class="row" href=href>
            <span class="main">
                <span class="rt">
                    <span class=if is_dir {"ref"} else {"m"}>{icon(if is_dir{Icon::Folder}else{Icon::File})}</span>
                    {if is_dir {
                        view! { <b>{display}</b> }.into_any()
                    } else {
                        view! { <span>{display}</span> }.into_any()
                    }}
                </span>
            </span>
            {size_str.map(|s| view! { <span class="rv">{s}</span> })}
        </a>
    }
    .into_any()
}

/// Renders `/:repo/blob/*rest` with line anchors, `#L{n}` highlight, and Markdown source/rendered toggle.
#[component]
pub fn BlobView(repo: String, rest: String, line: Option<u64>) -> impl IntoView {
    let ctx = match require_browse_ctx() {
        Ok(c) => c,
        Err(v) => return v,
    };

    let repo_stored = StoredValue::new(repo);
    let rest_stored = StoredValue::new(rest);
    let raw_mode = RwSignal::new(line.is_some());

    let reload = RwSignal::new(0);
    let data = ctx.code_resource(
        reload,
        move || {
            let client = ctx.client();
            let r = repo_stored.get_value();
            let tail = rest_stored.get_value();
            async move { client.get_blob(&r, &tail).await }
        },
        move |blob| {
            let (client, r) = (ctx.client(), repo_stored.get_value());
            async move { client.has_moved(&r, &blob.git_ref, &blob.commit).await }
        },
    );
    let branches = ctx.ref_choices(repo_stored.get_value());

    Effect::new(move |_| {
        let _raw = raw_mode.get();
        if data.get().is_some() {
            ctx.notify_anchor_ready();
        }
    });

    view! {
        {move || match data.get() {
            None => view! { <div class="empty">"loading file..."</div> }.into_any(),
            Some(Err(err)) => view! { <div class="err">{err.to_string()}</div> }.into_any(),
            Some(Ok(blob)) => {
                render_blob_body(ctx, &repo_stored.get_value(), blob, branches, line, raw_mode)
            }
        }}
    }
    .into_any()
}

fn render_blob_body(
    ctx: AppCtx,
    repo: &str,
    blob: anvil_client::Blob,
    branches: Signal<Vec<Branch>>,
    line: Option<u64>,
    raw_mode: RwSignal<bool>,
) -> AnyView {
    let current_ref = blob.git_ref;
    let commit = blob.commit;
    let path = blob.path;
    let is_md = is_markdown_path(&path);
    let (r_p, p_p) = (repo.to_owned(), path.clone());
    let on_pick = Callback::new(move |next_ref: String| {
        ctx.navigate_route(&Route::blob(&r_p, &next_ref, &p_p, None));
    });
    let size_text = format_size(blob.size);
    let lines_text = blob.lines.map(|n| plural(n, "line")).or_else(|| {
        blob.content.as_ref().map(|c| {
            format!(
                "{} lines",
                format_count(u64::try_from(c.lines().count()).unwrap_or(0))
            )
        })
    });
    let body_view = if blob.binary {
        view! { <div class="empty">"binary file cannot be displayed"</div> }.into_any()
    } else if blob.too_large {
        view! { <div class="empty">"file is too large to display inline"</div> }.into_any()
    } else if let Some(text) = blob.content {
        render_blob_content(
            ctx,
            repo,
            (&current_ref, &commit),
            &path,
            text,
            is_md,
            line,
            raw_mode,
        )
    } else {
        view! { <div class="empty">"empty file"</div> }.into_any()
    };

    view! {
        <div class="bar">
            <RefPicker branches=branches current=current_ref.clone() on_pick=on_pick />
            <span class="m small">{size_text}</span>
            {lines_text.map(|l| view! { <span class="m small">{format!("· {l}")}</span> })}
            <span class="grow"></span>
            {is_md.then(|| view! {
                <button type="button" on:click=move |_| raw_mode.update(|v| *v = !*v)>
                    {move || if raw_mode.get() { "rendered" } else { "source" }}
                </button>
            })}
        </div>
        <Crumbs repo=repo.to_owned() git_ref=current_ref path=path />
        {body_view}
    }
    .into_any()
}

#[allow(
    clippy::too_many_arguments,
    reason = "renders reactive source/markdown switch for one blob"
)]
fn render_blob_content(
    ctx: AppCtx,
    repo: &str,
    (current_ref, commit): (&str, &str),
    path: &str,
    text: String,
    is_md: bool,
    target_line: Option<u64>,
    raw_mode: RwSignal<bool>,
) -> AnyView {
    let r_md = repo.to_owned();
    let ref_md = current_ref.to_owned();
    let commit_md = commit.to_owned();
    let dir_md = path.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
    let text_stored = StoredValue::new(text);
    let lang = anvil_client::SyntaxLang::from_path_or_tag(path);

    (move || {
        let body = text_stored.get_value();
        if is_md && !raw_mode.get() {
            let mc = MdContext {
                source: MdSource::File,
                ..ctx.md_ctx(Some(&r_md), Some(&ref_md), &dir_md, BTreeSet::new())
            }
            .at_commit(&commit_md);
            view! { <div class="card"><MarkdownView text=body ctx=mc /></div> }.into_any()
        } else {
            render_code_table(&body, lang, target_line)
        }
    })
    .into_any()
}

fn render_code_table(
    body: &str,
    lang: anvil_client::SyntaxLang,
    target_line: Option<u64>,
) -> AnyView {
    let rows: Vec<AnyView> = body
        .lines()
        .enumerate()
        .map(|(i, ln_text)| {
            let num = u64::try_from(i + 1).unwrap_or(1);
            let id = format!("L{num}");
            let href = format!("#L{num}");
            let is_hl = target_line == Some(num);
            let source = crate::components::render_source(lang, ln_text, None);
            view! {
                <tr id=id class:hl=is_hl>
                    <td class="ln"><a href=href>{num}</a></td>
                    <td>{source}</td>
                </tr>
            }
            .into_any()
        })
        .collect();
    view! {
        <table class="code">
            <colgroup><col class="lnc" /><col /></colgroup>
            <tbody>{rows}</tbody>
        </table>
    }
    .into_any()
}
