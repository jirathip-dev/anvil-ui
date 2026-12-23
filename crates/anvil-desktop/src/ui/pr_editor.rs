use anvil_client::{AppState, PullRequest};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div, px};

use super::AnvilApp;
use super::input::InputTarget;
use super::issues::{draft_line_field, issue_md_ctx};
use super::markdown::render_md_composer;
use super::prs::pr_markdown;
use super::sheets::sheet_header;
use super::style::{bracket_btn, empty_line, error_line, hsla};
use crate::model::controller::{ActiveSheet, BusyAction, ErrorBanner};
use crate::model::pulls::PrDraftKeys;
use crate::model::route::{PrTab, Route};
use crate::model::theme::Palette;

type Editor = PrDraftKeys;

fn finish(
    form: Editor,
    this: &mut AnvilApp,
    result: Result<PullRequest, anvil_client::ClientError>,
    submitted: Vec<(String, String)>,
    cx: &mut Context<AnvilApp>,
) {
    this.ui.busy = None;
    let showing = this.ui.sheet == Some(ActiveSheet::PullEditor)
        && Editor::current(&this.ui).as_ref() == Some(&form);
    match result {
        Ok(saved) => {
            for (key, value) in submitted {
                if this.ui.draft(&key) == value {
                    this.ui.clear_draft(&key);
                }
            }
            if showing {
                this.close_sheet_if(ActiveSheet::PullEditor, cx);
                if form.number.is_none() {
                    this.navigate(
                        Route::PrDetail {
                            repo: form.repo,
                            number: saved.number,
                            tab: PrTab::Conversation,
                            target_comment: None,
                        },
                        cx,
                    );
                }
            }
        }
        Err(e) if showing => {
            this.ui.error = Some(ErrorBanner {
                action: BusyAction::PullSave,
                message: e.to_string(),
            });
        }
        Err(_) => {}
    }
    cx.notify();
}

impl AnvilApp {
    pub(super) fn open_pull_editor(&mut self, pr: Option<&PullRequest>, cx: &mut Context<Self>) {
        let Some(form) = Editor::current(&self.ui) else {
            return;
        };
        if self.ui.busy.is_some() || form.number != pr.map(|p| p.number) {
            return;
        }
        let first = if let Some(pr) = pr {
            self.ui.open_pr_edit(&form, &pr.title, &pr.body);
            form.title
        } else {
            let base = self.backend.read_state(|s| {
                s.repos
                    .data
                    .as_ref()
                    .and_then(|rs| rs.iter().find(|r| r.name == form.repo))
                    .map_or_default(|r| r.default_branch.clone())
            });
            self.ui.set_draft(form.base, base);
            self.ui.clear_draft(&form.head);
            form.head
        };
        self.ui.error = None;
        self.open_sheet_focus(
            ActiveSheet::PullEditor,
            Some(InputTarget::Draft {
                key: first,
                multiline: false,
            }),
            cx,
        );
    }

    pub(super) fn save_pull_editor(&mut self, cx: &mut Context<Self>) {
        if self.ui.busy.is_some() || self.ui.sheet != Some(ActiveSheet::PullEditor) {
            return;
        }
        let Some(form) = Editor::current(&self.ui) else {
            return;
        };
        let request = match form.number {
            Some(n) => self
                .ui
                .pr_edit_request(&form)
                .map(|patch| self.backend.update_pr(&form.repo, n, patch)),
            None => self
                .ui
                .pr_create_request(&form)
                .map(|req| self.backend.create_pr(&form.repo, req)),
        };
        let Ok(request) = request else {
            return;
        };
        let submitted = form
            .submitted()
            .map(|key| (key.clone(), self.ui.draft(key).to_owned()))
            .to_vec();
        self.ui.error = None;
        self.ui.busy = Some(BusyAction::PullSave);
        cx.spawn(async move |weak, cx| {
            let result = request.await;
            drop(weak.update(cx, |this, cx| finish(form, this, result, submitted, cx)));
        })
        .detach();
        cx.notify();
    }
}

