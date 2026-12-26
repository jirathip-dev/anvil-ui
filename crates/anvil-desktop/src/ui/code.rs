use anvil_client::{AppState, MdContext, MdSource, RepoInfo};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use crate::model::fmt::{format_count, format_size, short_sha};
use crate::model::highlight::{SyntaxLang, highlight_line};
use crate::model::route::Route;
use crate::model::theme::Palette;

use super::AnvilApp;
use super::markdown::render_markdown;
use super::soft::soft_list;
use super::style::{
    Icon, MONO_FONT, bracket_btn, card, empty_line, glyph, hsla, list_row, load_gate,
    styled_code_line,
};

#[must_use]
pub(crate) fn render_tree(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    rest: Option<&str>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if !state.capabilities.supports_browse() {
        return empty_line("code not available on this server", palette);
    }
    let info = find_repo(state, repo);
    let key = rest
        .map(str::to_owned)
        .or_else(|| info.map(|r| r.default_branch.clone()));
    let Some(tree_key) = key else {
        return load_gate(Some(&state.repos), palette)
            .unwrap_or_else(|| empty_line("no such repo", palette));
    };
    let entry = state.repo(repo).and_then(|r| r.trees.get(&tree_key));
    if let Some(gate) = load_gate(entry, palette) {
        return gate;
    }
    let Some(tree) = entry.and_then(|e| e.data.as_ref()) else {
        return empty_line("empty directory", palette);
    };
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(render_tree_header(repo, tree, info, palette, cx))
        .child(path_crumbs(
            repo,
            &tree.git_ref,
            &tree.path,
            false,
            palette,
            cx,
        ))
        .child(render_tree_entries(app, repo, tree, palette, cx));
    if let Some(readme) = &tree.readme {
        root = root.child(render_tree_readme(repo, tree, readme, palette, cx));
    }
    root.into_any_element()
}

fn render_tree_header(
    repo: &str,
    tree: &anvil_client::Tree,
    info: Option<&RepoInfo>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let repo_owned = repo.to_owned();
    let ref_owned = tree.git_ref.clone();
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap(px(6.0))
                .child(ref_switcher(
                    &tree.git_ref,
                    info,
                    |branch| Route::tree(repo, branch, &tree.path),
                    palette,
                    cx,
                ))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(11.0))
                        .text_color(hsla(palette.info))
                        .child(short_sha(&tree.commit)),
                ),
        )
        .child(
            bracket_btn("tree-log", "log", palette, false, false, false).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.navigate(
                        Route::Commits {
                            repo: repo_owned.clone(),
                            git_ref: Some(ref_owned.clone()),
                            skip: 0,
                        },
                        cx,
                    );
                },
            )),
        )
}

fn tree_row(
    idx: usize,
    item: &anvil_client::TreeEntry,
    selected: bool,
    palette: &Palette,
) -> gpui::Stateful<Div> {
    let is_dir = item.kind == "tree";
    let label = if is_dir {
        format!("{}/", item.name)
    } else {
        item.name.clone()
    };
    let (icon, tint) = match item.kind.as_str() {
        "tree" => (Icon::Folder, palette.link),
        "commit" => (Icon::Commit, palette.info),
        _ => (Icon::File, palette.mute),
    };
    let right = match item.kind.as_str() {
        "blob" => item.size.map_or_else(String::new, format_size),
        "commit" => short_sha(&item.sha),
        _ => String::new(),
    };
    let color = if item.kind == "commit" {
        palette.info
    } else {
        palette.mute
    };
    list_row(format!("te-{idx}"), selected, palette)
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .when(is_dir, |el| el.font_weight(FontWeight::SEMIBOLD))
                .child(glyph(icon, hsla(tint), 16.0))
                .child(label),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(color))
                .when(item.kind == "commit", |el| el.font_family(MONO_FONT))
                .child(right),
        )
}

