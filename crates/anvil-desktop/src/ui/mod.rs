mod code;
mod commits;
mod diffview;
mod images;
mod input;
mod issues;
mod markdown;
mod meta;
mod pr_editor;
mod prs;
mod repos;
mod sheets;
mod shell;
mod style;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anvil_client::{
    AppState, ClientConfig, CreateIssueRequest, Issue, LineAnchor, MergeConfirmation,
    MirrorPushRequest, UpdateIssueRequest, promotion_pair,
};
use gpui::prelude::*;
use gpui::{
    AnyElement, Application, Bounds, ClipboardItem, Context, FocusHandle, KeyDownEvent,
    ScrollHandle, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions, div, px,
    size,
};

use crate::model::backend::{BackendEvent, DesktopBackend};
use crate::model::config::{DiffMode, LaunchConfig, clamp_collapse_lines, save_prefs};
use crate::model::controller::{
    ActiveSheet, BusyAction, DoneBanner, ErrorBanner, PromoteUiState, UiState, default_branch_for,
    inline_comment_draft_key, issue_comment_draft_key, issue_edit_keys, issue_new_keys,
    repo_settings_keys, validate_mirror_push,
};
use crate::model::fmt::{filter_matches, parse_labels};
use crate::model::keys::{
    GO_CHORD_TIMEOUT_MS, KeyAction, KeyInput, SearchTarget, step as step_key,
};
use crate::model::route::{PrTab, Route};
use crate::model::theme::Palette;

use self::code::{render_blob, render_tree};
use self::commits::{render_branches, render_commit, render_commits, render_compare};
use self::images::ImageSlots;
use self::input::{InputTarget, apply_text_key};
use self::issues::{render_issue_detail, render_issue_new, render_issues};
use self::meta::{render_search_page, render_settings, render_stats};
use self::prs::{render_pr_detail, render_prs};
use self::repos::{render_events, render_repos};
use self::sheets::render_sheet;
use self::shell::{render_header, render_stats_strip, render_tabs};
use self::style::{UI_FONT, hsla};

fn build_client_config(url: String, token: Option<String>, actor: String) -> ClientConfig {
    let mut cfg = ClientConfig::new(url);
    cfg.token = token;
    cfg.actor = actor;
    cfg
}

pub(crate) fn launch(config: LaunchConfig) -> Result<(), String> {
    let client_cfg = build_client_config(
        config.effective_server_url().to_owned(),
        config.token.clone(),
        config.effective_actor().to_owned(),
    );
    let backend = Arc::new(
        DesktopBackend::connect(client_cfg).map_err(|e| format!("failed to connect: {e}"))?,
    );
    backend.bootstrap(&Route::Repos);

    let platform = Rc::new(gpui_platform_macos::MacPlatform::new(false));
    Application::with_platform(platform).run(move |cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1280.0), px(840.0)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Anvil".into()),
                ..TitlebarOptions::default()
            }),
            ..WindowOptions::default()
        };
        let backend_c = Arc::clone(&backend);
        let cfg_c = config.clone();
        cx.open_window(opts, move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|cx| {
                sync_motion(cx);
                cx.observe_window_activation(window, |_, window, cx| {
                    if window.is_window_active() {
                        sync_motion(cx);
                    }
                })
                .detach();
                AnvilApp::new(backend_c, cfg_c, focus, cx)
            })
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}

/// Root GPUI view managing UI state, input focus, actions, and reactive backend updates.
pub struct AnvilApp {
    pub backend: Arc<DesktopBackend>,
    pub ui: UiState,
    pub active_input: Option<InputTarget>,
    pub bootstrapping: bool,
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    prefs_path: Option<PathBuf>,
    pub settings_url: String,
    pub settings_token: String,
    pub settings_actor: String,
    pub settings_collapse: String,
    pub settings_error: Option<String>,
}