fn branch_input(
    app: &AnvilApp,
    state: &AppState,
    repo: &str,
    key: &str,
    label: &str,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> Div {
    let mut field = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(hsla(palette.mute))
                .child(label.to_owned()),
        )
        .child(draft_line_field(app, key, "Choose branch", palette, cx));
    if app.ui.branch_draft_locked(key)
        || !matches!(&app.active_input,Some(InputTarget::Draft{key:k,..}) if k==key)
    {
        return field;
    }
    let query = app.ui.draft(key).to_lowercase();
    let names = state
        .repos
        .data
        .iter()
        .flatten()
        .find(|info| info.name == repo)
        .into_iter()
        .flat_map(|info| info.branches.iter())
        .filter(|branch| branch.to_lowercase().contains(&query))
        .take(5);
    for name in names {
        let value = name.clone();
        let k = key.to_owned();
        field = field.child(
            bracket_btn(
                format!("{key}-{name}"),
                name,
                palette,
                name == app.ui.draft(key),
                false,
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.set_draft(k.clone(), value.clone());
                this.active_input = None;
                cx.notify();
            })),
        );
    }
    field
}

fn fields(
    app: &AnvilApp,
    state: &AppState,
    form: &Editor,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> (Div, bool) {
    let name = form.number.map_or_else(
        || format!("New PR · {}", form.repo),
        |n| format!("Edit PR #{n}"),
    );
    let mut content = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(sheet_header(&name, palette, cx));
    let mut allowed = form.number.is_none() || app.ui.pr_edit_request(form).is_ok();
    if form.number.is_none() {
        content = content.child(
            div()
                .flex()
                .gap(px(12.0))
                .child(branch_input(
                    app, state, &form.repo, &form.base, "Target", palette, cx,
                ))
                .child(branch_input(
                    app, state, &form.repo, &form.head, "Source", palette, cx,
                )),
        );
    }
    content = content.child(draft_line_field(app, &form.title, "Title", palette, cx));
    if form.number.is_none() {
        content = content.child(draft_line_field(
            app,
            &form.issue,
            "Linked issue # (optional)",
            palette,
            cx,
        ));
        if let Err(e) = app.ui.pr_create_request(form) {
            allowed = false;
            if !app.ui.draft(&form.head).is_empty() || !app.ui.draft(&form.issue).is_empty() {
                content = content.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(hsla(palette.warn))
                        .child(e.to_string()),
                );
            }
        }
    }
    (content, allowed)
}

pub(super) fn render(
    app: &AnvilApp,
    state: &AppState,
    palette: &Palette,
    cx: &mut Context<AnvilApp>,
) -> AnyElement {
    let Some(form) = Editor::current(&app.ui) else {
        return empty_line("Pull request unavailable", palette);
    };
    let md = form
        .number
        .and_then(|number| state.repo(&form.repo)?.pr_details.get(&number))
        .and_then(|detail| detail.pr.data.as_ref())
        .map_or_else(
            || issue_md_ctx(state, &form.repo),
            |pr| pr_markdown(state, pr),
        );
    let (mut content, allowed) = fields(app, state, &form, palette, cx);
    content = content.child(render_md_composer(
        app,
        &form.body,
        "Description (Markdown)",
        &md,
        palette,
        cx,
    ));
    if let Some(error) = app
        .ui
        .error
        .as_ref()
        .filter(|e| e.action == BusyAction::PullSave)
    {
        content = content.child(error_line(error.message.clone(), palette));
    }
    let busy = app.ui.busy.is_some();
    let action = if busy {
        "Saving…"
    } else if form.number.is_some() {
        "Save changes"
    } else {
        "Create PR"
    };
    content
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    bracket_btn("cancel-pull", "Cancel", palette, false, false, busy)
                        .on_click(cx.listener(|this, _, _, cx| this.close_sheet(cx))),
                )
                .child(
                    bracket_btn(
                        "save-pull",
                        action,
                        palette,
                        allowed && !busy,
                        false,
                        !allowed || busy,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.save_pull_editor(cx))),
                ),
        )
        .into_any_element()
}
