use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use anvil_client::look::Tone;
use anvil_client::{CheckRun, ClientConfig, Loadable, PR_TIMELINE_EVENT_LIMIT};

use super::backend::DesktopBackend;
use super::config::{LaunchOverrides, Prefs};
use super::controller::{ActiveSheet, UiState};
use super::pulls::{ChecksView, PrDraftKeys, pr_timeline_entries};
use super::route::{PrTab, Route};
use super::tests::spawn_mock_server;

struct Unpark(std::thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn poll_outside_tokio<F: Future>(fut: F) -> Option<F::Output> {
    if tokio::runtime::Handle::try_current().is_ok() {
        return None;
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = pin!(fut);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
            return Some(out);
        }
        std::thread::park_timeout(Duration::from_millis(20));
    }
    None
}

fn pr_detail_ui(server: &str) -> UiState {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    ui.set_persisted_server_url(server.to_owned());
    ui.navigate(Route::PrDetail {
        repo: "demo".into(),
        number: 4,
        tab: PrTab::Conversation,
        target_comment: None,
    });
    ui
}

#[test]
fn pr_drafts_are_server_scoped_refresh_unchanged_fields_and_send_only_edits()
-> Result<(), &'static str> {
    let mut ui = pr_detail_ui("http://one");
    let keys = PrDraftKeys::current(&ui).ok_or("PR route must give keys")?;
    assert_ne!(keys, PrDraftKeys::new("http://two", "demo", Some(4)));
    ui.open_pr_edit(&keys, "Old title", "Old body");
    ui.open_sheet(ActiveSheet::PullEditor);
    ui.set_draft(keys.title.clone(), "My title".into());

    ui.set_persisted_server_url("http://two".into());
    let other = PrDraftKeys::current(&ui).ok_or("PR route must give keys")?;
    assert_eq!(ui.draft(&other.title), "");
    ui.set_persisted_server_url("http://one".into());

    ui.open_pr_edit(&keys, "Server title", "Newer body");
    assert_eq!(ui.draft(&keys.title), "My title");
    assert_eq!(ui.draft(&keys.body), "Newer body");
    let patch = ui
        .pr_edit_request(&keys)
        .map_err(|_| "edited title is valid")?;
    assert_eq!(patch.title.as_deref(), Some("My title"));
    assert_eq!(
        patch.body, None,
        "unchanged body must not overwrite the server"
    );

    ui.close_sheet();
    assert_eq!(ui.draft(&keys.title), "My title");
    assert_eq!(ui.draft(&keys.body), "");
    ui.set_draft(keys.title.clone(), "   ".into());
    assert!(ui.pr_edit_request(&keys).is_err(), "blank title is refused");
    Ok(())
}

#[test]
fn pr_sheet_requests_run_on_backend_runtime_from_a_non_tokio_executor() -> Result<(), &'static str>
{
    let server = spawn_mock_server(true, true).ok_or("mock server failed to start")?;
    let url = format!("http://{}", server.addr);
    let backend = DesktopBackend::connect(ClientConfig::new(url.clone()), None)
        .map_err(|_| "backend failed to connect")?;
    let mut ui = pr_detail_ui(&url);
    let keys = PrDraftKeys::current(&ui).ok_or("PR route must give keys")?;
    ui.open_pr_edit(&keys, "release: promote staging to main", "");
    ui.set_draft(keys.title.clone(), "  renamed  ".into());

    let patch = ui.pr_edit_request(&keys).map_err(|_| "valid edit")?;
    let saved = poll_outside_tokio(backend.update_pr("demo", 4, patch))
        .ok_or("update must finish without a Tokio reactor on the caller")?
        .map_err(|_| "update must succeed")?;
    assert_eq!(saved.title, "renamed");
    assert_eq!(saved.body, "server body", "unchanged body is omitted");

    let new_keys = PrDraftKeys::new(&url, "demo", None);
    ui.set_draft(new_keys.head.clone(), "feature".into());
    ui.set_draft(new_keys.base.clone(), "staging".into());
    ui.set_draft(new_keys.title.clone(), "Add feature".into());
    let create = ui
        .pr_create_request(&new_keys)
        .map_err(|_| "valid create")?;
    let created = poll_outside_tokio(backend.create_pr("demo", create))
        .ok_or("create must finish without a Tokio reactor on the caller")?
        .map_err(|_| "create must succeed")?;
    assert_eq!(created.number, 4);
    Ok(())
}

