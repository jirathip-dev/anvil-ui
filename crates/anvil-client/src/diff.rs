//! Unified diff parser, intra-line emphasis highlighter, split-view row pairing,
//! and inline PR comment anchoring.
//!
//! Mirrors `dist/@/lib/diff.js` and `dist/@/lib/comments.js` so native GPUI and `SwiftUI` diff views
//! render identically to the Web UI without duplicating diff parsing logic.

use std::collections::BTreeMap;

use crate::models::{DiffSide, IssueComment, LineAnchor};

/// Change status of a single file in a unified diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffFileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Mode,
}

/// Kind of a single line inside a diff hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Add,
    Del,
    NoNewline,
}

/// Half-open Unicode scalar (`char`) range `[start, end)` highlighting the changed middle of a paired line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmphasisSpan {
    pub start: u64,
    pub end: u64,
}

/// Single line inside a parsed diff hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
    pub old_line: Option<u64>,
    pub new_line: Option<u64>,
    pub emphasis: Option<EmphasisSpan>,
}

/// One `@@ -o,c +n,c @@` hunk inside a diff file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    pub header: String,
    pub old_start: u64,
    pub new_start: u64,
    pub section: String,
    pub lines: Vec<DiffLine>,
}

/// One file section parsed from a unified diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffFile {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub path: String,
    pub status: DiffFileStatus,
    pub binary: bool,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
    pub hunks: Vec<DiffHunk>,
    pub additions: u64,
    pub deletions: u64,
}

/// One row of a side-by-side split diff view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitRow {
    pub left: Option<DiffLine>,
    pub right: Option<DiffLine>,
    pub meta: Option<String>,
}

/// Parses a unified diff (git diff output) into structured files, hunks, numbered lines,
/// and intra-line emphasis spans.
#[must_use]
pub fn parse_diff(text: &str) -> Vec<DiffFile> {
    let mut state = ParseState::default();
    let mut raw_lines: Vec<&str> = text.split('\n').collect();
    if raw_lines.last().copied() == Some("") {
        raw_lines.pop();
    }
    for raw in raw_lines {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        state.step(line);
    }
    state.finish()
}

/// Computes side-by-side split-view rows for one diff hunk.
#[must_use]
pub fn split_rows(hunk: &DiffHunk) -> Vec<SplitRow> {
    let mut rows = Vec::new();
    let mut idx = 0;
    while let Some(line) = hunk.lines.get(idx) {
        match line.kind {
            DiffLineKind::Context => {
                rows.push(SplitRow {
                    left: Some(line.clone()),
                    right: Some(line.clone()),
                    meta: None,
                });
                idx += 1;
            }
            DiffLineKind::NoNewline => {
                rows.push(SplitRow {
                    left: None,
                    right: None,
                    meta: Some(line.text.clone()),
                });
                idx += 1;
            }
            DiffLineKind::Del | DiffLineKind::Add => {
                idx = push_change_block(&hunk.lines, idx, &mut rows);
            }
        }
    }
    rows
}

/// Total additions and deletions across parsed diff files.
#[must_use]
pub fn diff_totals(files: &[DiffFile]) -> (u64, u64) {
    files.iter().fold((0, 0), |(add, del), file| {
        (
            add.saturating_add(file.additions),
            del.saturating_add(file.deletions),
        )
    })
}

/// Total diff lines across all hunks of a file.
#[must_use]
pub fn file_line_count(file: &DiffFile) -> u64 {
    file.hunks.iter().fold(0u64, |acc, h| {
        acc.saturating_add(u64::try_from(h.lines.len()).unwrap_or(u64::MAX))
    })
}

/// Computes the inline PR comment anchor for a parsed diff line (`None` for `\ No newline` markers).
#[must_use]
pub fn anchor_of(path: &str, line: &DiffLine) -> Option<LineAnchor> {
    if path.is_empty() {
        return None;
    }
    match line.kind {
        DiffLineKind::Del => line.old_line.filter(|&n| n > 0).map(|n| LineAnchor {
            file_path: path.to_owned(),
            line: n,
            side: DiffSide::Old,
        }),
        DiffLineKind::Add | DiffLineKind::Context => {
            line.new_line.filter(|&n| n > 0).map(|n| LineAnchor {
                file_path: path.to_owned(),
                line: n,
                side: DiffSide::New,
            })
        }
        DiffLineKind::NoNewline => None,
    }
}

