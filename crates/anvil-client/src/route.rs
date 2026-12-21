//! Typed navigation routes, canonical URL parser/formatter, and browser-style history.
//!
//! Shared across Web WASM (`crates/anvil-web`), macOS GPUI (`crates/anvil-desktop`), and iOS.

use crate::http::{encode_path, encode_segment};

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

/// Every application view supported by Anvil Web UI, macOS Desktop, and iOS.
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

/// Result of parsing a browser URL pathname + query string + hash fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebRoute {
    /// A concrete application route.
    Known(Route),
    /// Bare `/:repo` URL that resolves to `Tree` when `browse` is supported, else `Prs`.
    RepoRoot { repo: String },
    /// Unrecognized URL path.
    NotFound { path: String },
}

impl WebRoute {
    /// Repository scoped by this route, if any.
    #[must_use]
    pub fn repo(&self) -> Option<&str> {
        match self {
            Self::Known(route) => route.repo(),
            Self::RepoRoot { repo } => Some(repo.as_str()),
            Self::NotFound { .. } => None,
        }
    }

    /// True if rendering this route depends on knowing server capabilities (`browse` / `stats` /
    /// `protection`) before choosing its view or redirect target.
    #[must_use]
    pub const fn needs_caps(&self) -> bool {
        match self {
            Self::RepoRoot { .. } => true,
            Self::Known(route) => route.needs_caps(),
            Self::NotFound { .. } => false,
        }
    }

    /// Resolves `RepoRoot` into a concrete [`Route`] once server capabilities are known.
    #[must_use]
    pub fn resolve(self, has_browse: bool) -> Option<Route> {
        match self {
            Self::Known(route) => Some(route),
            Self::RepoRoot { repo } => Some(Route::repo_home(repo, has_browse)),
            Self::NotFound { .. } => None,
        }
    }
}

impl Route {
    /// Default landing route for a repository (Code when browse is supported, else PRs).
    #[must_use]
    pub fn repo_home(repo: impl Into<String>, has_browse: bool) -> Self {
        let repo = repo.into();
        if has_browse {
            Self::Tree { repo, rest: None }
        } else {
            Self::Prs { repo, all: false }
        }
    }

