use std::collections::BTreeMap;

use anvil_client::Branch;
use leptos::prelude::*;

use crate::live::{bump, replace};
use crate::state::AppCtx;

impl AppCtx {
    /// Default branch per repository, as the server last confirmed it; never from the saved list.
    #[must_use]
    pub fn defaults(&self) -> RwSignal<BTreeMap<String, String>> {
        self.live_state(|s| s.defaults)
    }

    /// Default branch to open code with at once: the confirmed one, else the one an earlier visit saved, which [`Self::follow_default`] corrects.
    #[must_use]
    pub fn known_default(&self, repo: &str) -> Option<String> {
        let confirmed = self.defaults().with_untracked(|d| d.get(repo).cloned());
        confirmed.or_else(|| {
            self.repos_cache.with_untracked(|list| {
                let info = list.as_ref()?.iter().find(|r| r.name == repo)?;
                (!info.default_branch.is_empty()).then(|| info.default_branch.clone())
            })
        })
    }

    /// Resolves a repository's default branch lazily (preserving `anvil-ui#52`): what the server confirmed before -> `list_branches(repo)` -> `list_repos()` -> the saved list -> `"main"`.
    pub async fn resolve_default_branch(&self, repo: &str) -> String {
        let confirmed = || self.defaults().with_untracked(|d| d.get(repo).cloned());
        if let Some(branch) = confirmed() {
            return branch;
        }
        let client = self.client();
        if let Ok(branches) = client.list_branches(repo).await {
            self.learn_default(repo, &branches);
            if let Some(def) = branches.iter().find(|b| b.default).or(branches.first()) {
                return def.name.clone();
            }
        }
        if let Ok(repos) = client.list_repos().await {
            self.set_repos(repos);
        }
        confirmed()
            .or_else(|| self.known_default(repo))
            .unwrap_or_else(|| "main".to_owned())
    }

    /// Reloads a screen of the default branch once the server names another one than the returned value, which each load sets to the branch it shows.
    pub fn follow_default(
        &self,
        reload: RwSignal<u64>,
        repo: String,
    ) -> StoredValue<Option<String>> {
        let defaults = self.defaults();
        let shown = StoredValue::new(None);
        Effect::new(move |_| {
            let confirmed = defaults.with(|known| known.get(&repo).cloned());
            let opened: Option<String> = shown.get_value();
            if confirmed.is_some() && opened.is_some() && confirmed != opened {
                bump(reload);
            }
        });
        shown
    }

    /// Takes the default branch out of a branch list that the server just sent.
    pub fn learn_default(&self, repo: &str, branches: &[Branch]) {
        if let Some(branch) = branches.iter().find(|b| b.default) {
            let mut known = self.defaults().get_untracked();
            known.insert(repo.to_owned(), branch.name.clone());
            replace(self.defaults(), known);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anvil_client::RepoInfo;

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
    fn a_saved_default_branch_opens_code_but_is_never_confirmed() {
        Owner::new().with(|| {
            let before = AppCtx::init();
            before.set_repos(vec![repo("kept")]);
            assert!(before.fresh_repos().is_some());

            let ctx = AppCtx::init();
            ctx.restore_saved(before.saved_text().as_deref());
            assert_eq!(ctx.known_default("kept").as_deref(), Some("main"));
            assert!(ctx.defaults().get_untracked().is_empty());
            assert_eq!(ctx.fresh_repos(), None);

            let branch = |name: &str, default| Branch {
                name: name.to_owned(),
                sha: "1".repeat(40),
                default,
                ahead: 0,
                behind: 0,
                summary: String::new(),
                author: String::new(),
                timestamp: 0,
            };
            ctx.learn_default("kept", &[branch("main", false), branch("next", true)]);
            assert_eq!(ctx.known_default("kept").as_deref(), Some("next"));
            ctx.set_repos(vec![repo("kept")]);
            assert_eq!(ctx.known_default("kept").as_deref(), Some("main"));
        });
    }
}