/// Groups inline PR comments by [`LineAnchor::line_key`], sorted oldest first (`created_at`, then `id`).
#[must_use]
pub fn group_inline_comments(comments: &[IssueComment]) -> BTreeMap<String, Vec<IssueComment>> {
    let mut grouped: BTreeMap<String, Vec<IssueComment>> = BTreeMap::new();
    for comment in comments {
        if let Some(anchor) = comment.anchor() {
            grouped
                .entry(anchor.line_key())
                .or_default()
                .push(comment.clone());
        }
    }
    for list in grouped.values_mut() {
        list.sort_by_key(|c| (c.created_at, c.id));
    }
    grouped
}

/// Computes the changed middle span `[start, end)` in Unicode scalar indices for a deleted/added line pair.
///
/// Returns `(None, None)` when the lines share neither prefix nor suffix, or when more than 70% changed.
#[must_use]
pub fn emphasis(old: &str, new: &str) -> (Option<EmphasisSpan>, Option<EmphasisSpan>) {
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let min_len = a.len().min(b.len());
    let mut prefix = 0;
    while prefix < min_len && a.get(prefix) == b.get(prefix) {
        prefix += 1;
    }
    let mut suffix = 0;
    let remaining = min_len.saturating_sub(prefix);
    while suffix < remaining && a.get(a.len() - 1 - suffix) == b.get(b.len() - 1 - suffix) {
        suffix += 1;
    }
    let a_end = a.len().saturating_sub(suffix);
    let b_end = b.len().saturating_sub(suffix);
    let changed = a_end
        .saturating_sub(prefix)
        .max(b_end.saturating_sub(prefix));
    let max_len = a.len().max(b.len());
    // Avoid floating point: `changed > 0.7 * max_len` <=> `changed * 10 > max_len * 7`.
    if prefix + suffix == 0 || changed.saturating_mul(10) > max_len.saturating_mul(7) {
        return (None, None);
    }
    let span_a = make_span(prefix, a_end);
    let span_b = make_span(prefix, b_end);
    (span_a, span_b)
}

fn make_span(start: usize, end: usize) -> Option<EmphasisSpan> {
    if end > start {
        Some(EmphasisSpan {
            start: u64::try_from(start).unwrap_or(u64::MAX),
            end: u64::try_from(end).unwrap_or(u64::MAX),
        })
    } else {
        None
    }
}

fn push_change_block(lines: &[DiffLine], mut idx: usize, rows: &mut Vec<SplitRow>) -> usize {
    let mut dels = Vec::new();
    let mut adds = Vec::new();
    let mut metas = Vec::new();
    while let Some(line) = lines.get(idx)
        && line.kind == DiffLineKind::Del
    {
        dels.push(line.clone());
        idx += 1;
    }
    while let Some(line) = lines.get(idx)
        && line.kind == DiffLineKind::NoNewline
    {
        metas.push(line.text.clone());
        idx += 1;
    }
    while let Some(line) = lines.get(idx)
        && line.kind == DiffLineKind::Add
    {
        adds.push(line.clone());
        idx += 1;
    }
    let pair_count = dels.len().max(adds.len());
    for pos in 0..pair_count {
        rows.push(SplitRow {
            left: dels.get(pos).cloned(),
            right: adds.get(pos).cloned(),
            meta: None,
        });
    }
    for meta in metas {
        rows.push(SplitRow {
            left: None,
            right: None,
            meta: Some(meta),
        });
    }
    idx
}

#[derive(Default)]
struct ParseState {
    files: Vec<DiffFile>,
    prefixed: Option<bool>,
    old_line: u64,
    new_line: u64,
    left_old: u64,
    left_new: u64,
}