#[test]
fn pr_timeline_reads_the_events_the_detail_route_fetches() -> Result<(), &'static str> {
    let server = spawn_mock_server(true, true).ok_or("mock server failed to start")?;
    let backend =
        DesktopBackend::connect(ClientConfig::new(format!("http://{}", server.addr)), None)
            .map_err(|_| "backend failed to connect")?;
    let route = Route::PrDetail {
        repo: "demo".into(),
        number: 4,
        tab: PrTab::Conversation,
        target_comment: None,
    };
    backend.ensure_route_data(&route);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let entries = backend.read_state(|s| {
            let pr = s.repo("demo")?.pr_details.get(&4)?.pr.data.clone()?;
            Some(pr_timeline_entries(s, &pr))
        });
        if entries.is_some_and(|e| !e.is_empty()) {
            break;
        }
        if Instant::now() > deadline {
            return Err("fetched PR events never reached the timeline");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(backend.read_state(|s| {
        s.events_for(Some("demo"), PR_TIMELINE_EVENT_LIMIT)
            .is_some()
    }));
    Ok(())
}

#[test]
fn checks_view_keeps_loading_unavailable_and_empty_apart() {
    let ready = |data: Vec<CheckRun>| Loadable {
        data: Some(data),
        stale: false,
        ..Loadable::default()
    };
    assert_eq!(ChecksView::of(None), ChecksView::Loading);
    let loading = Loadable {
        loading: true,
        ..Loadable::default()
    };
    assert_eq!(ChecksView::of(Some(&loading)), ChecksView::Loading);
    let failed = Loadable::<Vec<CheckRun>> {
        error: Some("HTTP 500".into()),
        ..Loadable::default()
    };
    assert_eq!(
        ChecksView::of(Some(&failed)),
        ChecksView::Unavailable("HTTP 500")
    );
    let retrying = Loadable {
        loading: true,
        ..failed.clone()
    };
    assert_eq!(ChecksView::of(Some(&retrying)), ChecksView::Loading);
    let stale = Loadable {
        stale: true,
        ..ready(Vec::new())
    };
    assert_eq!(ChecksView::of(Some(&stale)), ChecksView::Ready(&[]));
    let reloading = Loadable {
        loading: true,
        ..stale.clone()
    };
    assert_eq!(ChecksView::of(Some(&reloading)), ChecksView::Ready(&[]));
    let failed_reload = Loadable {
        error: Some("HTTP 500".into()),
        ..ready(Vec::new())
    };
    assert_eq!(
        ChecksView::of(Some(&failed_reload)),
        ChecksView::Unavailable("HTTP 500")
    );
    let evidence = |view: ChecksView<'_>| view.evidence();
    assert_eq!(
        evidence(ChecksView::of(Some(&loading))),
        (Tone::Quiet, "loading checks…".to_owned())
    );
    assert_eq!(
        evidence(ChecksView::of(Some(&failed))),
        (Tone::Failed, "Checks unavailable".to_owned())
    );
    let empty = ready(Vec::new());
    assert_eq!(ChecksView::of(Some(&empty)).runs(), Some(&[][..]));
}

#[test]
fn content_links_respect_unsaved_and_pending_pr_editor_sheets() -> Result<(), &'static str> {
    let mut ui = UiState::new(Prefs::default(), LaunchOverrides::default());
    let list = Route::Prs {
        repo: "demo".into(),
        all: false,
    };
    ui.navigate(list.clone());
    let keys = PrDraftKeys::current(&ui).ok_or("PR list must give keys")?;
    ui.open_sheet(ActiveSheet::PullEditor);
    ui.set_draft(keys.head.clone(), "feature".into());

    assert!(!ui.release_sheet_for_navigation());
    assert_eq!(ui.sheet, Some(ActiveSheet::PullEditor));
    assert!(ui.confirm_close);
    assert_eq!(ui.route(), &list);
    assert!(!ui.release_sheet_for_navigation());
    assert!(!ui.confirm_close);

    ui.set_draft(keys.head.clone(), String::new());
    assert!(!ui.branch_draft_locked(&keys.base));
    ui.busy = Some(super::controller::BusyAction::PullSave);
    assert!(ui.branch_draft_locked(&keys.base));
    assert!(ui.branch_draft_locked(&keys.head));
    assert!(!ui.branch_draft_locked(&keys.title));
    assert!(!ui.release_sheet_for_navigation());
    assert_eq!(ui.sheet, Some(ActiveSheet::PullEditor));
    assert!(!ui.confirm_close);

    ui.busy = None;
    assert!(!ui.branch_draft_locked(&keys.base));
    assert!(ui.release_sheet_for_navigation());
    assert!(ui.sheet.is_none());
    assert!(ui.release_sheet_for_navigation());
    Ok(())
}
