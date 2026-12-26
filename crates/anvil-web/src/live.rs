use std::collections::BTreeMap;
use std::future::Future;
use std::rc::Rc;

use anvil_client::{
    Branch, Capabilities, ClientError, FailingPr, LiveRefresh, Loadable, Moved, RepoInfo,
    RunningLoads, SavedServer,
};
use leptos::prelude::*;
use leptos::task::{spawn_local, spawn_local_scoped_with_cancellation};
use tokio::sync::watch;

use crate::browser;
use crate::state::AppCtx;

const KEY_SAVED: &str = "anvil.saved";

#[derive(Clone)]
pub(crate) struct LiveState {
    live: LiveRefresh,
    loads: RunningLoads,
    known_caps: RwSignal<Option<Capabilities>>,
    repos_saved: RwSignal<bool>,
    pub(crate) defaults: RwSignal<BTreeMap<String, String>>,
    activity: RwSignal<BTreeMap<String, i64>>,
    failing_prs: RwSignal<Loadable<Vec<FailingPr>>>,
}

impl LiveState {
    pub(crate) fn new() -> Self {
        Self {
            live: LiveRefresh::default(),
            loads: RunningLoads::default(),
            known_caps: RwSignal::new(None),
            repos_saved: RwSignal::new(false),
            defaults: RwSignal::new(BTreeMap::new()),
            activity: RwSignal::new(BTreeMap::new()),
            failing_prs: RwSignal::new(Loadable::default()),
        }
    }
}

impl AppCtx {
    fn live(&self) -> LiveRefresh {
        self.live_state(|s| s.live.clone())
    }

    pub(crate) fn loads(&self) -> RunningLoads {
        self.live_state(|s| s.loads.clone())
    }

    fn known_caps(&self) -> RwSignal<Option<Capabilities>> {
        self.live_state(|s| s.known_caps)
    }

    /// True while the repository list is the last known one and the server has not answered yet.
    #[must_use]
    pub fn repos_saved(&self) -> RwSignal<bool> {
        self.live_state(|s| s.repos_saved)
    }

    /// The repository list, unless it is only the saved one.
    #[must_use]
    pub fn fresh_repos(&self) -> Option<Vec<RepoInfo>> {
        let saved = self.repos_saved().get_untracked();
        self.repos_cache.get_untracked().filter(|_| !saved)
    }

    /// Newest event per repository.
    #[must_use]
    pub fn activity(&self) -> RwSignal<BTreeMap<String, i64>> {
        self.live_state(|s| s.activity)
    }

    /// Pull requests with failed checks, as last loaded, so Repos shows them at once on the way back.
    #[must_use]
    pub fn failing_prs(&self) -> RwSignal<Loadable<Vec<FailingPr>>> {
        self.live_state(|s| s.failing_prs)
    }