fn render_tree_entries(
    app: &AnvilApp,
    repo: &str,
    tree: &anvil_client::Tree,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if tree.entries.is_empty() {
        return empty_line("empty directory", palette);
    }
    let mut entries = tree.entries.clone();
    entries.sort_by(|a, b| {
        u8::from(a.kind != "tree")
            .cmp(&u8::from(b.kind != "tree"))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let mut rows = Vec::new();
    for (idx, item) in entries.iter().enumerate() {
        let row = tree_row(idx, item, app.ui.selected_row == idx, palette);
        if item.kind == "commit" {
            rows.push(row);
        } else {
            let target = if item.kind == "tree" {
                Route::tree(repo, &tree.git_ref, &item.path)
            } else {
                Route::blob(repo, &tree.git_ref, &item.path, None)
            };
            rows.push(
                row.on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx))),
            );
        }
    }
    soft_list(palette, rows).into_any_element()
}

fn render_tree_readme(
    repo: &str,
    tree: &anvil_client::Tree,
    readme: &anvil_client::Readme,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let base_dir = readme
        .path
        .rsplit_once('/')
        .map_or("", |(dir, _)| dir)
        .to_owned();
    let md_ctx = MdContext {
        repo: Some(repo.to_owned()),
        git_ref: Some(tree.git_ref.clone()),
        base_dir,
        commits_enabled: true,
        source: MdSource::File,
        ..MdContext::default()
    }
    .at_commit(&tree.commit);
    card(palette)
        .mt(px(8.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(hsla(palette.mute))
                .child(readme.name.clone()),
        )
        .child(render_markdown(
            &readme.content,
            &md_ctx,
            palette,
            "readme",
            cx,
        ))
}

#[must_use]
pub(crate) fn render_blob(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    rest: &str,
    target_line: Option<u64>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if !state.capabilities.supports_browse() {
        return empty_line("code not available on this server", palette);
    }
    let entry = state.repo(repo).and_then(|r| r.blobs.get(rest));
    if let Some(gate) = load_gate(entry, palette) {
        return gate;
    }
    let Some(blob) = entry.and_then(|e| e.data.as_ref()) else {
        return empty_line("file not found", palette);
    };
    let info = find_repo(state, repo);
    let is_md = is_markdown_name(&blob.name) && !blob.binary;
    let rendered_md = is_md && !app.ui.blob_show_source;
    let top = render_blob_header(repo, blob, info, is_md, rendered_md, palette, cx);
    let content = render_blob_body(blob, repo, rendered_md, target_line, palette, cx);
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(top)
        .child(path_crumbs(
            repo,
            &blob.git_ref,
            &blob.path,
            true,
            palette,
            cx,
        ))
        .child(content)
        .into_any_element()
}

fn render_blob_header(
    repo: &str,
    blob: &anvil_client::Blob,
    info: Option<&anvil_client::RepoInfo>,
    is_md: bool,
    rendered_md: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let meta = blob.lines.map_or_else(
        || format_size(blob.size),
        |n| format!("{} lines · {}", format_count(n), format_size(blob.size)),
    );
    let mut top = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap(px(6.0))
                .child(ref_switcher(
                    &blob.git_ref,
                    info,
                    |branch| Route::blob(repo, branch, &blob.path, None),
                    palette,
                    cx,
                ))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(hsla(palette.mute))
                        .child(meta),
                ),
        );
    if is_md {
        let label = if rendered_md { "source" } else { "rendered" };
        top = top.child(
            bracket_btn("blob-src-tog", label, palette, false, false, false).on_click(cx.listener(
                |this, _, _, cx| {
                    this.ui.blob_show_source = !this.ui.blob_show_source;
                    cx.notify();
                },
            )),
        );
    }
    top
}

fn render_blob_body(
    blob: &anvil_client::Blob,
    repo: &str,
    rendered_md: bool,
    target_line: Option<u64>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    if blob.binary {
        return empty_line(format!("binary file · {}", format_size(blob.size)), palette);
    }
    let Some(content) = blob.content.as_deref().filter(|_| !blob.too_large) else {
        return empty_line(
            format!("file too large to show · {}", format_size(blob.size)),
            palette,
        );
    };
    if rendered_md {
        let base_dir = blob
            .path
            .rsplit_once('/')
            .map_or("", |(dir, _)| dir)
            .to_owned();
        let md_ctx = MdContext {
            repo: Some(repo.to_owned()),
            git_ref: Some(blob.git_ref.clone()),
            base_dir,
            commits_enabled: true,
            source: MdSource::File,
            ..MdContext::default()
        }
        .at_commit(&blob.commit);
        return card(palette)
            .child(render_markdown(content, &md_ctx, palette, "blob-md", cx))
            .into_any_element();
    }
    render_blob_code_lines(blob, repo, content, target_line, palette, cx)
}

