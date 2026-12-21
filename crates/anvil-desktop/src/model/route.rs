//! Typed navigation routes and browser-like back/forward history.

/// Active sub-tab on a Pull Request detail view (`1`, `2`, `3` shortcuts).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PrTab {
    #[default]
    Conversation,
    Files,
    Checks,
}

/// Top-level navigation section highlighted in the tab bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Repos,
    Events,
    Code,
    Prs,
    Issues,
    Commits,
    Branches,
    Stats,
    Settings,
}

/// Every view supported by Anvil Web UI and `anvil-desktop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Repos,
    Events,
    Tree {
        repo: String,
        rest: Option<String>,
    },
    Blob {
        repo: String,
        rest: String,
        line: Option<u64>,
    },
    Commits {
        repo: String,
        git_ref: Option<String>,
        skip: usize,
    },
    Commit {
        repo: String,
        sha: String,
    },
    Compare {
        repo: String,
        base: String,
        head: String,
        three_dot: bool,
    },
    Branches {
        repo: String,
    },
    Prs {
        repo: String,
        all: bool,
    },
    PrDetail {
        repo: String,
        number: u64,
        tab: PrTab,
        target_comment: Option<i64>,
    },
    Issues {
        repo: String,
        all: bool,
    },
    IssueNew {
        repo: String,
    },
    IssueDetail {
        repo: String,
        number: u64,
    },
    Search {
        repo: Option<String>,
        query: String,
    },
    Stats {
        repo: String,
        git_ref: Option<String>,
    },
    Settings {
        repo: String,
    },
}

impl Route {
    /// Default landing route for a repository (Code when browse is supported, else PRs).
    #[must_use]
    pub(crate) fn repo_home(repo: impl Into<String>, has_browse: bool) -> Self {
        let repo = repo.into();
        if has_browse {
            Self::Tree { repo, rest: None }
        } else {
            Self::Prs { repo, all: false }
        }
    }

    /// Builds a `Tree` route from `(repo, ref, optional path)`.
    #[must_use]
    pub(crate) fn tree(repo: impl Into<String>, git_ref: &str, path: &str) -> Self {
        let rest = if git_ref.is_empty() {
            None
        } else if path.is_empty() {
            Some(git_ref.to_owned())
        } else {
            Some(format!("{git_ref}/{path}"))
        };
        Self::Tree {
            repo: repo.into(),
            rest,
        }
    }

    /// Builds a `Blob` route from `(repo, ref, path, optional line anchor)`.
    #[must_use]
    pub(crate) fn blob(
        repo: impl Into<String>,
        git_ref: &str,
        path: &str,
        line: Option<u64>,
    ) -> Self {
        Self::Blob {
            repo: repo.into(),
            rest: format!("{git_ref}/{path}"),
            line,
        }
    }

    /// Maps an internal [`anvil_client::MdLinkTarget`] to a desktop [`Route`].
    /// Returns `None` for external URLs.
    #[must_use]
    pub(crate) fn from_md_link(target: &anvil_client::MdLinkTarget) -> Option<Self> {
        match target {
            anvil_client::MdLinkTarget::External(_) => None,
            anvil_client::MdLinkTarget::Tree {
                repo,
                git_ref,
                path,
            } => Some(Self::tree(repo, git_ref, path)),
            anvil_client::MdLinkTarget::Blob {
                repo,
                git_ref,
                path,
                line,
            } => Some(Self::blob(repo, git_ref, path, *line)),
            anvil_client::MdLinkTarget::Issue { repo, number } => Some(Self::IssueDetail {
                repo: repo.clone(),
                number: *number,
            }),
            anvil_client::MdLinkTarget::Commit { repo, sha } => Some(Self::Commit {
                repo: repo.clone(),
                sha: sha.clone(),
            }),
        }
    }

    /// Repository name scoped by this route, if any.
    #[must_use]
    pub(crate) fn repo(&self) -> Option<&str> {
        match self {
            Self::Repos | Self::Events => None,
            Self::Search { repo, .. } => repo.as_deref(),
            Self::Tree { repo, .. }
            | Self::Blob { repo, .. }
            | Self::Commits { repo, .. }
            | Self::Commit { repo, .. }
            | Self::Compare { repo, .. }
            | Self::Branches { repo }
            | Self::Prs { repo, .. }
            | Self::PrDetail { repo, .. }
            | Self::Issues { repo, .. }
            | Self::IssueNew { repo }
            | Self::IssueDetail { repo, .. }
            | Self::Stats { repo, .. }
            | Self::Settings { repo } => Some(repo.as_str()),
        }
    }

