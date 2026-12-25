use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::error::ClientError;
use crate::helpers::is_protected_base;
use crate::http::AnvilClient;
use crate::models::{CheckClass, CheckRun, Compare, FileStat};
use crate::presentation::{check_tone, pull_state};
use crate::state::BoundedCache;

const KNOWN_ANSWERS: usize = 256;

type Answers = BoundedCache<[String; 3], bool>;

pub(crate) fn reviewed_check(base: &str) -> Option<&'static str> {
    (!is_protected_base(base)).then_some("drover/checks")
}

/// A pull request as a list shows it, with the checks of its head commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownPull {
    pub number: u64,
    pub base_branch: String,
    pub head_sha: String,
    pub state: String,
    pub draft: bool,
    pub runs: Vec<CheckRun>,
}

impl ShownPull {
    fn is_ready(&self) -> bool {
        pull_state(&self.state, self.draft) == "open"
            && check_tone(Some(&self.runs)) == CheckClass::Ok
            && reviewed_check(&self.base_branch).is_none_or(|name| self.passes(name))
    }

    fn passes(&self, name: &str) -> bool {
        let run = self.runs.iter().find(|run| run.name == name);
        run.is_some_and(|run| run.state == "pass")
    }
}

/// Decides which rows of a list may offer Merge. A conflict answer is kept for the two commits it compared.
#[derive(Debug)]
pub struct MergeOffers {
    client: AnvilClient,
    known: Mutex<Answers>,
}

impl MergeOffers {
    /// Creates offers for the server of `client`, with nothing known yet.
    #[must_use]
    pub const fn new(client: AnvilClient) -> Self {
        Self {
            client,
            known: Mutex::new(BoundedCache::with_cap(KNOWN_ANSWERS)),
        }
    }

    /// Numbers of the `pulls` that may offer Merge at the commit they show. Anything the server cannot confirm is left out.
    pub async fn among(&self, repo: &str, pulls: &[ShownPull]) -> Vec<u64> {
        let mut ready: Vec<&ShownPull> = pulls.iter().filter(|pr| pr.is_ready()).collect();
        if ready.is_empty() {
            return Vec::new();
        }
        match self.client.get_protection(repo).await {
            Ok(rules) => {
                ready.retain(|pr| rules.require_checks.iter().all(|name| pr.passes(name)));
            }
            Err(err) if err.is_not_found() => {}
            Err(_) => return Vec::new(),
        }
        let mut tips = BTreeMap::new();
        let mut offered = Vec::new();
        for pr in ready {
            if let Entry::Vacant(slot) = tips.entry(pr.base_branch.as_str()) {
                let log = self.client.list_commits(repo, &pr.base_branch, 0, 1).await;
                slot.insert(log.ok().map(|log| log.commit));
            }
            if let Some(Some(tip)) = tips.get(pr.base_branch.as_str())
                && self.merges_cleanly(repo, tip, &pr.head_sha).await
            {
                offered.push(pr.number);
            }
        }
        offered
    }

    async fn merges_cleanly(&self, repo: &str, base: &str, head: &str) -> bool {
        let key = [repo, base, head].map(str::to_owned);
        let known = self.known().get(&key).copied();
        if let Some(clean) = known {
            return clean;
        }
        let Ok(clean) = self.compare_sides(repo, base, head).await else {
            return false;
        };
        *self.known().get_or_insert_with(key, || clean, |_| false)
    }

    fn known(&self) -> MutexGuard<'_, Answers> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn compare_sides(&self, repo: &str, base: &str, head: &str) -> Result<bool, ClientError> {
        let ours = self.client.compare(repo, base, head, true).await?;
        if ours.behind_by == 0 {
            return Ok(true);
        }
        if !is_complete(&ours) {
            return Ok(false);
        }
        let theirs = self.client.compare(repo, head, base, true).await?;
        Ok(is_complete(&theirs) && changed_apart(&ours.files, &theirs.files))
    }
}

fn is_complete(side: &Compare) -> bool {
    !side.diff_truncated && side.files.iter().all(|file| file.old_path.is_none())
}

fn changed_apart(ours: &[FileStat], theirs: &[FileStat]) -> bool {
    !ours
        .iter()
        .any(|a| theirs.iter().any(|b| overlap(&a.path, &b.path)))
}

fn overlap(a: &str, b: &str) -> bool {
    let inside = |path: &str, dir: &str| {
        path.strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    inside(a, b) || inside(b, a)
}