fn render_blob_code_lines(
    blob: &anvil_client::Blob,
    repo: &str,
    content: &str,
    target_line: Option<u64>,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let lang = SyntaxLang::from_path_or_tag(&blob.name);
    let trimmed = content.strip_suffix('\n').unwrap_or(content);
    let mut table = div()
        .w_full()
        .rounded(px(anvil_client::look::CONTROL_RADIUS))
        .border_1()
        .border_color(hsla(palette.line))
        .bg(hsla(palette.bg))
        .py(px(6.0))
        .font_family(MONO_FONT)
        .flex()
        .flex_col();
    for (idx, raw) in trimmed.split('\n').enumerate() {
        let line_num = u64::try_from(idx + 1).unwrap_or(u64::MAX);
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let spans = highlight_line(lang, line);
        let highlighted = target_line == Some(line_num);
        let target = Route::blob(repo, &blob.git_ref, &blob.path, Some(line_num));
        table = table.child(
            div()
                .w_full()
                .px(px(8.0))
                .py(px(1.0))
                .flex()
                .flex_row()
                .gap(px(10.0))
                .text_size(px(12.0))
                .when(highlighted, |el| el.bg(hsla(palette.hl_bg)))
                .child(
                    div()
                        .id(SharedString::from(format!("bl-{line_num}")))
                        .w(px(44.0))
                        .text_color(hsla(palette.mute))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate(target.clone(), cx);
                        }))
                        .child(line_num.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .overflow_x_hidden()
                        .child(styled_code_line(line, &spans, palette, None)),
                ),
        );
    }
    table.into_any_element()
}

#[must_use]
pub(crate) fn ref_switcher(
    current_ref: &str,
    info: Option<&RepoInfo>,
    mut route_for: impl FnMut(&str) -> Route,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut branches: Vec<String> = info
        .map(|r| r.branches.clone())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| vec![current_ref.to_owned()]);
    if !branches.iter().any(|b| b == current_ref) {
        branches.insert(0, current_ref.to_owned());
    }
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.0));
    for (idx, branch) in branches.iter().take(8).enumerate() {
        let active = branch == current_ref;
        let label = if active {
            format!("* {branch}")
        } else {
            branch.clone()
        };
        let target = route_for(branch);
        row = row.child(
            bracket_btn(format!("ref-{idx}"), label, palette, active, false, false)
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx))),
        );
    }
    row
}

fn path_crumbs(
    repo: &str,
    git_ref: &str,
    path: &str,
    leaf_is_file: bool,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let root_target = Route::tree(repo, git_ref, "");
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.0))
        .text_size(px(12.0))
        .child(
            div()
                .id("pc-root")
                .font_weight(FontWeight::BOLD)
                .text_color(hsla(palette.link))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.navigate(root_target.clone(), cx)))
                .child(repo.to_owned()),
        );
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    for (idx, seg) in segs.iter().enumerate() {
        let last = idx + 1 == segs.len();
        row = row.child(div().text_color(hsla(palette.mute)).child("/"));
        if last {
            row = row.child(div().font_weight(FontWeight::BOLD).child((*seg).to_owned()));
        } else {
            let prefix = segs.get(..=idx).map_or_else(String::new, |s| s.join("/"));
            let target = Route::tree(repo, git_ref, &prefix);
            row = row.child(
                div()
                    .id(SharedString::from(format!("pc-{idx}")))
                    .text_color(hsla(palette.link))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                    .child((*seg).to_owned()),
            );
        }
    }
    if !leaf_is_file && !segs.is_empty() {
        row = row.child(div().text_color(hsla(palette.mute)).child("/"));
    }
    row
}

fn find_repo<'a>(state: &'a AppState, name: &str) -> Option<&'a RepoInfo> {
    state
        .repos
        .data
        .as_deref()
        .and_then(|list| list.iter().find(|r| r.name == name))
}

fn is_markdown_name(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}