    /// Loads data now and again on every refresh.
    pub fn live_resource<T, Fut>(&self, load: impl Fn() -> Fut + 'static) -> LocalResource<T>
    where
        T: 'static,
        Fut: Future<Output = T> + 'static,
    {
        self.counted_resource(self.tick, load)
    }

    /// Loads code now, and again only if `moved` finds on a refresh that its branch did, or if the last load failed. A check without an answer is repeated until the next refresh or until the screen closes.
    pub fn code_resource<T, Fut, Check>(
        &self,
        reload: RwSignal<u64>,
        load: impl Fn() -> Fut + 'static,
        moved: impl Fn(T) -> Check + 'static,
    ) -> LocalResource<Result<T, ClientError>>
    where
        T: Clone + 'static,
        Fut: Future<Output = Result<T, ClientError>> + 'static,
        Check: Future<Output = Moved> + 'static,
    {
        let ctx = *self;
        let data = self.counted_resource(reload, load);
        let mounted_at = self.tick.get_untracked();
        let moved = Rc::new(moved);
        Effect::new(move |_| {
            if ctx.tick.get() == mounted_at {
                return;
            }
            let Some(Ok(shown)) = data.get_untracked() else {
                bump(reload);
                return;
            };
            let (client, moved) = (ctx.client(), Rc::clone(&moved));
            spawn_local_scoped_with_cancellation(async move {
                let check = || {
                    let (running, asked) = (ctx.loads().begin(), moved(shown.clone()));
                    async move {
                        let answer = asked.await;
                        drop(running);
                        answer
                    }
                };
                if client.until_known(check).await {
                    bump(reload);
                }
            });
        });
        data
    }

    /// Branches for a ref picker, asked for now and after refreshes until the screen closes; neither the code nor a refresh waits for them, and a refresh never cuts a running request short.
    pub fn ref_choices(&self, repo: String) -> Signal<Vec<Branch>> {
        let ctx = *self;
        let branches = RwSignal::new(Vec::new());
        let ticks = watch::Sender::new(self.tick.get_untracked());
        let refreshes = ticks.subscribe();
        Effect::new(move |_| {
            let tick = ctx.tick.get();
            ticks.send_if_modified(|seen| std::mem::replace(seen, tick) != tick);
        });
        Effect::new(move |_| {
            let (client, repo, refreshes) = (ctx.client(), repo.clone(), refreshes.clone());
            spawn_local_scoped_with_cancellation(async move {
                let show = |latest: Vec<Branch>| {
                    ctx.learn_default(&repo, &latest);
                    replace(branches, latest);
                };
                client.follow_branches(&repo, refreshes, show).await;
            });
        });
        branches.into()
    }

    fn counted_resource<T, Fut>(
        &self,
        again: RwSignal<u64>,
        load: impl Fn() -> Fut + 'static,
    ) -> LocalResource<T>
    where
        T: 'static,
        Fut: Future<Output = T> + 'static,
    {
        let loads = self.loads();
        LocalResource::new(move || {
            again.track();
            let running = loads.begin();
            let loaded = load();
            async move {
                let value = loaded.await;
                drop(running);
                value
            }
        })
    }

    /// Records a stream tick; ticks that arrive close together share one refresh, which waits for running loads.
    pub fn refresh_soon(&self) {
        let ctx = *self;
        let live = self.live();
        spawn_local(async move {
            live.run(|| async move {
                ctx.loads().idle().await;
                ctx.bump_tick();
            })
            .await;
        });
    }

    /// Shows what an earlier visit saved for this server until fresh data arrives.
    pub fn restore_saved(&self, raw: Option<&str>) {
        let Some(saved) = raw.and_then(|raw| SavedServer::decode(raw, &self.client())) else {
            return;
        };
        if let Some(caps) = saved.capabilities() {
            self.known_caps().set(Some(caps.clone()));
            self.caps.set(caps);
            self.caps_ready.set(true);
        }
        self.repos_saved().set(saved.repos.is_some());
        self.repos_cache.set(saved.repos);
        self.activity().set(saved.activity);
    }

    /// Reads what [`Self::keep_saved`] stored.
    pub fn load_saved(&self) {
        self.restore_saved(browser::storage_get(true, KEY_SAVED).as_deref());
    }

    /// Text that lets the next visit show what is known now.
    #[must_use]
    pub fn saved_text(&self) -> Option<String> {
        self.known_caps().with_untracked(|support| {
            SavedServer::new(
                &self.client(),
                self.repos_cache.get_untracked(),
                self.activity().get_untracked(),
                support.as_ref(),
            )
            .encode()
        })
    }

    fn keep_saved(&self) {
        if let Some(text) = self.saved_text() {
            browser::storage_set(true, KEY_SAVED, &text);
        }
    }

    /// Takes a repository list that the server just sent.
    pub fn set_repos(&self, repos: Vec<RepoInfo>) {
        replace(self.repos_saved(), false);
        let defaults = repos
            .iter()
            .filter(|r| !r.default_branch.is_empty())
            .map(|r| (r.name.clone(), r.default_branch.clone()))
            .collect();
        replace(self.defaults(), defaults);
        if replace(self.repos_cache, Some(repos)) {
            self.keep_saved();
        }
    }

    /// Takes the newest event per repository that the server just sent.
    pub fn set_activity(&self, activity: BTreeMap<String, i64>) {
        if replace(self.activity(), activity) {
            self.keep_saved();
        }
    }

    /// Takes a finished capability check; what it left open stays as it was known.
    pub fn set_caps(&self, caps: Capabilities) {
        let next = if self.caps_ready.get_untracked() {
            caps.or_known(&self.caps.get_untracked())
        } else {
            caps
        };
        if next.is_settled() && replace(self.known_caps(), Some(next.clone())) {
            self.keep_saved();
        }
        replace(self.caps, next);
        replace(self.caps_ready, true);
    }
}

pub(crate) fn replace<T: PartialEq + Send + Sync + 'static>(signal: RwSignal<T>, next: T) -> bool {
    let changed = signal.with_untracked(|now| *now != next);
    if changed {
        signal.set(next);
    }
    changed
}

pub(crate) fn bump(reload: RwSignal<u64>) {
    let _gone = reload.try_update(|n| *n = n.wrapping_add(1)).is_none();
}

#[cfg(test)]
mod tests {
    use super::*;
    use anvil_client::{AnvilClient, ClientConfig};

    fn repo(name: &str) -> RepoInfo {
        RepoInfo {
            name: name.to_owned(),
            path: format!("/forge/{name}.git"),
            default_branch: "main".to_owned(),
            branches: Vec::new(),
            open_issues: 1,
            open_prs: 2,
        }
    }

    #[test]
    fn saved_list_shows_until_fresh_data_and_only_for_its_server() {
        Owner::new().with(|| {
            let before = AppCtx::init();
            assert_eq!(before.saved_text(), None);
            let caps = Capabilities::new(["browse".to_owned()], true);
            before.set_caps(caps.clone());
            before.set_repos(vec![repo("kept")]);
            before.set_activity(BTreeMap::from([("kept".to_owned(), 7)]));
            let saved = before.saved_text();
            assert!(saved.is_some());

            let ctx = AppCtx::init();
            ctx.restore_saved(saved.as_deref());
            assert!(ctx.repos_saved().get_untracked() && ctx.caps_ready.get_untracked());
            assert_eq!(ctx.repos_cache.get_untracked(), Some(vec![repo("kept")]));
            assert_eq!(ctx.activity().get_untracked().get("kept"), Some(&7));
            assert_eq!(ctx.caps.get_untracked(), caps);
            ctx.set_repos(vec![repo("fresh")]);
            assert!(!ctx.repos_saved().get_untracked());

            let elsewhere = AnvilClient::new(ClientConfig::new("http://127.0.0.1:9")).ok();
            let foreign = elsewhere.and_then(|client| {
                SavedServer::new(&client, Some(vec![repo("other")]), BTreeMap::new(), None).encode()
            });
            let other = AppCtx::init();
            other.restore_saved(foreign.as_deref());
            assert_eq!(other.repos_cache.get_untracked(), None);
            assert!(!other.repos_saved().get_untracked());
        });
    }

    #[test]
    fn an_open_question_never_erases_known_support() {
        Owner::new().with(|| {
            let ctx = AppCtx::init();
            ctx.set_caps(Capabilities::new(["browse".to_owned()], false));
            let mut unsure = Capabilities::default();
            unsure.settle("browse", None);
            ctx.set_caps(unsure);
            assert!(ctx.caps.get_untracked().supports_browse());
            let kept = ctx.saved_text();
            assert!(kept.is_some_and(|text| text.contains("browse")));
        });
    }
}