impl ParseState {
    fn step(&mut self, line: &str) {
        if self.in_hunk() && self.consume_hunk_line(line) {
            return;
        }
        if self.has_active_hunk()
            && let Some(rest) = line.strip_prefix('\\')
        {
            if let Some(hunk) = self.current_hunk_mut() {
                hunk.lines.push(DiffLine {
                    kind: DiffLineKind::NoNewline,
                    text: rest.trim().to_owned(),
                    old_line: None,
                    new_line: None,
                    emphasis: None,
                });
            }
            return;
        }
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let (old_path, new_path, prefixed) = parse_git_paths(rest);
            self.files
                .push(new_diff_file(Some(old_path), Some(new_path)));
            self.prefixed = prefixed;
            self.left_old = 0;
            self.left_new = 0;
            return;
        }
        if self.files.is_empty() {
            if line.starts_with("--- ") {
                self.files.push(new_diff_file(None, None));
                self.prefixed = None;
            } else {
                return;
            }
        }
        if let Some(hunk) = parse_hunk_header(line) {
            self.old_line = hunk.old_start;
            self.new_line = hunk.new_start;
            self.left_old = hunk.old_count;
            self.left_new = hunk.new_count;
            if let Some(file) = self.files.last_mut() {
                file.hunks.push(DiffHunk {
                    header: line.to_owned(),
                    old_start: hunk.old_start,
                    new_start: hunk.new_start,
                    section: hunk.section,
                    lines: Vec::new(),
                });
            }
            return;
        }
        self.apply_header_line(line);
    }

    fn in_hunk(&self) -> bool {
        self.has_active_hunk() && (self.left_old > 0 || self.left_new > 0)
    }

    fn has_active_hunk(&self) -> bool {
        self.files.last().is_some_and(|f| !f.hunks.is_empty())
    }

    fn current_hunk_mut(&mut self) -> Option<&mut DiffHunk> {
        self.files.last_mut()?.hunks.last_mut()
    }

    fn consume_hunk_line(&mut self, line: &str) -> bool {
        let Some(first) = line.chars().next() else {
            // Blank line inside a hunk counts as an empty context line.
            self.push_context("");
            return true;
        };
        let rest = line.get(first.len_utf8()..).unwrap_or("");
        match first {
            '+' => {
                let n = self.new_line;
                self.new_line = self.new_line.saturating_add(1);
                self.left_new = self.left_new.saturating_sub(1);
                if let Some(file) = self.files.last_mut() {
                    file.additions = file.additions.saturating_add(1);
                    if let Some(hunk) = file.hunks.last_mut() {
                        hunk.lines.push(DiffLine {
                            kind: DiffLineKind::Add,
                            text: rest.to_owned(),
                            old_line: None,
                            new_line: Some(n),
                            emphasis: None,
                        });
                    }
                }
                true
            }
            '-' => {
                let o = self.old_line;
                self.old_line = self.old_line.saturating_add(1);
                self.left_old = self.left_old.saturating_sub(1);
                if let Some(file) = self.files.last_mut() {
                    file.deletions = file.deletions.saturating_add(1);
                    if let Some(hunk) = file.hunks.last_mut() {
                        hunk.lines.push(DiffLine {
                            kind: DiffLineKind::Del,
                            text: rest.to_owned(),
                            old_line: Some(o),
                            new_line: None,
                            emphasis: None,
                        });
                    }
                }
                true
            }
            ' ' => {
                self.push_context(rest);
                true
            }
            '\\' => {
                if let Some(hunk) = self.current_hunk_mut() {
                    hunk.lines.push(DiffLine {
                        kind: DiffLineKind::NoNewline,
                        text: rest.trim().to_owned(),
                        old_line: None,
                        new_line: None,
                        emphasis: None,
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn push_context(&mut self, text: &str) {
        let o = self.old_line;
        let n = self.new_line;
        self.old_line = self.old_line.saturating_add(1);
        self.new_line = self.new_line.saturating_add(1);
        self.left_old = self.left_old.saturating_sub(1);
        self.left_new = self.left_new.saturating_sub(1);
        if let Some(hunk) = self.current_hunk_mut() {
            hunk.lines.push(DiffLine {
                kind: DiffLineKind::Context,
                text: text.to_owned(),
                old_line: Some(o),
                new_line: Some(n),
                emphasis: None,
            });
        }
    }

    fn apply_header_line(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix("--- ") {
            if self.has_active_hunk() {
                self.files.push(new_diff_file(None, None));
                self.prefixed = None;
                self.left_old = 0;
                self.left_new = 0;
            }
            let old_path = strip_side(rest, 'a', self.prefixed);
            if let Some(file) = self.files.last_mut() {
                if old_path.is_none() {
                    file.status = DiffFileStatus::Added;
                }
                file.old_path = old_path;
            }
            return;
        }
        let prefixed = self.prefixed;
        let Some(file) = self.files.last_mut() else {
            return;
        };
        if let Some(rest) = line.strip_prefix("+++ ") {
            file.new_path = strip_side(rest, 'b', prefixed);
            if file.new_path.is_none() {
                file.status = DiffFileStatus::Deleted;
            }
        } else if let Some(mode) = line.strip_prefix("new file mode ") {
            file.status = DiffFileStatus::Added;
            file.new_mode = Some(mode.to_owned());
        } else if let Some(mode) = line.strip_prefix("deleted file mode ") {
            file.status = DiffFileStatus::Deleted;
            file.old_mode = Some(mode.to_owned());
        } else if let Some(mode) = line.strip_prefix("old mode ") {
            file.old_mode = Some(mode.to_owned());
        } else if let Some(mode) = line.strip_prefix("new mode ") {
            file.new_mode = Some(mode.to_owned());
        } else if let Some(path) = line.strip_prefix("rename from ") {
            file.old_path = Some(unquote_git_path(path));
            file.status = DiffFileStatus::Renamed;
        } else if let Some(path) = line.strip_prefix("rename to ") {
            file.new_path = Some(unquote_git_path(path));
            file.status = DiffFileStatus::Renamed;
        } else if let Some(path) = line.strip_prefix("copy from ") {
            file.old_path = Some(unquote_git_path(path));
            file.status = DiffFileStatus::Copied;
        } else if let Some(path) = line.strip_prefix("copy to ") {
            file.new_path = Some(unquote_git_path(path));
            file.status = DiffFileStatus::Copied;
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            file.binary = true;
        }
    }

    fn finish(mut self) -> Vec<DiffFile> {
        for file in &mut self.files {
            file.path = file
                .new_path
                .clone()
                .or_else(|| file.old_path.clone())
                .unwrap_or_default();
            if file.status == DiffFileStatus::Modified
                && file.hunks.is_empty()
                && file.old_mode.is_some()
                && file.new_mode.is_some()
                && file.old_mode != file.new_mode
            {
                file.status = DiffFileStatus::Mode;
            }
            for hunk in &mut file.hunks {
                apply_hunk_emphasis(&mut hunk.lines);
            }
        }
        self.files
    }
}

fn new_diff_file(old_path: Option<String>, new_path: Option<String>) -> DiffFile {
    let path = new_path
        .clone()
        .or_else(|| old_path.clone())
        .unwrap_or_default();
    DiffFile {
        old_path,
        new_path,
        path,
        status: DiffFileStatus::Modified,
        binary: false,
        old_mode: None,
        new_mode: None,
        hunks: Vec::new(),
        additions: 0,
        deletions: 0,
    }
}

fn apply_hunk_emphasis(lines: &mut [DiffLine]) {
    let mut idx = 0;
    while idx < lines.len() {
        if lines.get(idx).is_none_or(|l| l.kind != DiffLineKind::Del) {
            idx += 1;
            continue;
        }
        let del_start = idx;
        while lines.get(idx).is_some_and(|l| l.kind == DiffLineKind::Del) {
            idx += 1;
        }
        let del_end = idx;
        while lines
            .get(idx)
            .is_some_and(|l| l.kind == DiffLineKind::NoNewline)
        {
            idx += 1;
        }
        let add_start = idx;
        while lines.get(idx).is_some_and(|l| l.kind == DiffLineKind::Add) {
            idx += 1;
        }
        let add_end = idx;
        let pairs = (del_end - del_start).min(add_end - add_start);
        for offset in 0..pairs {
            let Some(old_text) = lines.get(del_start + offset).map(|l| l.text.as_str()) else {
                continue;
            };
            let Some(new_text) = lines.get(add_start + offset).map(|l| l.text.as_str()) else {
                continue;
            };
            let (em_old, em_new) = emphasis(old_text, new_text);
            if let Some(del_line) = lines.get_mut(del_start + offset) {
                del_line.emphasis = em_old;
            }
            if let Some(add_line) = lines.get_mut(add_start + offset) {
                add_line.emphasis = em_new;
            }
        }
    }
}

struct ParsedHunk {
    old_start: u64,
    old_count: u64,
    new_start: u64,
    new_count: u64,
    section: String,
}

fn parse_hunk_header(line: &str) -> Option<ParsedHunk> {
    let rest = line.strip_prefix("@@ -")?;
    let (ranges, after) = rest.split_once(" @@")?;
    let (old_part, new_part) = ranges.split_once(" +")?;
    let (old_start, old_count) = parse_range(old_part)?;
    let (new_start, new_count) = parse_range(new_part)?;
    let section = after.strip_prefix(' ').unwrap_or(after).to_owned();
    Some(ParsedHunk {
        old_start,
        old_count,
        new_start,
        new_count,
        section,
    })
}

fn parse_digits(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

fn parse_range(part: &str) -> Option<(u64, u64)> {
    match part.split_once(',') {
        Some((start, count)) => Some((parse_digits(start)?, parse_digits(count)?)),
        None => Some((parse_digits(part)?, 1)),
    }
}

/// Decodes git C-quoted paths (e.g. `"caf\303\251.txt"`).
fn unquote_git_path(raw: &str) -> String {
    let Some(body) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return raw.to_owned();
    };
    let mut bytes = Vec::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        let Some(next) = chars.next() else {
            bytes.push(b'\\');
            break;
        };
        if ('0'..='7').contains(&next) {
            let mut oct = String::with_capacity(3);
            oct.push(next);
            for _ in 0..2 {
                if let Some(&d) = chars.peek()
                    && ('0'..='7').contains(&d)
                {
                    oct.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            if oct.len() == 3
                && let Ok(val) = u16::from_str_radix(&oct, 8)
            {
                let [lo, _] = val.to_le_bytes();
                bytes.push(lo);
            } else {
                bytes.extend_from_slice(oct.as_bytes());
            }
        } else {
            let escaped = match next {
                'a' => Some(7),
                'b' => Some(8),
                't' => Some(9),
                'n' => Some(10),
                'v' => Some(11),
                'f' => Some(12),
                'r' => Some(13),
                _ => None,
            };
            if let Some(b) = escaped {
                bytes.push(b);
            } else {
                let mut buf = [0u8; 4];
                bytes.extend_from_slice(next.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn parse_git_paths(rest: &str) -> (String, String, Option<bool>) {
    let len = rest.len();
    if len % 2 == 1 {
        let half = (len - 1) / 2;
        if let Some((left, right_with_space)) = rest.split_at_checked(half)
            && let Some(right) = right_with_space.strip_prefix(' ')
        {
            let a = unquote_git_path(left);
            let b = unquote_git_path(right);
            if let (Some(a_rel), Some(b_rel)) = (a.strip_prefix("a/"), b.strip_prefix("b/"))
                && a_rel == b_rel
            {
                return (a_rel.to_owned(), b_rel.to_owned(), Some(true));
            }
            if a == b {
                return (a, b, Some(false));
            }
        }
    }
    if let Some((left, right)) = split_ab_paths(rest) {
        return (left, right, Some(true));
    }
    (rest.to_owned(), rest.to_owned(), None)
}

fn split_ab_paths(rest: &str) -> Option<(String, String)> {
    // Handle renamed/unequal paths: `a/old b/new` or `"a/old name" "b/new name"`.
    for (idx, _) in rest.match_indices(" b/") {
        let left = rest.get(..idx)?;
        let right = rest.get(idx + 1..)?;
        let a = unquote_git_path(left);
        let b = unquote_git_path(right);
        if let (Some(a_rel), Some(b_rel)) = (a.strip_prefix("a/"), b.strip_prefix("b/")) {
            return Some((a_rel.to_owned(), b_rel.to_owned()));
        }
    }
    for (idx, _) in rest.match_indices(" \"b/") {
        let left = rest.get(..idx)?;
        let right = rest.get(idx + 1..)?;
        let a = unquote_git_path(left);
        let b = unquote_git_path(right);
        if let (Some(a_rel), Some(b_rel)) = (a.strip_prefix("a/"), b.strip_prefix("b/")) {
            return Some((a_rel.to_owned(), b_rel.to_owned()));
        }
    }
    None
}

fn strip_side(raw: &str, side: char, prefixed: Option<bool>) -> Option<String> {
    let before_tab = raw.split('\t').next().unwrap_or(raw);
    let path = unquote_git_path(before_tab);
    if path == "/dev/null" {
        return None;
    }
    if prefixed != Some(false) {
        let prefix = format!("{side}/");
        if let Some(stripped) = path.strip_prefix(&prefix) {
            return Some(stripped.to_owned());
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "unit tests fail loudly")]

    use super::*;

    #[test]
    fn parses_hunks_line_numbers_emphasis_and_totals() {
        let raw = concat!(
            "diff --git a/src/lib.rs b/src/lib.rs\r\n",
            "index 111..222 100644\r\n",
            "--- a/src/lib.rs\r\n",
            "+++ b/src/lib.rs\r\n",
            "@@ -10,3 +10,3 @@ fn demo()\r\n",
            " let a = 1;\r\n",
            "-let value = old_name();\r\n",
            "+let value = new_name();\r\n",
            " let b = 2;\r\n",
            "\\ No newline at end of file\r\n",
        );
        let files = parse_diff(raw);
        assert_eq!(files.len(), 1);
        let file = files.first().expect("one file");
        assert_eq!(file.path, "src/lib.rs");
        assert_eq!(file.status, DiffFileStatus::Modified);
        assert_eq!(diff_totals(&files), (1, 1));
        assert_eq!(file_line_count(file), 5);
        let hunk = file.hunks.first().expect("one hunk");
        assert_eq!(hunk.section, "fn demo()");
        let del = hunk.lines.get(1).expect("del line");
        let add = hunk.lines.get(2).expect("add line");
        assert_eq!(del.old_line, Some(11));
        assert_eq!(add.new_line, Some(11));
        assert_eq!(del.emphasis, Some(EmphasisSpan { start: 12, end: 15 }));
        assert_eq!(add.emphasis, Some(EmphasisSpan { start: 12, end: 15 }));

        let rows = split_rows(hunk);
        assert_eq!(rows.len(), 4);
        assert!(
            rows.get(1)
                .is_some_and(|r| r.left.is_some() && r.right.is_some())
        );
        assert_eq!(
            rows.get(3).and_then(|r| r.meta.as_deref()),
            Some("No newline at end of file")
        );
    }

    #[test]
    fn parses_added_deleted_renamed_binary_mode_and_quoted_utf8_paths() {
        let raw = concat!(
            "diff --git a/old.txt b/new.txt\n",
            "similarity index 100%\n",
            "rename from old.txt\n",
            "rename to new.txt\n",
            "diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"\n",
            "new file mode 100644\n",
            "--- /dev/null\n",
            "+++ \"b/caf\\303\\251.txt\"\n",
            "@@ -0,0 +1 @@\n",
            "+hello\n",
            "diff --git a/bin.png b/bin.png\n",
            "Binary files a/bin.png and b/bin.png differ\n",
            "diff --git a/run.sh b/run.sh\n",
            "old mode 100644\n",
            "new mode 100755\n",
        );
        let files = parse_diff(raw);
        assert_eq!(files.len(), 4);
        assert_eq!(
            files.first().map(|f| (f.status, f.path.as_str())),
            Some((DiffFileStatus::Renamed, "new.txt"))
        );
        assert_eq!(
            files.get(1).map(|f| (f.status, f.path.as_str())),
            Some((DiffFileStatus::Added, "café.txt"))
        );
        assert!(files.get(2).is_some_and(|f| f.binary));
        assert_eq!(files.get(3).map(|f| f.status), Some(DiffFileStatus::Mode));
    }

    #[test]
    fn preserves_no_prefix_paths_and_anchors() {
        let raw = concat!(
            "diff --git a/file.rs a/file.rs\n",
            "--- a/file.rs\n",
            "+++ a/file.rs\n",
            "@@ -1,2 +1,2 @@\n",
            "-old\n",
            "+new\n",
            " ctx\n",
        );
        let files = parse_diff(raw);
        let file = files.first().expect("file");
        assert_eq!(file.path, "a/file.rs");
        let hunk = file.hunks.first().expect("hunk");
        assert_eq!(
            anchor_of(&file.path, hunk.lines.first().expect("del")),
            Some(LineAnchor {
                file_path: "a/file.rs".into(),
                line: 1,
                side: DiffSide::Old,
            })
        );
        assert_eq!(
            anchor_of(&file.path, hunk.lines.get(1).expect("add")),
            Some(LineAnchor {
                file_path: "a/file.rs".into(),
                line: 1,
                side: DiffSide::New,
            })
        );
    }

    #[test]
    fn groups_inline_comments_by_anchor_and_sorts_by_time() {
        let mk = |id, created_at, file_path: Option<&str>| IssueComment {
            id,
            repo: "demo".into(),
            number: 1,
            author: "u".into(),
            body: format!("c{id}"),
            created_at,
            file_path: file_path.map(str::to_owned),
            line: file_path.map(|_| 1),
            side: file_path.map(|_| "new".into()),
        };
        let comments = vec![
            mk(2, 20, Some("a/file.rs")),
            mk(1, 10, Some("a/file.rs")),
            mk(3, 15, None),
        ];
        let grouped = group_inline_comments(&comments);
        assert_eq!(grouped.len(), 1);
        let bucket = grouped.get("new:1:a/file.rs").expect("bucket");
        assert_eq!(bucket.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn parses_renames_with_hunks_and_copies() {
        let raw = concat!(
            "diff --git a/src/old.rs b/src/new.rs\n",
            "similarity index 85%\n",
            "rename from src/old.rs\n",
            "rename to src/new.rs\n",
            "--- a/src/old.rs\n",
            "+++ b/src/new.rs\n",
            "@@ -1,2 +1,2 @@\n",
            "-pub fn old() {}\n",
            "+pub fn renamed() {}\n",
            " // keep\n",
            "diff --git a/tmpl.rs b/copied.rs\n",
            "similarity index 100%\n",
            "copy from tmpl.rs\n",
            "copy to copied.rs\n",
        );
        let files = parse_diff(raw);
        assert_eq!(files.len(), 2);
        let ren = files.first().expect("rename");
        assert_eq!(ren.status, DiffFileStatus::Renamed);
        assert_eq!(ren.old_path.as_deref(), Some("src/old.rs"));
        assert_eq!(ren.new_path.as_deref(), Some("src/new.rs"));
        assert_eq!(ren.path, "src/new.rs");
        assert_eq!((ren.additions, ren.deletions), (1, 1));

        let cpy = files.get(1).expect("copy");
        assert_eq!(cpy.status, DiffFileStatus::Copied);
        assert_eq!(cpy.old_path.as_deref(), Some("tmpl.rs"));
        assert_eq!(cpy.new_path.as_deref(), Some("copied.rs"));
        assert_eq!(cpy.path, "copied.rs");
    }

    #[test]
    fn parses_quoted_c_escaped_and_spaced_rename_paths() {
        let raw = concat!(
            "diff --git \"a/dir/old\\t\\\"name\\\".txt\" \"b/dir/new\\\\name\\303\\251.txt\"\n",
            "rename from \"dir/old\\t\\\"name\\\".txt\"\n",
            "rename to \"dir/new\\\\name\\303\\251.txt\"\n",
            "--- \"a/dir/old\\t\\\"name\\\".txt\"\t2026-01-01\n",
            "+++ \"b/dir/new\\\\name\\303\\251.txt\"\t2026-01-01\n",
            "@@ -1 +1 @@\n",
            "-a\n",
            "+b\n",
        );
        let files = parse_diff(raw);
        let file = files.first().expect("quoted rename");
        assert_eq!(file.status, DiffFileStatus::Renamed);
        assert_eq!(file.old_path.as_deref(), Some("dir/old\t\"name\".txt"));
        assert_eq!(file.new_path.as_deref(), Some("dir/new\\nameé.txt"));
        assert_eq!(file.path, "dir/new\\nameé.txt");
    }

    #[test]
    fn parses_deletions_git_binary_patch_and_mode_with_content() {
        let raw = concat!(
            "diff --git a/gone.rs b/gone.rs\n",
            "deleted file mode 100644\n",
            "--- a/gone.rs\n",
            "+++ /dev/null\n",
            "@@ -1,2 +0,0 @@\n",
            "-line1\n",
            "-line2\n",
            "diff --git a/icon.bin b/icon.bin\n",
            "GIT binary patch\n",
            "literal 3\n",
            "KcmZQz0000100001\n",
            "diff --git a/tool.sh b/tool.sh\n",
            "old mode 100644\n",
            "new mode 100755\n",
            "--- a/tool.sh\n",
            "+++ b/tool.sh\n",
            "@@ -1 +1 @@\n",
            "-echo old\n",
            "+echo new\n",
        );
        let files = parse_diff(raw);
        assert_eq!(files.len(), 3);
        let del = files.first().expect("deleted");
        assert_eq!(del.status, DiffFileStatus::Deleted);
        assert_eq!(del.path, "gone.rs");
        assert_eq!(del.new_path, None);
        assert_eq!(del.deletions, 2);
        assert_eq!(del.old_mode.as_deref(), Some("100644"));

        let bin = files.get(1).expect("binary");
        assert!(bin.binary);
        assert_eq!(bin.hunks.len(), 0);

        let mode_and_edit = files.get(2).expect("mode+edit");
        assert_eq!(mode_and_edit.status, DiffFileStatus::Modified);
        assert_eq!(mode_and_edit.old_mode.as_deref(), Some("100644"));
        assert_eq!(mode_and_edit.new_mode.as_deref(), Some("100755"));
    }

    #[test]
    fn parses_plain_multifile_diff_and_handles_wrong_hunk_counts() {
        let raw = concat!(
            "--- a/first.txt\n",
            "+++ b/first.txt\n",
            "@@ -1,5 +1,5 @@\n",
            " kept\n",
            "\n",
            "-old\n",
            "+new\n",
            "diff --git a/second.txt b/second.txt\n",
            "--- a/second.txt\n",
            "+++ b/second.txt\n",
            "@@ -1,1 +1,1 @@\n",
            "-only_counted_one\n",
            "+replacement\n",
            "+extra_uncounted_line\n",
        );
        let files = parse_diff(raw);
        assert_eq!(files.len(), 2);
        let first = files.first().expect("first");
        assert_eq!(first.path, "first.txt");
        assert_eq!(first.hunks.first().expect("hunk").lines.len(), 4);
        assert_eq!(
            first
                .hunks
                .first()
                .expect("hunk")
                .lines
                .get(1)
                .map(|l| (l.kind, l.text.as_str())),
            Some((DiffLineKind::Context, ""))
        );
        let second = files.get(1).expect("second");
        assert_eq!(second.path, "second.txt");
        assert_eq!((second.additions, second.deletions), (1, 1));
    }

    #[test]
    fn hunk_start_near_u64_max_saturates_without_overflow() {
        let raw = concat!(
            "diff --git a/huge.txt b/huge.txt\n",
            "--- a/huge.txt\n",
            "+++ b/huge.txt\n",
            "@@ -18446744073709551615,3 +18446744073709551615,3 @@\n",
            " ctx1\n",
            "-old\n",
            "+new\n",
            " ctx2\n",
        );
        let files = parse_diff(raw);
        let lines = &files
            .first()
            .expect("file")
            .hunks
            .first()
            .expect("hunk")
            .lines;
        assert_eq!(lines.len(), 4);
        assert_eq!(lines.first().and_then(|l| l.old_line), Some(u64::MAX));
        assert_eq!(lines.get(3).and_then(|l| l.new_line), Some(u64::MAX));
    }

    #[test]
    fn emphasis_handles_unrelated_and_unicode_lines() {
        assert_eq!(emphasis("aaaa", "zzzz"), (None, None));
        assert_eq!(emphasis("a123456789", "a987654321"), (None, None));
        assert_eq!(
            emphasis("café_old_val", "café_new_val"),
            (
                Some(EmphasisSpan { start: 5, end: 8 }),
                Some(EmphasisSpan { start: 5, end: 8 }),
            )
        );
    }

    #[test]
    fn hunk_header_rejects_leading_plus_in_range() {
        assert!(parse_hunk_header("@@ -1,+2 +1 @@").is_none());
        assert!(parse_hunk_header("@@ -+1,2 +1,2 @@").is_none());
        assert!(parse_hunk_header("@@ -1,2 ++1,2 @@").is_none());
        assert!(parse_hunk_header("@@ -1,2 +1,2 @@").is_some());
    }

    #[test]
    fn unquote_git_path_masks_octal_escapes_above_377_like_js() {
        assert_eq!(unquote_git_path(r#""\777""#), "\u{FFFD}");
        assert_eq!(unquote_git_path(r#""\441""#), "!");
    }
}