    /// Highlighted navigation tab corresponding to this route.
    #[must_use]
    pub(crate) const fn section(&self) -> Option<Section> {
        match self {
            Self::Repos => Some(Section::Repos),
            Self::Events => Some(Section::Events),
            Self::Tree { .. } | Self::Blob { .. } => Some(Section::Code),
            Self::Prs { .. } | Self::PrDetail { .. } => Some(Section::Prs),
            Self::Issues { .. } | Self::IssueNew { .. } | Self::IssueDetail { .. } => {
                Some(Section::Issues)
            }
            Self::Commits { .. } | Self::Commit { .. } | Self::Compare { .. } => {
                Some(Section::Commits)
            }
            Self::Branches { .. } => Some(Section::Branches),
            Self::Stats { .. } => Some(Section::Stats),
            Self::Settings { .. } => Some(Section::Settings),
            Self::Search { .. } => None,
        }
    }

    /// Human-readable window title matching the Web UI.
    #[must_use]
    pub(crate) fn title(&self) -> String {
        match self {
            Self::Repos => "anvil · repos".to_owned(),
            Self::Events => "anvil · events".to_owned(),
            Self::Tree { repo, .. } => format!("{repo} · code"),
            Self::Blob { repo, rest, .. } => format!("{repo} · {rest}"),
            Self::Commits { repo, .. } => format!("{repo} · commits"),
            Self::Commit { repo, sha } => {
                let short: String = sha.chars().take(7).collect();
                format!("{repo} · {short}")
            }
            Self::Compare {
                repo,
                base,
                head,
                three_dot,
            } => {
                let sep = if *three_dot { "..." } else { ".." };
                format!("{repo} · {base}{sep}{head}")
            }
            Self::Branches { repo } => format!("{repo} · branches"),
            Self::Prs { repo, .. } => format!("{repo} · prs"),
            Self::PrDetail { repo, number, .. } => format!("{repo} · PR #{number}"),
            Self::Issues { repo, .. } => format!("{repo} · issues"),
            Self::IssueNew { repo } => format!("{repo} · new issue"),
            Self::IssueDetail { repo, number } => format!("{repo} · #{number}"),
            Self::Search { query, .. } if query.trim().is_empty() => "anvil · search".to_owned(),
            Self::Search { query, .. } => format!("search: {}", query.trim()),
            Self::Stats { repo, .. } => format!("{repo} · stats"),
            Self::Settings { repo } => format!("{repo} · settings"),
        }
    }
}

/// Bounded browser-style navigation stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavHistory {
    current: Route,
    back: Vec<Route>,
    forward: Vec<Route>,
}

const MAX_HISTORY: usize = 128;

impl Default for NavHistory {
    fn default() -> Self {
        Self::new(Route::Repos)
    }
}

impl NavHistory {
    /// Creates a history starting at `initial`.
    #[must_use]
    pub(crate) const fn new(initial: Route) -> Self {
        Self {
            current: initial,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    /// Current active route.
    #[must_use]
    pub(crate) const fn current(&self) -> &Route {
        &self.current
    }

    /// True if navigating back is possible.
    #[must_use]
    pub(crate) fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// True if navigating forward is possible.
    #[must_use]
    pub(crate) fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Navigates to `next`, pushing the previous route onto the back stack unless unchanged.
    pub(crate) fn push(&mut self, next: Route) -> bool {
        if self.current == next {
            return false;
        }
        let prev = std::mem::replace(&mut self.current, next);
        self.back.push(prev);
        if self.back.len() > MAX_HISTORY {
            self.back.remove(0);
        }
        self.forward.clear();
        true
    }

    /// Steps one entry backward.
    pub(crate) fn go_back(&mut self) -> bool {
        let Some(prev) = self.back.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.current, prev);
        self.forward.push(cur);
        true
    }

    /// Steps one entry forward.
    pub(crate) fn go_forward(&mut self) -> bool {
        let Some(next) = self.forward.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.current, next);
        self.back.push(cur);
        true
    }
}