impl AnvilApp {
    fn new(
        backend: Arc<DesktopBackend>,
        config: LaunchConfig,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings_token = config.token.unwrap_or_default();
        let ui = UiState::new(config.saved_prefs, config.overrides);
        let settings_url = ui.effective_server_url().to_owned();
        let settings_actor = ui.effective_actor().to_owned();
        let settings_collapse = ui.prefs.collapse_lines.to_string();

        if let Some(mut rx) = backend.take_event_receiver() {
            cx.spawn(async move |weak, cx| {
                while let Some(ev) = rx.recv().await {
                    let ok = weak.update(cx, |this, cx| this.on_backend_event(ev, cx));
                    if ok.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }

        let build_info = crate::model::updater::BuildInfo::current();
        let app_bundle = crate::model::updater::running_app_bundle_path();
        if crate::model::updater::should_run_startup_update_check(
            &build_info,
            app_bundle.as_deref(),
            std::env::var_os("ANVIL_NO_UPDATE_CHECK").is_some(),
        ) {
            backend.check_for_updates(true);
        }
        cx.set_global(ImageSlots::new(Arc::clone(&backend)));

        Self {
            backend,
            ui,
            active_input: None,
            bootstrapping: true,
            focus_handle,
            scroll_handle: ScrollHandle::new(),
            prefs_path: config.prefs_path,
            settings_url,
            settings_token,
            settings_actor,
            settings_collapse,
            settings_error: None,
        }
    }

    fn on_backend_event(&mut self, ev: BackendEvent, cx: &mut Context<Self>) {
        match ev {
            BackendEvent::StateChanged(_) => cx.notify(),
            BackendEvent::CapabilitiesReady => {
                self.bootstrapping = false;
                self.backend.ensure_route_data(self.ui.route());
                cx.notify();
            }
            BackendEvent::CapabilitiesChanged => {
                if !self.bootstrapping {
                    self.backend.ensure_route_data(self.ui.route());
                }
            }
            BackendEvent::StreamTick => {
                cx.global_mut::<ImageSlots>().refresh();
                self.backend.ensure_route_data(self.ui.route());
                cx.notify();
            }
            BackendEvent::PromoteProgress(step) => {
                self.ui.promote = Some(PromoteUiState {
                    step,
                    failed: false,
                });
                cx.notify();
            }
            BackendEvent::UpdateStateChanged(state) => {
                if self.ui.update.apply_backend_state(state) {
                    cx.notify();
                }
            }
            BackendEvent::UpdateReadyToRelaunch => {
                cx.quit();
            }
        }
    }

    pub(crate) fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if !self.ui.update.begin_check() {
            return;
        }
        self.backend.check_for_updates(false);
        cx.notify();
    }

    pub(crate) fn install_update(
        &mut self,
        update: crate::model::updater::AvailableUpdate,
        cx: &mut Context<Self>,
    ) {
        if !self.ui.update.begin_install(&update.tag) {
            return;
        }
        self.backend.install_update(update);
        cx.notify();
    }

    pub(crate) fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        if let Route::Search { ref query, .. } = route {
            self.ui.search_query.clone_from(query);
        }
        if self.ui.navigate(route) {
            self.show_new_page(cx);
        }
    }

    fn show_new_page(&mut self, cx: &mut Context<Self>) {
        self.active_input = None;
        self.backend.ensure_route_data(self.ui.route());
        Self::drop_images(cx);
        cx.notify();
    }

    fn drop_images(cx: &mut Context<Self>) {
        for old in cx.global_mut::<ImageSlots>().take_all() {
            cx.drop_image(old.raster, None);
        }
    }

    pub(crate) fn navigate_from_content(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.ui.release_sheet_for_navigation() {
            self.navigate(route, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.ui.go_back() {
            self.show_new_page(cx);
        }
    }

    pub(crate) fn go_forward(&mut self, cx: &mut Context<Self>) {
        if self.ui.go_forward() {
            self.show_new_page(cx);
        }
    }

    pub(crate) fn focus_input(&mut self, target: InputTarget, cx: &mut Context<Self>) {
        if let InputTarget::Draft { key, .. } = &target
            && self.ui.branch_draft_locked(key)
        {
            return;
        }
        self.active_input = Some(target);
        cx.notify();
    }

    pub(crate) fn toggle_sheet(&mut self, sheet: ActiveSheet, cx: &mut Context<Self>) {
        if self.ui.sheet == Some(sheet) {
            self.close_sheet(cx);
        } else {
            self.ui.open_sheet(sheet);
            self.active_input = None;
            cx.notify();
        }
    }

    pub(crate) fn open_sheet_focus(
        &mut self,
        sheet: ActiveSheet,
        focus: Option<InputTarget>,
        cx: &mut Context<Self>,
    ) {
        self.ui.open_sheet(sheet);
        self.active_input = focus;
        cx.notify();
    }

    pub(crate) fn open_merge_sheet(
        &mut self,
        head_sha: String,
        protected: bool,
        cx: &mut Context<Self>,
    ) {
        self.ui.open_merge_sheet(head_sha);
        self.active_input = protected.then_some(InputTarget::MergeConfirm);
        cx.notify();
    }

    pub(crate) fn trigger_search(&mut self, cx: &mut Context<Self>) {
        let has_browse = self
            .backend
            .read_state(|s| s.capabilities.supports_browse());
        match self.ui.search_target(has_browse) {
            SearchTarget::Unavailable => {}
            SearchTarget::FocusPage => {
                self.ui.close_sheet();
                self.focus_input(InputTarget::Search, cx);
            }
            SearchTarget::OpenSheet => self.open_search_sheet(cx),
        }
    }

    fn open_search_sheet(&mut self, cx: &mut Context<Self>) {
        self.ui.open_sheet(ActiveSheet::Search);
        self.active_input = Some(InputTarget::Search);
        if !self.ui.search_query.trim().is_empty() {
            let repo = self.ui.route().repo().map(str::to_owned);
            self.backend.run_search(repo, &self.ui.search_query);
        }
        cx.notify();
    }

    pub(crate) fn close_sheet(&mut self, cx: &mut Context<Self>) {
        self.ui.request_dismiss();
        if self.ui.sheet.is_none() {
            self.active_input = None;
        }
        cx.notify();
    }

    pub(crate) fn close_sheet_if(&mut self, expected: ActiveSheet, cx: &mut Context<Self>) {
        if self.ui.close_sheet_if(expected) {
            self.active_input = None;
        }
        cx.notify();
    }

    pub(crate) fn set_diff_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        self.ui.prefs.diff = mode;
        self.save_prefs_quiet();
        cx.notify();
    }

    pub(crate) fn open_inline_composer(&mut self, anchor: LineAnchor, cx: &mut Context<Self>) {
        if let Route::PrDetail { repo, number, .. } = self.ui.route() {
            let key = inline_comment_draft_key(repo, *number, &anchor);
            self.ui.inline_anchor = Some(anchor);
            self.active_input = Some(InputTarget::Draft {
                key,
                multiline: true,
            });
            cx.notify();
        }
    }

    pub(crate) fn begin_issue_edit(&mut self, issue: &Issue, cx: &mut Context<Self>) {
        let (title_k, body_k, labels_k) = issue_edit_keys(&issue.repo, issue.number);
        self.ui.set_draft(title_k.clone(), issue.title.clone());
        self.ui.set_draft(body_k, issue.body.clone());
        self.ui.set_draft(labels_k, issue.labels.join(", "));
        self.ui.editing_issue = true;
        self.active_input = Some(InputTarget::Draft {
            key: title_k,
            multiline: false,
        });
        cx.notify();
    }

    pub(crate) fn save_prefs_quiet(&self) {
        if let Some(path) = &self.prefs_path {
            drop(save_prefs(path, &self.ui.prefs));
        }
    }

    pub(crate) fn apply_server_reconnect(&mut self, cx: &mut Context<Self>) {
        let url = self.settings_url.trim().to_owned();
        if url.is_empty() {
            self.settings_error = Some("server URL cannot be empty".to_owned());
            cx.notify();
            return;
        }
        let token = (!self.settings_token.trim().is_empty()).then(|| self.settings_token.clone());
        let cfg = build_client_config(url.clone(), token, self.ui.effective_actor().to_owned());
        match self.backend.reconnect(cfg) {
            Ok(()) => {
                Self::drop_images(cx);
                self.ui.set_persisted_server_url(url);
                self.save_prefs_quiet();
                self.settings_error = None;
                self.bootstrapping = true;
                self.backend.bootstrap(self.ui.route());
                self.close_sheet(cx);
            }
            Err(e) => {
                self.settings_error = Some(e.to_string());
                cx.notify();
            }
        }
    }

    fn begin_comment_submit(
        &mut self,
        repo: &str,
        number: u64,
    ) -> Option<(String, String, Arc<DesktopBackend>)> {
        let key = issue_comment_draft_key(repo, number);
        let body = self.ui.draft(&key).trim().to_owned();
        if body.is_empty() || self.ui.busy.is_some() {
            return None;
        }
        self.ui.busy = Some(BusyAction::Comment);
        self.ui.error = None;
        Some((key, body, Arc::clone(&self.backend)))
    }

    fn finish_comment_submit(&mut self, key: &str, err: Option<String>, cx: &mut Context<Self>) {
        self.ui.busy = None;
        match err {
            None => {
                self.ui.clear_draft(key);
                self.active_input = None;
            }
            Some(message) => {
                self.ui.error = Some(ErrorBanner {
                    action: BusyAction::Comment,
                    message,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn submit_pr_comment(&mut self, repo: String, number: u64, cx: &mut Context<Self>) {
        let Some((key, body, backend)) = self.begin_comment_submit(&repo, number) else {
            return;
        };
        cx.spawn(async move |weak, cx| {
            let err = backend
                .create_pr_comment(&repo, number, &body, None)
                .await
                .err()
                .map(|e| e.to_string());
            weak.update(cx, |this, cx| this.finish_comment_submit(&key, err, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn submit_inline_comment(
        &mut self,
        repo: String,
        number: u64,
        anchor: LineAnchor,
        key: String,
        cx: &mut Context<Self>,
    ) {
        let body = self.ui.draft(&key).trim().to_owned();
        if body.is_empty() || self.ui.busy.is_some() {
            return;
        }
        self.ui.busy = Some(BusyAction::LineComment);
        self.ui.error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend
                .create_pr_comment(&repo, number, &body, Some(&anchor))
                .await;
            weak.update(cx, |this, cx| {
                this.ui.busy = None;
                match res {
                    Ok(_) => {
                        this.ui.clear_draft(&key);
                        this.ui.inline_anchor = None;
                        this.active_input = None;
                    }
                    Err(e) => {
                        this.ui.error = Some(ErrorBanner {
                            action: BusyAction::LineComment,
                            message: e.to_string(),
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn submit_issue_create(&mut self, repo: String, cx: &mut Context<Self>) {
        let (title_k, body_k, labels_k) = issue_new_keys(&repo);
        let title = self.ui.draft(&title_k).trim().to_owned();
        if title.is_empty() || self.ui.busy.is_some() {
            return;
        }
        let req = CreateIssueRequest {
            title,
            body: self.ui.draft(&body_k).to_owned(),
            labels: parse_labels(self.ui.draft(&labels_k)),
        };
        self.ui.busy = Some(BusyAction::IssueCreate);
        self.ui.error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend.create_issue(&repo, &req).await;
            weak.update(cx, |this, cx| {
                this.ui.busy = None;
                match res {
                    Ok(created) => {
                        this.ui.clear_draft(&title_k);
                        this.ui.clear_draft(&body_k);
                        this.ui.clear_draft(&labels_k);
                        this.navigate(
                            Route::IssueDetail {
                                repo: created.repo,
                                number: created.number,
                            },
                            cx,
                        );
                    }
                    Err(e) => {
                        this.ui.error = Some(ErrorBanner {
                            action: BusyAction::IssueCreate,
                            message: e.to_string(),
                        });
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn submit_issue_edit(&mut self, repo: String, number: u64, cx: &mut Context<Self>) {
        let (title_k, body_k, labels_k) = issue_edit_keys(&repo, number);
        let title = self.ui.draft(&title_k).trim().to_owned();
        if title.is_empty() || self.ui.busy.is_some() {
            return;
        }
        let patch = UpdateIssueRequest {
            title: Some(title),
            body: Some(self.ui.draft(&body_k).to_owned()),
            state: None,
            labels: Some(parse_labels(self.ui.draft(&labels_k))),
        };
        self.ui.busy = Some(BusyAction::IssueSave);
        self.ui.error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend.update_issue(&repo, number, &patch).await;
            weak.update(cx, |this, cx| {
                this.ui.busy = None;
                match res {
                    Ok(_) => {
                        this.ui.editing_issue = false;
                        this.active_input = None;
                    }
                    Err(e) => {
                        this.ui.error = Some(ErrorBanner {
                            action: BusyAction::IssueSave,
                            message: e.to_string(),
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn toggle_issue_state(
        &mut self,
        repo: String,
        number: u64,
        next_state: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.ui.busy.is_some() {
            return;
        }
        self.ui.busy = Some(BusyAction::IssueState);
        self.ui.error = None;
        let patch = UpdateIssueRequest {
            state: Some(next_state.to_owned()),
            ..UpdateIssueRequest::default()
        };
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend.update_issue(&repo, number, &patch).await;
            weak.update(cx, |this, cx| {
                this.ui.busy = None;
                if let Err(e) = res {
                    this.ui.error = Some(ErrorBanner {
                        action: BusyAction::IssueState,
                        message: e.to_string(),
                    });
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn submit_issue_comment(
        &mut self,
        repo: String,
        number: u64,
        next_state: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        let Some((key, body, backend)) = self.begin_comment_submit(&repo, number) else {
            return;
        };
        cx.spawn(async move |weak, cx| {
            let res = backend.create_issue_comment(&repo, number, &body).await;
            let err = match (res, next_state) {
                (Ok(_), Some(st)) => backend
                    .update_issue(
                        &repo,
                        number,
                        &UpdateIssueRequest {
                            state: Some(st.to_owned()),
                            ..UpdateIssueRequest::default()
                        },
                    )
                    .await
                    .err()
                    .map(|e| e.to_string()),
                (Ok(_), None) => None,
                (Err(e), _) => Some(e.to_string()),
            };
            weak.update(cx, |this, cx| this.finish_comment_submit(&key, err, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn submit_merge(
        &mut self,
        repo: String,
        number: u64,
        base_branch: String,
        cx: &mut Context<Self>,
    ) {
        if self.ui.busy.is_some() {
            return;
        }
        let Some(pinned) = self.ui.merge.clone().filter(|m| !m.head_moved) else {
            return;
        };
        let confirmation = match MergeConfirmation::build(
            base_branch,
            &self.ui.typed_confirm,
            Some(self.ui.effective_actor().to_owned()),
        ) {
            Ok(c) => c,
            Err(e) => {
                self.ui.error = Some(ErrorBanner {
                    action: BusyAction::Merge,
                    message: e.to_string(),
                });
                cx.notify();
                return;
            }
        };
        self.ui.busy = Some(BusyAction::Merge);
        self.ui.error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend
                .merge_pr(&repo, number, &pinned.head_sha, &confirmation)
                .await;
            weak.update(cx, |this, cx| {
                this.ui.finish_merge(res);
                if this.ui.sheet.is_none() {
                    this.active_input = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn load_new_commits(&mut self, cx: &mut Context<Self>) {
        self.close_sheet_if(ActiveSheet::Merge, cx);
        self.backend.ensure_route_data(self.ui.route());
    }

    pub(crate) fn submit_promote(&mut self, repo: String, spec: &str, cx: &mut Context<Self>) {
        if self.ui.busy.is_some() {
            return;
        }
        let info = self.backend.read_state(|s| {
            let cmp = s.repo(&repo)?.compares.get(spec)?.data.as_ref()?;
            let pair = promotion_pair(&cmp.base, &cmp.head)?;
            Some((pair, cmp.commits.clone()))
        });
        let Some((pair, commits)) = info else {
            return;
        };
        let confirmation = match MergeConfirmation::build(
            pair.to.clone(),
            &self.ui.typed_confirm,
            Some(self.ui.effective_actor().to_owned()),
        ) {
            Ok(c) => c,
            Err(e) => {
                self.ui.error = Some(ErrorBanner {
                    action: BusyAction::Promote,
                    message: e.to_string(),
                });
                cx.notify();
                return;
            }
        };
        self.ui.busy = Some(BusyAction::Promote);
        self.ui.error = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend.promote(&repo, &confirmation, &commits, &pair).await;
            weak.update(cx, |this, cx| {
                this.ui.busy = None;
                if let Err(e) = res {
                    if let Some(p) = &mut this.ui.promote {
                        p.failed = true;
                    }
                    this.ui.error = Some(ErrorBanner {
                        action: BusyAction::Promote,
                        message: e.to_string(),
                    });
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn submit_protection(&mut self, repo: String, cx: &mut Context<Self>) {
        if self.ui.busy.is_some() {
            return;
        }
        let patch = self.backend.read_state(|s| {
            let loaded = s.repo(&repo).and_then(|r| r.protection.data.as_ref());
            self.ui.protection_patch(&repo, loaded)
        });
        let Some(patch) = patch else {
            return;
        };
        self.ui.busy = Some(BusyAction::ProtectionSave);
        self.ui.error = None;
        self.ui.done = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend.update_protection(&repo, &patch).await;
            weak.update(cx, |this, cx| {
                this.ui.busy = None;
                match res {
                    Ok(_) => this.ui.done = Some(DoneBanner::ProtectionSaved),
                    Err(e) => {
                        this.ui.error = Some(ErrorBanner {
                            action: BusyAction::ProtectionSave,
                            message: e.to_string(),
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn submit_mirror_push(&mut self, repo: String, cx: &mut Context<Self>) {
        if self.ui.busy.is_some() {
            return;
        }
        let (_, _, url_k, branch_k) = repo_settings_keys(&repo);
        let default_branch = self.backend.read_state(|s| {
            s.repos
                .data
                .as_deref()
                .and_then(|rs| default_branch_for(rs, &repo))
                .unwrap_or_else(|| "main".to_owned())
        });
        let branch_draft = self.ui.drafts.get(&branch_k).map(String::as_str);
        let (remote_url, branch) =
            match validate_mirror_push(self.ui.draft(&url_k), branch_draft, &default_branch) {
                Ok(pair) => pair,
                Err(msg) => {
                    self.ui.done = None;
                    self.ui.error = Some(ErrorBanner {
                        action: BusyAction::MirrorPush,
                        message: msg.to_owned(),
                    });
                    cx.notify();
                    return;
                }
            };
        let req = MirrorPushRequest {
            remote_url,
            branch: branch.clone(),
        };
        self.ui.busy = Some(BusyAction::MirrorPush);
        self.ui.error = None;
        self.ui.done = None;
        let backend = Arc::clone(&self.backend);
        cx.spawn(async move |weak, cx| {
            let res = backend.mirror_push(&repo, &req).await;
            weak.update(cx, |this, cx| {
                this.ui.busy = None;
                match res {
                    Ok(ok) => {
                        this.ui.done = Some(DoneBanner::MirrorPushed {
                            branch,
                            sha: ok.sha,
                        });
                    }
                    Err(e) => {
                        this.ui.error = Some(ErrorBanner {
                            action: BusyAction::MirrorPush,
                            message: e.to_string(),
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let meta = ks.modifiers.platform;
        let ctrl = ks.modifiers.control;
        let alt = ks.modifiers.alt;

        if self.ui.sheet.is_some() && ks.key.eq_ignore_ascii_case("escape") {
            self.close_sheet(cx);
            return;
        }
        if self.ui.confirm_close
            || (self.ui.sheet.is_some() && (meta || ctrl) && ks.key.eq_ignore_ascii_case("k"))
        {
            return;
        }
        if self.active_input.is_some() && self.handle_input_key(ks, meta, ctrl, cx) {
            return;
        }

        let input = KeyInput {
            key: ks.key.as_str(),
            meta,
            ctrl,
            alt,
            typing: self.active_input.is_some(),
            now_ms: now_millis(),
        };
        let (next_state, action) = step_key(self.ui.key_state, &input, GO_CHORD_TIMEOUT_MS);
        self.ui.key_state = next_state;
        if let Some(action) = action {
            self.dispatch_key_action(action, cx);
        }
    }

    fn handle_input_key(
        &mut self,
        ks: &gpui::Keystroke,
        meta: bool,
        ctrl: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(target) = self.active_input.clone() else {
            return false;
        };
        if ks.key.eq_ignore_ascii_case("escape") {
            self.active_input = None;
            cx.notify();
            return true;
        }
        if (meta || ctrl) && ks.key.eq_ignore_ascii_case("k") {
            self.trigger_search(cx);
            return true;
        }
        if (meta || ctrl) && ks.key.eq_ignore_ascii_case("enter") {
            self.submit_active_input(&target, cx);
            return true;
        }
        if !target.is_multiline() && ks.key.eq_ignore_ascii_case("enter") {
            self.submit_active_input(&target, cx);
            return true;
        }
        if meta && ks.key.eq_ignore_ascii_case("v") {
            if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                self.mutate_input_buf(&target, |buf| buf.push_str(&clip));
                self.on_input_changed(&target);
                cx.notify();
            }
            return true;
        }
        if meta && ks.key.eq_ignore_ascii_case("c") {
            let text = self.read_input_buf(&target);
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return true;
        }
        let key_char = ks.key_char.as_deref();
        let multiline = target.is_multiline();
        let mut changed = false;
        self.mutate_input_buf(&target, |buf| {
            changed = apply_text_key(buf, &ks.key, key_char, meta, ctrl, multiline);
        });
        if changed {
            self.on_input_changed(&target);
            cx.notify();
        }
        true
    }

    fn read_input_buf(&self, target: &InputTarget) -> String {
        match target {
            InputTarget::Filter => self.ui.filter_query.clone(),
            InputTarget::Search => self.ui.search_query.clone(),
            InputTarget::MergeConfirm | InputTarget::PromoteConfirm => {
                self.ui.typed_confirm.clone()
            }
            InputTarget::SettingsUrl => self.settings_url.clone(),
            InputTarget::SettingsToken => self.settings_token.clone(),
            InputTarget::SettingsActor => self.settings_actor.clone(),
            InputTarget::SettingsCollapse => self.settings_collapse.clone(),
            InputTarget::Draft { key, .. } => self.ui.draft(key).to_owned(),
        }
    }

    fn mutate_input_buf(&mut self, target: &InputTarget, f: impl FnOnce(&mut String)) {
        match target {
            InputTarget::Filter => f(&mut self.ui.filter_query),
            InputTarget::Search => f(&mut self.ui.search_query),
            InputTarget::MergeConfirm | InputTarget::PromoteConfirm => {
                f(&mut self.ui.typed_confirm);
            }
            InputTarget::SettingsUrl => f(&mut self.settings_url),
            InputTarget::SettingsToken => f(&mut self.settings_token),
            InputTarget::SettingsActor => f(&mut self.settings_actor),
            InputTarget::SettingsCollapse => f(&mut self.settings_collapse),
            InputTarget::Draft { key, .. } if self.ui.branch_draft_locked(key) => {}
            InputTarget::Draft { key, .. } => {
                let entry = self.ui.drafts.entry(key.clone()).or_default();
                f(entry);
            }
        }
    }

    fn on_input_changed(&mut self, target: &InputTarget) {
        match target {
            InputTarget::Search => {
                let repo = self.ui.route().repo().map(str::to_owned);
                self.backend.schedule_search(repo, &self.ui.search_query);
            }
            InputTarget::SettingsActor => {
                let trimmed = self.settings_actor.trim();
                if !trimmed.is_empty() {
                    self.ui.set_persisted_actor(trimmed.to_owned());
                    self.backend.set_actor(trimmed);
                    self.save_prefs_quiet();
                }
            }
            InputTarget::SettingsCollapse => {
                if let Ok(n) = self.settings_collapse.trim().parse::<u64>() {
                    self.ui.prefs.collapse_lines = clamp_collapse_lines(n);
                    self.save_prefs_quiet();
                }
            }
            InputTarget::Filter => self.ui.selected_row = 0,
            _ => {}
        }
    }

    fn submit_active_input(&mut self, target: &InputTarget, cx: &mut Context<Self>) {
        match target {
            InputTarget::Search => {
                let repo = self.ui.route().repo().map(str::to_owned);
                let query = self.ui.search_query.clone();
                self.navigate(Route::Search { repo, query }, cx);
            }
            InputTarget::SettingsUrl | InputTarget::SettingsToken => {
                self.apply_server_reconnect(cx);
            }
            InputTarget::MergeConfirm => {
                if let Route::PrDetail { repo, number, .. } = self.ui.route().clone()
                    && let Some(base) = self.backend.read_state(|s| {
                        s.repo(&repo)?
                            .pr_details
                            .get(&number)?
                            .pr
                            .data
                            .as_ref()
                            .map(|p| p.base_branch.clone())
                    })
                {
                    self.submit_merge(repo, number, base, cx);
                }
            }
            InputTarget::PromoteConfirm => {
                if let Route::Compare {
                    repo,
                    base,
                    head,
                    three_dot,
                } = self.ui.route().clone()
                {
                    let sep = if three_dot { "..." } else { ".." };
                    let spec = format!("{base}{sep}{head}");
                    self.submit_promote(repo, &spec, cx);
                }
            }
            InputTarget::Draft { key, .. } => self.submit_route_draft(key, cx),
            _ => {
                self.active_input = None;
                cx.notify();
            }
        }
    }

    fn submit_route_draft(&mut self, draft_key: &str, cx: &mut Context<Self>) {
        if self.ui.sheet == Some(ActiveSheet::PullEditor) {
            self.save_pull_editor(cx);
            return;
        }
        match self.ui.route().clone() {
            Route::PrDetail {
                repo,
                number,
                tab: PrTab::Files,
                ..
            } => {
                if let Some(anchor) = self.ui.inline_anchor.clone() {
                    let key = inline_comment_draft_key(&repo, number, &anchor);
                    self.submit_inline_comment(repo, number, anchor, key, cx);
                }
            }
            Route::PrDetail { repo, number, .. } => self.submit_pr_comment(repo, number, cx),
            Route::IssueNew { repo } => self.submit_issue_create(repo, cx),
            Route::IssueDetail { repo, number } if self.ui.editing_issue => {
                self.submit_issue_edit(repo, number, cx);
            }
            Route::IssueDetail { repo, number } => {
                self.submit_issue_comment(repo, number, None, cx);
            }
            Route::Settings { repo } => {
                let (branches_k, checks_k, url_k, branch_k) = repo_settings_keys(&repo);
                if draft_key == url_k || draft_key == branch_k {
                    self.submit_mirror_push(repo, cx);
                } else if draft_key == branches_k || draft_key == checks_k {
                    self.submit_protection(repo, cx);
                }
            }
            _ => {}
        }
    }

    fn dispatch_key_action(&mut self, action: KeyAction, cx: &mut Context<Self>) {
        if self.ui.sheet.is_some() {
            if matches!(action, KeyAction::Escape) {
                self.close_sheet(cx);
            }
            return;
        }
        match action {
            KeyAction::Help => self.toggle_sheet(ActiveSheet::Help, cx),
            KeyAction::Escape => self.close_sheet(cx),
            KeyAction::Search => self.trigger_search(cx),
            KeyAction::Filter => self.focus_input(InputTarget::Filter, cx),
            KeyAction::Go(target) => {
                let (has_browse, has_stats) = self.backend.read_state(|s| {
                    (
                        s.capabilities.supports_browse(),
                        s.capabilities.supports_stats(),
                    )
                });
                if let Some(next) = self.ui.resolve_go(target, has_browse, has_stats) {
                    self.navigate(next, cx);
                }
            }
            KeyAction::Tab(tab) => {
                if self.ui.switch_pr_tab(tab) {
                    self.backend.ensure_route_data(self.ui.route());
                    cx.notify();
                }
            }
            KeyAction::ToggleSplit => {
                let next = self.ui.prefs.diff.toggled();
                self.set_diff_mode(next, cx);
            }
            KeyAction::CycleScheme => {
                self.ui.prefs.scheme = self.ui.prefs.scheme.next();
                self.save_prefs_quiet();
                cx.notify();
            }
            KeyAction::OpenMergeSheet => self.open_merge_shortcut(cx),
            KeyAction::Comment => self.focus_comment_shortcut(cx),
            KeyAction::Next => self.move_selected_row(1, cx),
            KeyAction::Prev => self.move_selected_row(-1, cx),
            KeyAction::Open => self.open_selected_row(cx),
            KeyAction::FileStep(delta) => self.move_selected_file(isize::from(delta), cx),
            KeyAction::ToggleFile => self.toggle_current_file(cx),
            KeyAction::Submit => {}
        }
    }

    fn open_merge_shortcut(&mut self, cx: &mut Context<Self>) {
        if let Route::PrDetail { repo, number, .. } = self.ui.route() {
            let Some((head_sha, protected)) = self.backend.read_state(|s| {
                s.repo(repo)
                    .and_then(|r| r.pr_details.get(number))
                    .and_then(|d| d.pr.data.as_ref())
                    .filter(|p| p.can_request_merge())
                    .map(|p| {
                        let protected = anvil_client::is_protected_base(&p.base_branch);
                        (p.head_sha.clone(), protected)
                    })
            }) else {
                return;
            };
            self.open_merge_sheet(head_sha, protected, cx);
        }
    }

    fn focus_comment_shortcut(&mut self, cx: &mut Context<Self>) {
        let key = match self.ui.route() {
            Route::PrDetail { repo, number, .. } | Route::IssueDetail { repo, number } => {
                Some(issue_comment_draft_key(repo, *number))
            }
            _ => None,
        };
        if let Some(k) = key {
            self.focus_input(
                InputTarget::Draft {
                    key: k,
                    multiline: true,
                },
                cx,
            );
        }
    }

    fn move_selected_row(&mut self, delta: isize, cx: &mut Context<Self>) {
        let next = if delta < 0 {
            self.ui.selected_row.saturating_sub(delta.unsigned_abs())
        } else {
            self.ui.selected_row.saturating_add(delta.unsigned_abs())
        };
        self.ui.selected_row = next;
        cx.notify();
    }

    fn open_selected_row(&mut self, cx: &mut Context<Self>) {
        let idx = self.ui.selected_row;
        let query = self.ui.filter_query.trim().to_owned();
        let target = self.backend.read_state(|s| match self.ui.route() {
            Route::Repos => s
                .repos
                .data
                .as_deref()
                .and_then(|rs| {
                    rs.iter()
                        .filter(|r| filter_matches(&r.name, &query))
                        .nth(idx)
                })
                .map(|r| Route::repo_home(&r.name, s.capabilities.supports_browse())),
            Route::Prs { repo, all } => s
                .repo(repo)
                .and_then(|r| r.prs.get(!all).data.as_deref())
                .and_then(|prs| {
                    prs.iter()
                        .filter(|p| {
                            let hay = format!("#{} {}", p.number, p.title);
                            filter_matches(&hay, &query)
                        })
                        .nth(idx)
                })
                .map(|p| Route::PrDetail {
                    repo: repo.clone(),
                    number: p.number,
                    tab: PrTab::Conversation,
                    target_comment: None,
                }),
            Route::Issues { repo, all } => s
                .repo(repo)
                .and_then(|r| r.issues.get(!all).data.as_deref())
                .and_then(|issues| {
                    issues
                        .iter()
                        .filter(|i| {
                            let hay = format!("#{} {}", i.number, i.title);
                            filter_matches(&hay, &query)
                        })
                        .nth(idx)
                })
                .map(|i| Route::IssueDetail {
                    repo: repo.clone(),
                    number: i.number,
                }),
            _ => None,
        });
        if let Some(next) = target {
            self.navigate(next, cx);
        }
    }

    fn move_selected_file(&mut self, delta: isize, cx: &mut Context<Self>) {
        let next = if delta < 0 {
            self.ui.selected_file.saturating_sub(delta.unsigned_abs())
        } else {
            self.ui.selected_file.saturating_add(delta.unsigned_abs())
        };
        self.ui.selected_file = next;
        cx.notify();
    }

    fn toggle_current_file(&mut self, cx: &mut Context<Self>) {
        let idx = self.ui.selected_file;
        let file = self.backend.read_state(|s| match self.ui.route() {
            Route::PrDetail { repo, number, .. } => s
                .repo(repo)
                .and_then(|r| r.pr_details.get(number))
                .and_then(|d| d.diff_files.get(idx))
                .map(|f| (f.path.clone(), anvil_client::file_line_count(f))),
            _ => None,
        });
        if let Some((path, count)) = file {
            self.ui.toggle_diff_file(&path, count);
            cx.notify();
        }
    }

    fn render_route(
        &self,
        state: &AppState,
        palette: &Palette,
        now_secs: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.ui.route() {
            Route::Repos => render_repos(self, state, palette, now_secs, cx),
            Route::Events => render_events(self, state, palette, now_secs, cx),
            Route::Tree { repo, rest } => {
                render_tree(self, state, repo, rest.as_deref(), palette, cx)
            }
            Route::Blob { repo, rest, line } => {
                render_blob(self, state, repo, rest, *line, palette, cx)
            }
            Route::Commits {
                repo,
                git_ref,
                skip,
            } => render_commits(
                self,
                state,
                repo,
                git_ref.as_deref(),
                *skip,
                palette,
                now_secs,
                cx,
            ),
            Route::Commit { repo, sha } => {
                render_commit(self, state, repo, sha, palette, now_secs, cx)
            }
            Route::Compare {
                repo,
                base,
                head,
                three_dot,
            } => render_compare(
                self, state, repo, base, head, *three_dot, palette, now_secs, cx,
            ),
            Route::Branches { repo } => render_branches(self, state, repo, palette, now_secs, cx),
            route => self.render_tracker_route(route, state, palette, now_secs, cx),
        }
    }

    fn render_tracker_route(
        &self,
        route: &Route,
        state: &AppState,
        palette: &Palette,
        now_secs: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match route {
            Route::Prs { repo, all } => render_prs(self, state, repo, *all, palette, now_secs, cx),
            Route::PrDetail {
                repo,
                number,
                tab,
                target_comment,
            } => render_pr_detail(
                self,
                state,
                repo,
                *number,
                *tab,
                *target_comment,
                palette,
                now_secs,
                cx,
            ),
            Route::Issues { repo, all } => {
                render_issues(self, state, repo, *all, palette, now_secs, cx)
            }
            Route::IssueNew { repo } => render_issue_new(self, state, repo, palette, cx),
            Route::IssueDetail { repo, number } => {
                render_issue_detail(self, state, repo, *number, palette, now_secs, cx)
            }
            Route::Search { repo, query } => {
                render_search_page(self, state, repo.as_deref(), query, palette, cx)
            }
            Route::Stats { repo, git_ref } => {
                render_stats(state, repo, git_ref.as_deref(), palette, now_secs, cx)
            }
            Route::Settings { repo } => render_settings(self, state, repo, palette, now_secs, cx),
            _ => render_repos(self, state, palette, now_secs, cx),
        }
    }
}

fn sync_motion(cx: &mut Context<AnvilApp>) {
    let read = cx.background_executor().spawn(async {
        std::process::Command::new("/usr/bin/defaults")
            .args(["read", "com.apple.universalaccess", "reduceMotion"])
            .output()
            .is_ok_and(|out| {
                out.status.success()
                    && matches!(
                        String::from_utf8_lossy(&out.stdout).trim(),
                        "1" | "true" | "YES"
                    )
            })
    });
    cx.spawn(async move |weak, cx| {
        let reduce = read.await;
        drop(weak.update(cx, |_, cx| {
            if cx.reduce_motion() != reduce {
                cx.set_reduce_motion(reduce);
                cx.notify();
            }
        }));
    })
    .detach();
}

impl Render for AnvilApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_window_title(&self.ui.route().title());
        let system_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let palette = Palette::resolve(self.ui.prefs.scheme, system_dark);
        let state = self.backend.read_state(Clone::clone);
        let now_secs = now_unix_secs();

        let header = render_header(self, &state, &palette, cx);
        let compact = window.viewport_size().width < px(shell::COMPACT_TABS_WIDTH);
        let tabs = render_tabs(self, &state, &palette, compact, cx);
        let stats_strip = render_stats_strip(self, &state, &palette, cx);
        let page = self.render_route(&state, &palette, now_secs, cx);

        let main = div()
            .id("anvil-scroll")
            .track_scroll(&self.scroll_handle)
            .flex_1()
            .w_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .max_w(px(1200.0))
                    .mx_auto()
                    .px(px(20.0))
                    .py(px(16.0))
                    .flex()
                    .flex_col()
                    .child(stats_strip)
                    .child(page),
            );

        let mut root = div()
            .id("anvil-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(UI_FONT)
            .bg(hsla(palette.bg))
            .text_color(hsla(palette.fg))
            .child(header)
            .child(tabs)
            .child(main);

        if let Some(sheet) = self.ui.sheet {
            root = root.child(render_sheet(self, &state, sheet, &palette, cx));
        }
        root
    }
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}