    /// Builds a `Tree` route from `(repo, ref, optional path)`.
    #[must_use]
    pub fn tree(repo: impl Into<String>, git_ref: &str, path: &str) -> Self {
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

    /// Maps an internal [`crate::markdown::MdLinkTarget`] to a [`Route`].
    /// Returns `None` for external URLs and in-page fragments.
    #[must_use]
    pub fn from_md_link(target: &crate::markdown::MdLinkTarget) -> Option<Self> {
        match target {
            crate::markdown::MdLinkTarget::External(_)
            | crate::markdown::MdLinkTarget::Fragment(_) => None,
            crate::markdown::MdLinkTarget::Tree {
                repo,
                git_ref,
                path,
            } => Some(Self::tree(repo, git_ref, path)),
            crate::markdown::MdLinkTarget::Blob {
                repo,
                git_ref,
                path,
                line,
            } => Some(Self::blob(repo, git_ref, path, *line)),
            crate::markdown::MdLinkTarget::Issue { repo, number } => Some(Self::IssueDetail {
                repo: repo.clone(),
                number: *number,
            }),
            crate::markdown::MdLinkTarget::Commit { repo, sha } => Some(Self::Commit {
                repo: repo.clone(),
                sha: sha.clone(),
            }),
        }
    }

    /// Builds a `Blob` route from `(repo, ref, path, optional line anchor)`.
    #[must_use]
    pub fn blob(repo: impl Into<String>, git_ref: &str, path: &str, line: Option<u64>) -> Self {
        Self::Blob {
            repo: repo.into(),
            rest: format!("{git_ref}/{path}"),
            line,
        }
    }

    /// Repository name scoped by this route, if any.
    #[must_use]
    pub fn repo(&self) -> Option<&str> {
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

    /// True if rendering this route depends on optional server capabilities.
    #[must_use]
    pub const fn needs_caps(&self) -> bool {
        matches!(
            self,
            Self::Tree { .. }
                | Self::Blob { .. }
                | Self::Commits { .. }
                | Self::Commit { .. }
                | Self::Compare { .. }
                | Self::Branches { .. }
                | Self::Stats { .. }
                | Self::Settings { .. }
        )
    }

    /// Highlighted navigation tab corresponding to this route.
    #[must_use]
    pub const fn section(&self) -> Option<Section> {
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

    /// Human-readable page/window title matching Anvil Web UI.
    #[must_use]
    pub fn title(&self) -> String {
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

    /// Canonical relative URL href for this route.
    #[must_use]
    pub fn to_href(&self) -> String {
        match self {
            Self::Repos => "/".to_owned(),
            Self::Events => "/?view=events".to_owned(),
            Self::Tree { repo, rest } => optional_tail_href(repo, "tree", rest.as_deref()),
            Self::Blob { repo, rest, line } => {
                let base = format!("/{}/blob/{}", encode_segment(repo), encode_path_lossy(rest));
                line.map_or(base.clone(), |n| format!("{base}#L{n}"))
            }
            Self::Commits {
                repo,
                git_ref,
                skip,
            } => {
                let base = optional_tail_href(repo, "commits", git_ref.as_deref());
                if *skip > 0 {
                    format!("{base}?skip={skip}")
                } else {
                    base
                }
            }
            Self::Commit { repo, sha } => {
                format!("/{}/commit/{}", encode_segment(repo), encode_segment(sha))
            }
            Self::Compare {
                repo,
                base,
                head,
                three_dot,
            } => {
                let sep = if *three_dot { "..." } else { ".." };
                format!(
                    "/{}/compare/{}{sep}{}",
                    encode_segment(repo),
                    encode_path_lossy(base),
                    encode_path_lossy(head)
                )
            }
            Self::Branches { repo } => format!("/{}/branches", encode_segment(repo)),
            Self::Prs { repo, all } => list_href(repo, "pulls", *all),
            Self::PrDetail {
                repo,
                number,
                tab,
                target_comment,
            } => pr_detail_href(repo, *number, *tab, *target_comment),
            Self::Issues { repo, all } => list_href(repo, "issues", *all),
            Self::IssueNew { repo } => format!("/{}/issues/new", encode_segment(repo)),
            Self::IssueDetail { repo, number } => {
                format!("/{}/issues/{number}", encode_segment(repo))
            }
            Self::Search { repo, query } => search_href(repo.as_deref(), query),
            Self::Stats { repo, git_ref } => optional_tail_href(repo, "stats", git_ref.as_deref()),
            Self::Settings { repo } => format!("/{}/settings", encode_segment(repo)),
        }
    }
}

fn optional_tail_href(repo: &str, section: &str, tail: Option<&str>) -> String {
    let r = encode_segment(repo);
    match tail.filter(|s| !s.is_empty()) {
        Some(path) => format!("/{r}/{section}/{}", encode_path_lossy(path)),
        None => format!("/{r}/{section}"),
    }
}

fn list_href(repo: &str, section: &str, all: bool) -> String {
    let r = encode_segment(repo);
    if all {
        format!("/{r}/{section}?all=1")
    } else {
        format!("/{r}/{section}")
    }
}

fn pr_detail_href(repo: &str, number: u64, tab: PrTab, target_comment: Option<i64>) -> String {
    let r = encode_segment(repo);
    let suffix = match tab {
        PrTab::Conversation => "",
        PrTab::Files => "/files",
        PrTab::Checks => "/checks",
    };
    match target_comment {
        Some(cid) => format!("/{r}/pulls/{number}{suffix}#c{cid}"),
        None => format!("/{r}/pulls/{number}{suffix}"),
    }
}

fn search_href(repo: Option<&str>, query: &str) -> String {
    let q = encode_segment(query);
    match repo.filter(|s| !s.is_empty()) {
        Some(r) => {
            let enc = encode_segment(r);
            if query.is_empty() {
                format!("/{enc}/search")
            } else {
                format!("/{enc}/search?q={q}")
            }
        }
        None if query.is_empty() => "/?view=search".to_owned(),
        None => format!("/?view=search&q={q}"),
    }
}

/// Validates a repository path segment.
#[must_use]
pub fn valid_repo(name: &str) -> bool {
    !name.is_empty()
        && name != "@"
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
}

/// Extracts a clean fragment ID from `#foo` -> `Some("foo")`.
#[must_use]
pub fn hash_id(hash: &str) -> Option<String> {
    let trimmed = hash.strip_prefix('#').unwrap_or(hash);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Parses a URL pathname, query string (with or without leading `?`), and hash fragment into a
/// [`WebRoute`].
#[must_use]
pub fn parse_url(pathname: &str, search: &str, hash: &str) -> WebRoute {
    let trimmed = pathname.trim_matches('/');
    if trimmed.is_empty() {
        return parse_root_route(search);
    }

    let Some(parts) = decode_path_segments(trimmed) else {
        return WebRoute::NotFound {
            path: pathname.to_owned(),
        };
    };

    let Some(repo) = parts.first().cloned() else {
        return WebRoute::Known(Route::Repos);
    };
    if !valid_repo(&repo) {
        return WebRoute::NotFound {
            path: pathname.to_owned(),
        };
    }

    let Some(section) = parts.get(1).map(String::as_str) else {
        return WebRoute::RepoRoot { repo };
    };
    let tail = parts.get(2..).unwrap_or(&[]);
    parse_repo_section(repo, section, tail, search, hash, pathname)
}

fn parse_root_route(search: &str) -> WebRoute {
    match query_param(search, "view").as_deref() {
        Some("events") => WebRoute::Known(Route::Events),
        Some("search") => WebRoute::Known(Route::Search {
            repo: None,
            query: query_param(search, "q").unwrap_or_default(),
        }),
        _ => WebRoute::Known(Route::Repos),
    }
}

fn decode_path_segments(trimmed: &str) -> Option<Vec<String>> {
    trimmed
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|seg| percent_decode(seg, false))
        .collect()
}

fn parse_repo_section(
    repo: String,
    section: &str,
    tail: &[String],
    search: &str,
    hash: &str,
    pathname: &str,
) -> WebRoute {
    let all = query_param(search, "all").as_deref() == Some("1");
    let not_found = || WebRoute::NotFound {
        path: pathname.to_owned(),
    };
    match section {
        "tree" => WebRoute::Known(Route::Tree {
            repo,
            rest: (!tail.is_empty()).then(|| tail.join("/")),
        }),
        "blob" if !tail.is_empty() => WebRoute::Known(Route::Blob {
            repo,
            rest: tail.join("/"),
            line: parse_line_hash(hash),
        }),
        "commits" => WebRoute::Known(Route::Commits {
            repo,
            git_ref: (!tail.is_empty()).then(|| tail.join("/")),
            skip: query_param(search, "skip")
                .and_then(|raw| parse_non_negative_usize(&raw))
                .unwrap_or(0),
        }),
        "commit" => match tail {
            [sha] if !sha.is_empty() => WebRoute::Known(Route::Commit {
                repo,
                sha: sha.clone(),
            }),
            _ => not_found(),
        },
        "compare" if !tail.is_empty() => parse_compare_route(repo, &tail.join("/"), pathname),
        "branches" if tail.is_empty() => WebRoute::Known(Route::Branches { repo }),
        "pulls" => parse_pulls_route(repo, tail, all, hash, pathname),
        "issues" => parse_issues_route(repo, tail, all, pathname),
        "search" if tail.is_empty() => WebRoute::Known(Route::Search {
            repo: Some(repo),
            query: query_param(search, "q").unwrap_or_default(),
        }),
        "stats" => WebRoute::Known(Route::Stats {
            repo,
            git_ref: (!tail.is_empty()).then(|| tail.join("/")),
        }),
        "settings" if tail.is_empty() => WebRoute::Known(Route::Settings { repo }),
        _ => not_found(),
    }
}

fn parse_compare_route(repo: String, spec: &str, pathname: &str) -> WebRoute {
    match parse_compare_spec(spec) {
        Some((base, head, three_dot)) => WebRoute::Known(Route::Compare {
            repo,
            base,
            head,
            three_dot,
        }),
        None => WebRoute::NotFound {
            path: pathname.to_owned(),
        },
    }
}

fn parse_pulls_route(
    repo: String,
    tail: &[String],
    all: bool,
    hash: &str,
    pathname: &str,
) -> WebRoute {
    if tail.is_empty() {
        return WebRoute::Known(Route::Prs { repo, all });
    }
    if tail.len() > 2 {
        return WebRoute::NotFound {
            path: pathname.to_owned(),
        };
    }
    let Some(number) = tail.first().and_then(|s| parse_positive_u64(s)) else {
        return WebRoute::NotFound {
            path: pathname.to_owned(),
        };
    };
    let tab = match tail.get(1).map(String::as_str) {
        None => PrTab::Conversation,
        Some("files") => PrTab::Files,
        Some("checks") => PrTab::Checks,
        Some(_) => {
            return WebRoute::NotFound {
                path: pathname.to_owned(),
            };
        }
    };
    WebRoute::Known(Route::PrDetail {
        repo,
        number,
        tab,
        target_comment: parse_comment_hash(hash),
    })
}

fn parse_issues_route(repo: String, tail: &[String], all: bool, pathname: &str) -> WebRoute {
    match tail {
        [] => WebRoute::Known(Route::Issues { repo, all }),
        [single] if single == "new" => WebRoute::Known(Route::IssueNew { repo }),
        [raw] => parse_positive_u64(raw).map_or_else(
            || WebRoute::NotFound {
                path: pathname.to_owned(),
            },
            |number| WebRoute::Known(Route::IssueDetail { repo, number }),
        ),
        _ => WebRoute::NotFound {
            path: pathname.to_owned(),
        },
    }
}

/// Reads a single query parameter from a URL search string (`?a=1&b=2`).
#[must_use]
pub fn query_param(search: &str, key: &str) -> Option<String> {
    let body = search.strip_prefix('?').unwrap_or(search);
    if body.is_empty() {
        return None;
    }
    for pair in body.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_k, raw_v) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(raw_k, true).as_deref() == Some(key) {
            return percent_decode(raw_v, true);
        }
    }
    None
}

fn parse_positive_u64(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = raw.parse::<u64>().ok()?;
    (n > 0).then_some(n)
}

fn parse_non_negative_usize(raw: &str) -> Option<usize> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<usize>().ok()
}

fn parse_compare_spec(spec: &str) -> Option<(String, String, bool)> {
    let (base, head, three_dot) = if let Some((b, h)) = spec.split_once("...") {
        (b, h, true)
    } else if let Some((b, h)) = spec.split_once("..") {
        (b, h, false)
    } else {
        return None;
    };
    if base.is_empty() || head.is_empty() {
        return None;
    }
    Some((base.to_owned(), head.to_owned(), three_dot))
}

fn parse_line_hash(hash: &str) -> Option<u64> {
    let id = hash.strip_prefix('#').unwrap_or(hash);
    let num = id.strip_prefix('L')?;
    let first = num.split('-').next()?;
    parse_positive_u64(first)
}

fn parse_comment_hash(hash: &str) -> Option<i64> {
    let id = hash.strip_prefix('#').unwrap_or(hash);
    let num = id.strip_prefix('c')?;
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    num.parse::<i64>().ok()
}

fn encode_path_lossy(raw: &str) -> String {
    encode_path(raw).unwrap_or_else(|_| {
        raw.split('/')
            .filter(|s| !s.is_empty())
            .map(encode_segment)
            .collect::<Vec<_>>()
            .join("/")
    })
}

fn percent_decode(raw: &str, plus_as_space: bool) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hi = from_hex(*bytes.get(i + 1)?)?;
            let lo = from_hex(*bytes.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else if plus_as_space && b == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

const fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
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
    pub const fn new(initial: Route) -> Self {
        Self {
            current: initial,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    /// Current active route.
    #[must_use]
    pub const fn current(&self) -> &Route {
        &self.current
    }

    /// True if navigating back is possible.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// True if navigating forward is possible.
    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Navigates to `next`, pushing the previous route onto the back stack unless unchanged.
    pub fn push(&mut self, next: Route) -> bool {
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
    pub fn go_back(&mut self) -> bool {
        let Some(prev) = self.back.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.current, prev);
        self.forward.push(cur);
        true
    }

    /// Steps one entry forward.
    pub fn go_forward(&mut self) -> bool {
        let Some(next) = self.forward.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.current, next);
        self.back.push(cur);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_top_level_and_code_routes() {
        assert_eq!(parse_url("/", "", ""), WebRoute::Known(Route::Repos));
        assert_eq!(
            parse_url("/", "?view=events", ""),
            WebRoute::Known(Route::Events)
        );
        assert_eq!(
            parse_url("/", "?view=search&q=hello+world", ""),
            WebRoute::Known(Route::Search {
                repo: None,
                query: "hello world".into(),
            })
        );
        assert_eq!(
            parse_url("/anvil-ui", "", ""),
            WebRoute::RepoRoot {
                repo: "anvil-ui".into(),
            }
        );
        assert_eq!(
            parse_url("/anvil-ui/tree/drover/issue-59/crates/anvil-web", "", ""),
            WebRoute::Known(Route::Tree {
                repo: "anvil-ui".into(),
                rest: Some("drover/issue-59/crates/anvil-web".into()),
            })
        );
        assert_eq!(
            parse_url("/anvil-ui/blob/main/src/lib.rs", "", "#L42"),
            WebRoute::Known(Route::Blob {
                repo: "anvil-ui".into(),
                rest: "main/src/lib.rs".into(),
                line: Some(42),
            })
        );
        assert_eq!(
            parse_url("/anvil-ui/compare/staging...drover/issue-59", "", ""),
            WebRoute::Known(Route::Compare {
                repo: "anvil-ui".into(),
                base: "staging".into(),
                head: "drover/issue-59".into(),
                three_dot: true,
            })
        );
    }

    #[test]
    fn parses_pr_issue_and_invalid_routes() {
        assert_eq!(
            parse_url("/anvil-ui/pulls/59/files", "", "#c108"),
            WebRoute::Known(Route::PrDetail {
                repo: "anvil-ui".into(),
                number: 59,
                tab: PrTab::Files,
                target_comment: Some(108),
            })
        );
        assert_eq!(
            parse_url("/anvil-ui/issues/new", "", ""),
            WebRoute::Known(Route::IssueNew {
                repo: "anvil-ui".into(),
            })
        );
        assert_eq!(
            parse_url("/anvil-ui/issues/59", "", ""),
            WebRoute::Known(Route::IssueDetail {
                repo: "anvil-ui".into(),
                number: 59,
            })
        );
        assert_eq!(
            parse_url("/anvil-ui/stats/staging", "", ""),
            WebRoute::Known(Route::Stats {
                repo: "anvil-ui".into(),
                git_ref: Some("staging".into()),
            })
        );
        assert_eq!(
            parse_url("/anvil-ui/settings", "", ""),
            WebRoute::Known(Route::Settings {
                repo: "anvil-ui".into(),
            })
        );
        assert!(matches!(
            parse_url("/@/app.css", "", ""),
            WebRoute::NotFound { .. }
        ));
        assert!(matches!(
            parse_url("/anvil-ui/pulls/0", "", ""),
            WebRoute::NotFound { .. }
        ));
    }

    #[test]
    fn route_to_href_roundtrips_cleanly() {
        let samples = [
            Route::Repos,
            Route::Events,
            Route::Tree {
                repo: "anvil-ui".into(),
                rest: Some("main/crates/anvil-web".into()),
            },
            Route::Blob {
                repo: "anvil-ui".into(),
                rest: "main/Cargo.toml".into(),
                line: Some(12),
            },
            Route::Compare {
                repo: "anvil-ui".into(),
                base: "staging".into(),
                head: "drover/issue-59".into(),
                three_dot: true,
            },
            Route::PrDetail {
                repo: "anvil-ui".into(),
                number: 59,
                tab: PrTab::Checks,
                target_comment: None,
            },
            Route::Commits {
                repo: "anvil-ui".into(),
                git_ref: Some("staging".into()),
                skip: 50,
            },
            Route::Commits {
                repo: "anvil-ui".into(),
                git_ref: None,
                skip: 100,
            },
            Route::Search {
                repo: Some("anvil-ui".into()),
                query: "leptos".into(),
            },
        ];
        for route in samples {
            let href = route.to_href();
            let (before_hash, hash) = href.split_once('#').unwrap_or((&href, ""));
            let (path, search) = before_hash.split_once('?').unwrap_or((before_hash, ""));
            let parsed = parse_url(path, search, hash);
            assert_eq!(parsed, WebRoute::Known(route));
        }
    }

    #[test]
    fn commits_skip_roundtrips_and_sanitizes_invalid_offsets() {
        let first_page = Route::Commits {
            repo: "anvil-ui".into(),
            git_ref: Some("main".into()),
            skip: 0,
        };
        assert_eq!(first_page.to_href(), "/anvil-ui/commits/main");

        let second_page = Route::Commits {
            repo: "anvil-ui".into(),
            git_ref: Some("main".into()),
            skip: 50,
        };
        assert_eq!(second_page.to_href(), "/anvil-ui/commits/main?skip=50");
        assert_eq!(
            parse_url("/anvil-ui/commits/main", "?skip=50", ""),
            WebRoute::Known(second_page)
        );
        assert_eq!(
            parse_url("/anvil-ui/commits", "?skip=50", ""),
            WebRoute::Known(Route::Commits {
                repo: "anvil-ui".into(),
                git_ref: None,
                skip: 50,
            })
        );
        for bad in ["?skip=-5", "?skip=abc", "?skip="] {
            assert_eq!(
                parse_url("/anvil-ui/commits/main", bad, ""),
                WebRoute::Known(first_page.clone()),
                "bad skip query {bad} should default to 0"
            );
        }
    }
}
