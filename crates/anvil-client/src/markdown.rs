pub mod display;
mod emphasis;
mod flow;
pub(crate) mod image;

use std::{
    cell::LazyCell,
    collections::{BTreeSet, HashMap},
};

use emphasis::{EmphasisIndex, Links};
use image::ImageIndex;
pub use image::{MdImage, MdImageSource};

/// Where Markdown text comes from, which decides what a single line break means.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MdSource {
    #[default]
    Discussion,
    File,
}

/// Context for resolving `#123` issue/PR autolinks, short-SHA commit links, and relative paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MdContext {
    pub repo: Option<String>,
    pub git_ref: Option<String>,
    /// Commit being viewed; images load from it so a moving branch cannot change them.
    pub commit: Option<String>,
    pub base_dir: String,
    pub commits_enabled: bool,
    /// Optional set of known directory names/paths in the current tree so relative README links without trailing `/` still resolve to `tree` instead of `blob`.
    pub known_dirs: BTreeSet<String>,
    pub source: MdSource,
}

impl MdContext {
    /// Pins images to `commit` while links keep following `git_ref`.
    #[must_use]
    pub fn at_commit(mut self, commit: &str) -> Self {
        self.commit = (!commit.is_empty()).then(|| commit.to_owned());
        self
    }
}

/// Platform-agnostic destination of a parsed Markdown link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdLinkTarget {
    External(String),
    Fragment(String),
    Tree {
        repo: String,
        git_ref: String,
        path: String,
    },
    Blob {
        repo: String,
        git_ref: String,
        path: String,
        line: Option<u64>,
    },
    Issue {
        repo: String,
        number: u64,
    },
    Commit {
        repo: String,
        sha: String,
    },
}

/// Inline styled span inside a Markdown block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdSpan {
    Text(String),
    Bold(String),
    Italic(String),
    Strikethrough(String),
    Code(String),
    Link { label: String, target: MdLinkTarget },
    Image { alt: String, source: MdImageSource },
}

/// One item in a bullet, numbered, or task list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdListItem<S = MdSpan> {
    pub checked: Option<bool>,
    pub spans: Vec<S>,
}

/// Top-level block emitted by [`parse_markdown`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock<S = MdSpan> {
    Heading {
        level: u8,
        spans: Vec<S>,
    },
    Paragraph(Vec<S>),
    CodeBlock {
        lang: String,
        code: String,
    },
    Blockquote(Vec<S>),
    List {
        ordered: bool,
        items: Vec<MdListItem<S>>,
    },
    Table {
        headers: Vec<Vec<S>>,
        rows: Vec<Vec<Vec<S>>>,
    },
    Rule,
}

/// Parses Markdown text into safe structured blocks.
#[must_use]
pub fn parse_markdown(input: &str, ctx: &MdContext) -> Vec<MdBlock> {
    let input = image::join_image_lines(input, ctx.source);
    let lines: Vec<&str> = input.lines().collect();
    let literal = LazyCell::new(|| MdContext {
        source: MdSource::Discussion,
        ..ctx.clone()
    });
    let mut nesting = flow::Nesting::default();
    let mut blocks = Vec::new();
    let mut idx = 0;
    while let Some(raw) = lines.get(idx) {
        if raw.trim().is_empty() {
            nesting.blank();
            idx += 1;
            continue;
        }
        let code_end = match ctx.source {
            MdSource::Discussion => None,
            MdSource::File => nesting.code_end(&lines, idx),
        };
        let (block, next) = match code_end.and_then(|end| lines.get(..end)) {
            Some(code) => try_parse_fence(&lines, idx)
                .unwrap_or_else(|| parse_block(code, idx, raw, &literal)),
            None => parse_block(&lines, idx, raw, ctx),
        };
        if ctx.source == MdSource::File && code_end.is_none() {
            nesting.follow(&block, lines.get(idx..next).unwrap_or_default());
        }
        blocks.push(block);
        idx = next;
    }
    blocks
}

fn parse_block(lines: &[&str], idx: usize, raw: &str, ctx: &MdContext) -> (MdBlock, usize) {
    let trimmed = raw.trim();
    if let Some(fence) = try_parse_fence(lines, idx) {
        fence
    } else if is_rule(trimmed) {
        (MdBlock::Rule, idx + 1)
    } else if let Some(heading) = try_parse_heading(trimmed, ctx) {
        (heading, idx + 1)
    } else if trimmed.starts_with('>') {
        parse_blockquote(lines, idx, ctx)
    } else if list_marker(trimmed, ctx.source).is_some() {
        parse_list(lines, idx, ctx)
    } else if let Some(table) = try_parse_table(lines, idx, ctx) {
        table
    } else {
        parse_paragraph(lines, idx, ctx)
    }
}

fn try_parse_fence(lines: &[&str], start: usize) -> Option<(MdBlock, usize)> {
    let first = lines.get(start)?.trim_start();
    let fence = Fence::open(first)?;
    let lang = first
        .get(fence.len..)
        .unwrap_or("")
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_owned();
    let mut body = Vec::new();
    let mut idx = start + 1;
    while let Some(&line) = lines.get(idx) {
        if fence.closed_by(line.trim()) {
            idx += 1;
            break;
        }
        body.push(line);
        idx += 1;
    }
    Some((
        MdBlock::CodeBlock {
            lang,
            code: body.join("\n"),
        },
        idx,
    ))
}

fn is_rule(trimmed: &str) -> bool {
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    let mut markers = 0usize;
    for ch in trimmed.chars() {
        if ch == first {
            markers += 1;
        } else if ch != ' ' && ch != '\t' {
            return false;
        }
    }
    markers >= 3
}

#[derive(Debug, Clone, Copy)]
struct Fence {
    ch: char,
    len: usize,
}

impl Fence {
    fn open(trimmed: &str) -> Option<Self> {
        let ch = trimmed
            .chars()
            .next()
            .filter(|ch| matches!(ch, '`' | '~'))?;
        let len = trimmed.chars().take_while(|&c| c == ch).count();
        (len >= 3).then_some(Self { ch, len })
    }

    fn closed_by(self, trimmed: &str) -> bool {
        trimmed.len() >= self.len && trimmed.chars().all(|c| c == self.ch)
    }
}

fn after_gap(rest: &str, source: MdSource) -> Option<&str> {
    rest.strip_prefix(' ').or_else(|| {
        (source == MdSource::File)
            .then(|| rest.strip_prefix('\t'))
            .flatten()
    })
}

fn split_heading(trimmed: &str, source: MdSource) -> Option<(u8, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = trimmed.get(hashes..)?;
    let rest = if source == MdSource::File && rest.is_empty() {
        rest
    } else {
        after_gap(rest, source)?
    };
    Some((u8::try_from(hashes).unwrap_or(6), rest.trim()))
}

fn is_heading(trimmed: &str, source: MdSource) -> bool {
    split_heading(trimmed, source).is_some()
}

fn try_parse_heading(trimmed: &str, ctx: &MdContext) -> Option<MdBlock> {
    let (level, rest) = split_heading(trimmed, ctx.source)?;
    Some(MdBlock::Heading {
        level,
        spans: parse_inlines(rest, ctx),
    })
}

fn line_starts_block(trimmed: &str, source: MdSource) -> bool {
    Fence::open(trimmed).is_some()
        || trimmed.starts_with('>')
        || is_rule(trimmed)
        || is_heading(trimmed, source)
        || list_marker(trimmed, source).is_some()
}

fn parse_blockquote(lines: &[&str], start: usize, ctx: &MdContext) -> (MdBlock, usize) {
    let mut acc = Vec::new();
    let mut flowing = flow::Joiner::default();
    let mut idx = start;
    while let Some(&line) = lines.get(idx) {
        let trimmed = line.trim_start();
        let text = if let Some(rest) = trimmed.strip_prefix('>') {
            rest.strip_prefix(' ').unwrap_or(rest)
        } else if ctx.source == MdSource::File
            && flowing.ends_in_text()
            && !starts_block(lines, idx, ctx)
            && !flowing.breaks_before(line)
        {
            flowing.push_lazy(trimmed);
            idx += 1;
            continue;
        } else {
            break;
        };
        match ctx.source {
            MdSource::Discussion => acc.push(text),
            MdSource::File => flowing.push(text),
        }
        idx += 1;
    }
    let text = match ctx.source {
        MdSource::Discussion => acc.join("\n"),
        MdSource::File => flowing.finish(),
    };
    (MdBlock::Blockquote(parse_inlines(&text, ctx)), idx)
}

fn split_marker(trimmed: &str) -> Option<(bool, &str)> {
    if let Some(rest) = trimmed.strip_prefix(['-', '*', '+']) {
        return Some((false, rest));
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let number_end = trimmed.get(digits..).filter(|_| digits > 0)?;
    Some((true, number_end.strip_prefix(['.', ')'])?))
}

fn list_marker(trimmed: &str, source: MdSource) -> Option<(bool, &str)> {
    let (ordered, rest) = split_marker(trimmed)?;
    Some((ordered, after_gap(rest, source)?))
}

fn flow_item(
    lines: &[&str],
    start: usize,
    text: &str,
    content: usize,
    ctx: &MdContext,
) -> (String, usize) {
    let mut flowing = flow::Joiner::default();
    let mut empty = text.trim().is_empty();
    if !empty {
        flowing.push(text);
    }
    let mut idx = start;
    while let Some(&more) = lines.get(idx)
        && !starts_block(lines, idx, ctx)
        && !flow::opens_item(more, Some(content))
        && (!empty || flow::indent(more) >= content)
    {
        flowing.push(more);
        empty = false;
        idx += 1;
    }
    (flowing.finish(), idx)
}

fn parse_list(lines: &[&str], start: usize, ctx: &MdContext) -> (MdBlock, usize) {
    let first_ordered = lines
        .get(start)
        .and_then(|l| list_marker(l.trim_start(), ctx.source))
        .is_some_and(|(ord, _)| ord);
    let mut items = Vec::new();
    let mut idx = start;
    while let Some(&line) = lines.get(idx) {
        if is_rule(line.trim()) {
            break;
        }
        let marker = match ctx.source {
            MdSource::Discussion => {
                list_marker(line.trim_start(), ctx.source).map(|(ordered, rest)| (ordered, rest, 0))
            }
            MdSource::File => flow::item(line).map(|item| (item.ordered, item.text, item.content)),
        };
        let Some((ordered, rest, content)) = marker else {
            break;
        };
        if ordered != first_ordered {
            break;
        }
        let (checked, text) = if let Some(r) = rest.strip_prefix("[ ] ") {
            (Some(false), r)
        } else if let Some(r) = rest
            .strip_prefix("[x] ")
            .or_else(|| rest.strip_prefix("[X] "))
        {
            (Some(true), r)
        } else {
            (None, rest)
        };
        idx += 1;
        let spans = if ctx.source == MdSource::File {
            let (body, next) = flow_item(lines, idx, text, content, ctx);
            idx = next;
            parse_inlines(&body, ctx)
        } else {
            parse_inlines(text, ctx)
        };
        items.push(MdListItem { checked, spans });
    }
    (
        MdBlock::List {
            ordered: first_ordered,
            items,
        },
        idx,
    )
}

fn split_table_cells(line: &str) -> Vec<&str> {
    let trimmed = line.trim();
    let without_leading = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = without_leading.strip_suffix('|').unwrap_or(without_leading);
    inner.split('|').map(str::trim).collect()
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') {
        return false;
    }
    let cells = split_table_cells(trimmed);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let core = c.trim_matches(':');
            !core.is_empty() && core.bytes().all(|b| b == b'-')
        })
}

fn try_parse_table(lines: &[&str], start: usize, ctx: &MdContext) -> Option<(MdBlock, usize)> {
    let header_line = lines.get(start)?.trim();
    let sep_line = lines.get(start + 1)?.trim();
    if !header_line.contains('|') || !is_table_separator(sep_line) {
        return None;
    }
    let headers: Vec<Vec<MdSpan>> = split_table_cells(header_line)
        .into_iter()
        .map(|cell| parse_inlines(cell, ctx))
        .collect();
    let mut rows = Vec::new();
    let mut idx = start + 2;
    while let Some(&line) = lines.get(idx) {
        let t = line.trim();
        if t.is_empty() || !t.contains('|') {
            break;
        }
        let row: Vec<Vec<MdSpan>> = split_table_cells(t)
            .into_iter()
            .map(|cell| parse_inlines(cell, ctx))
            .collect();
        rows.push(row);
        idx += 1;
    }
    Some((MdBlock::Table { headers, rows }, idx))
}

fn starts_block(lines: &[&str], idx: usize, ctx: &MdContext) -> bool {
    lines.get(idx).is_none_or(|line| {
        let trimmed = line.trim();
        trimmed.is_empty()
            || line_starts_block(trimmed, ctx.source)
            || try_parse_table(lines, idx, ctx).is_some()
    })
}

fn parse_paragraph(lines: &[&str], start: usize, ctx: &MdContext) -> (MdBlock, usize) {
    let mut idx = start + 1;
    while !starts_block(lines, idx, ctx) {
        idx += 1;
    }
    let body = lines.get(start..idx).unwrap_or_default();
    let text = match ctx.source {
        MdSource::File => {
            let mut flowing = flow::Joiner::default();
            for line in body {
                flowing.push(line.trim_start());
            }
            flowing.finish()
        }
        MdSource::Discussion => {
            let trimmed: Vec<&str> = body.iter().map(|line| line.trim()).collect();
            trimmed.join("\n")
        }
    };
    (MdBlock::Paragraph(parse_inlines(&text, ctx)), idx)
}

#[derive(Debug, Default)]
struct InlineCodeIndex {
    spans: HashMap<usize, (usize, usize)>,
}

impl InlineCodeIndex {
    fn build(text: &str) -> Self {
        if !text.contains('`') {
            return Self::default();
        }
        let runs = collect_backtick_runs(text);
        let bytes = text.as_bytes();
        let mut next_by_len: HashMap<usize, usize> = HashMap::new();
        let mut spans: HashMap<usize, (usize, usize)> = HashMap::new();
        for run in runs.into_iter().rev() {
            if let Some(&close_start) = next_by_len.get(&run.len) {
                spans.insert(run.start, (close_start, run.len));
            }
            if run.len >= 2
                && run.start.checked_sub(1).and_then(|prev| bytes.get(prev)) == Some(&b'\\')
                && let Some(&close_start) = next_by_len.get(&(run.len - 1))
            {
                spans.insert(run.start + 1, (close_start, run.len - 1));
            }
            next_by_len.insert(run.len, run.start);
        }
        Self { spans }
    }

    fn match_span(&self, text: &str, offset: usize) -> Option<(MdSpan, usize)> {
        let &(close_start, len) = self.spans.get(&offset)?;
        let inner = text.get(offset + len..close_start)?;
        Some((MdSpan::Code(inner.to_owned()), close_start + len - offset))
    }
}

/// Parses inline Markdown spans (code, bold, italic, strikethrough, links, images, `#N` and SHA autolinks).
#[must_use]
pub fn parse_inlines(text: &str, ctx: &MdContext) -> Vec<MdSpan> {
    let inline_codes = InlineCodeIndex::build(text);
    let images = ImageIndex::build(text, &inline_codes, ctx);
    let mut links = LinkIndex::build(text, ctx);
    let mut emphasis = EmphasisIndex::build(text);
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut idx = 0;
    while let Some(rest) = text.get(idx..) {
        if rest.is_empty() {
            break;
        }
        if (rest.starts_with("\\\\") || rest.starts_with("\\`"))
            && let Some(escaped) = rest.get(..2)
        {
            buf.push_str(escaped);
            idx += 2;
            continue;
        }
        if rest.starts_with('`') {
            if let Some((span, consumed)) = inline_codes.match_span(text, idx) {
                flush_text(&mut out, &mut buf);
                out.push(span);
                idx += consumed;
            } else {
                let run_len = count_backticks(text, idx);
                if let Some(ticks) = rest.get(..run_len) {
                    buf.push_str(ticks);
                }
                idx += run_len;
            }
            continue;
        }
        if let Some((span, consumed)) = images.token(idx).or_else(|| {
            let mut links = Links {
                index: &mut links,
                images: &images,
                ctx,
            };
            try_inline_token(rest, idx, text, &mut links, &mut emphasis)
        }) {
            flush_text(&mut out, &mut buf);
            out.push(span);
            idx += consumed;
        } else if let Some(ch) = rest.chars().next() {
            buf.push(ch);
            idx += ch.len_utf8();
        } else {
            break;
        }
    }
    flush_text(&mut out, &mut buf);
    out
}

fn flush_text(out: &mut Vec<MdSpan>, buf: &mut String) {
    if !buf.is_empty() {
        out.push(MdSpan::Text(std::mem::take(buf)));
    }
}

fn at_word_boundary(offset: usize, full: &str) -> bool {
    offset == 0
        || full
            .get(..offset)
            .and_then(|s| s.chars().next_back())
            .is_some_and(|c| !c.is_alphanumeric() && c != '_')
}

fn try_angle_autolink(rest: &str, ctx: &MdContext) -> Option<(MdSpan, usize)> {
    let close = rest.bytes().take(MAX_URL_LEN + 2).position(|b| b == b'>')?;
    let inner = rest.get(1..close)?;
    if !has_allowed_scheme(inner) {
        return None;
    }
    let target = resolve_link_target(inner, ctx)?;
    Some((
        MdSpan::Link {
            label: inner.to_owned(),
            target,
        },
        close + 1,
    ))
}

fn try_inline_token(
    rest: &str,
    offset: usize,
    full: &str,
    links: &mut Links<'_>,
    emphasis: &mut EmphasisIndex,
) -> Option<(MdSpan, usize)> {
    if let Some(hit) = emphasis.try_token(full, offset, links) {
        return Some(hit);
    }
    let ctx = links.ctx;
    if rest.starts_with('[')
        && let Some(link) = try_link(full, offset, links.index, ctx)
    {
        return Some(link);
    }
    if rest.starts_with('<')
        && let Some(link) = try_angle_autolink(rest, ctx)
    {
        return Some(link);
    }
    if at_word_boundary(offset, full) {
        if rest.starts_with('#')
            && let Some(hit) = try_issue_autolink(rest, ctx)
        {
            return Some(hit);
        }
        if let Some(hit) = try_sha_autolink(rest, ctx) {
            return Some(hit);
        }
    }
    None
}

const MAX_URL_LEN: usize = 2048;

#[derive(Debug, Clone, Copy)]
struct LinkMatch {
    close_bracket: usize,
    close_paren: usize,
    url_start: usize,
    url_end: usize,
}

#[derive(Debug, Clone, Copy)]
struct LinkDestination {
    close_paren: usize,
    url_start: usize,
    url_end: usize,
}

#[derive(Debug, Clone, Copy)]
struct OpenParen {
    offset: usize,
    after_bracket: bool,
    url_start: Option<usize>,
}

#[derive(Debug, Default)]
struct UrlScanner {
    last_unsafe: Option<usize>,
    last_colon: Option<usize>,
    ws_run: Option<(usize, Option<usize>)>,
}

impl UrlScanner {
    fn url_end_and_unsafe(&self, paren_idx: usize) -> (usize, Option<usize>) {
        self.ws_run.unwrap_or((paren_idx, self.last_unsafe))
    }

    fn observe(&mut self, idx: usize, ch: char) {
        if ch == ' ' || ch == '\t' {
            if self.ws_run.is_none() {
                self.ws_run = Some((idx, self.last_unsafe));
            }
            self.last_unsafe = Some(idx);
            return;
        }
        self.ws_run = None;
        if ch == ':' {
            self.last_colon = Some(idx);
        }
        if is_unsafe_url_char(ch) {
            self.last_unsafe = Some(idx);
        }
    }
}

#[derive(Debug, Default)]
struct DestinationIndex {
    by_open_paren: HashMap<usize, LinkDestination>,
    close_parens: HashMap<usize, usize>,
}

impl DestinationIndex {
    fn build(text: &str, ctx: &MdContext) -> Self {
        let mut by_open_paren = HashMap::new();
        let mut close_parens = HashMap::new();
        let mut open_parens: Vec<OpenParen> = Vec::new();
        let mut scanner = UrlScanner::default();
        let mut prev_was_close_bracket = false;

        for (idx, ch) in text.char_indices() {
            if ch == '\n' {
                open_parens.clear();
                scanner.observe(idx, ch);
                prev_was_close_bracket = false;
                continue;
            }
            if ch == ')' {
                if let Some(open) = open_parens.pop()
                    && open.after_bracket
                {
                    close_parens.insert(open.offset, idx);
                    if let Some(dest) = validate_destination(text, ctx, open, idx, &scanner) {
                        by_open_paren.insert(open.offset, dest);
                    }
                }
                scanner.observe(idx, ch);
                prev_was_close_bracket = false;
                continue;
            }
            if let Some(top) = open_parens.last_mut()
                && top.url_start.is_none()
                && !matches!(ch, ' ' | '\t')
            {
                top.url_start = Some(idx);
            }
            if ch == '(' {
                open_parens.push(OpenParen {
                    offset: idx,
                    after_bracket: prev_was_close_bracket,
                    url_start: None,
                });
            }
            scanner.observe(idx, ch);
            prev_was_close_bracket = ch == ']';
        }

        Self {
            by_open_paren,
            close_parens,
        }
    }

    fn is_empty(&self) -> bool {
        self.by_open_paren.is_empty()
    }

    fn get(&self, open_paren: usize) -> Option<LinkDestination> {
        self.by_open_paren.get(&open_paren).copied()
    }

    fn close_paren(&self, open_paren: usize) -> Option<usize> {
        self.close_parens.get(&open_paren).copied()
    }
}

fn validate_destination(
    text: &str,
    ctx: &MdContext,
    open: OpenParen,
    close_paren: usize,
    scanner: &UrlScanner,
) -> Option<LinkDestination> {
    let url_start = open.url_start?;
    let (url_end, last_unsafe) = scanner.url_end_and_unsafe(close_paren);
    let raw_url = text.get(url_start..url_end)?;
    if !is_valid_candidate_url(raw_url, url_start, last_unsafe, scanner.last_colon, ctx) {
        return None;
    }
    Some(LinkDestination {
        close_paren,
        url_start,
        url_end,
    })
}

#[derive(Debug, Clone, Copy)]
struct BacktickRun {
    start: usize,
    len: usize,
    line: usize,
}

#[derive(Debug)]
struct PlainBracketBalance {
    prev_less: Vec<usize>,
    in_valid_dest: Vec<bool>,
    other_count: Vec<usize>,
}

impl PlainBracketBalance {
    fn build(text: &str, destinations: &DestinationIndex) -> Self {
        let len = text.len();
        let bytes = text.as_bytes();
        let mut prev_less = vec![usize::MAX; len + 1];
        let mut in_valid_dest = vec![false; len];
        let mut other_count = Vec::with_capacity(len + 1);
        other_count.push(0);
        let mut others = 0usize;
        for &b in bytes {
            if !matches!(b, b'[' | b']' | b'`' | b' ' | b'\t') {
                others += 1;
            }
            other_count.push(others);
        }
        let mut stack: Vec<(isize, usize)> = Vec::new();
        let mut balance = 0isize;
        let mut idx = 0usize;

        while let Some(&b) = bytes.get(idx) {
            record_balance_point(idx, balance, &mut stack, &mut prev_less);
            if b == b'\n' {
                stack.clear();
                balance = 0;
                idx += 1;
                continue;
            }
            let next =
                advance_plain_balance(text, idx, b, destinations, &mut balance, &mut in_valid_dest);
            for pos in (idx + 1)..next.min(len) {
                record_balance_point(pos, balance, &mut stack, &mut prev_less);
            }
            idx = next;
        }
        record_balance_point(len, balance, &mut stack, &mut prev_less);
        Self {
            prev_less,
            in_valid_dest,
            other_count,
        }
    }

    fn has_unclosed_open(&self, from: usize, to: usize) -> bool {
        if from >= to {
            return false;
        }
        let prev = self.prev_less.get(to).copied().unwrap_or(usize::MAX);
        prev != usize::MAX && prev >= from
    }

    fn in_valid_dest(&self, pos: usize) -> bool {
        self.in_valid_dest.get(pos).copied().unwrap_or(false)
    }

    fn is_only_brackets_or_ws(&self, from: usize, to: usize) -> bool {
        from >= to || self.other_count.get(from) == self.other_count.get(to)
    }
}

fn record_balance_point(
    pos: usize,
    balance: isize,
    stack: &mut Vec<(isize, usize)>,
    prev_less: &mut [usize],
) {
    while stack.last().is_some_and(|&(b, _)| b >= balance) {
        stack.pop();
    }
    if let Some(&(_, k)) = stack.last()
        && let Some(slot) = prev_less.get_mut(pos)
    {
        *slot = k;
    }
    stack.push((balance, pos));
}

fn advance_plain_balance(
    text: &str,
    idx: usize,
    byte: u8,
    destinations: &DestinationIndex,
    balance: &mut isize,
    in_valid_dest: &mut [bool],
) -> usize {
    match byte {
        b'\\' => match text.get(idx + 1..).and_then(|s| s.chars().next()) {
            Some('\n') | None => idx + 1,
            Some(ch) => idx + 1 + ch.len_utf8(),
        },
        b'[' => {
            *balance += 1;
            idx + 1
        }
        b']' => {
            *balance -= 1;
            if let Some(dest) = destinations.get(idx + 1) {
                let end = (dest.close_paren + 1).min(text.len());
                for pos in (idx + 1)..end {
                    if let Some(slot) = in_valid_dest.get_mut(pos) {
                        *slot = true;
                    }
                }
                end
            } else {
                idx + 1
            }
        }
        _ => idx + next_char_len(text, idx, byte),
    }
}

#[derive(Debug)]
struct BracketCloseIndex {
    memo: ScanMemoTable,
}

impl BracketCloseIndex {
    fn new(len: usize) -> Self {
        Self {
            memo: ScanMemoTable::new(len),
        }
    }

    fn first_unmatched_close(
        &mut self,
        text: &str,
        start: usize,
        destinations: &DestinationIndex,
        skip_spans: Option<&HashMap<usize, usize>>,
    ) -> Option<usize> {
        let bytes = text.as_bytes();
        let mut depth = 1usize;
        let mut pending: Vec<(usize, usize)> = Vec::new();
        let mut idx = start;
        while let Some(&b) = bytes.get(idx) {
            if b == b'\n' {
                break;
            }
            match self.memo.step(idx, depth, &mut pending) {
                MemoStep::Stop => break,
                MemoStep::Jump(close_idx) => {
                    idx = close_idx;
                    continue;
                }
                MemoStep::Process => {}
            }
            if b == b']' {
                self.memo.record_close(idx, depth, &mut pending);
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
                idx = destinations
                    .get(idx + 1)
                    .map_or(idx + 1, |dest| dest.close_paren + 1);
            } else if let Some(next_idx) = advance_label_byte(text, idx, b, &mut depth, skip_spans)
            {
                idx = next_idx;
            } else {
                break;
            }
        }
        self.memo.mark_no_close(&pending);
        None
    }
}

fn advance_label_byte(
    text: &str,
    idx: usize,
    byte: u8,
    depth: &mut usize,
    skip_spans: Option<&HashMap<usize, usize>>,
) -> Option<usize> {
    match byte {
        b'\\' => match text.get(idx + 1..).and_then(|s| s.chars().next()) {
            Some('\n') | None => None,
            Some(ch) => Some(idx + 1 + ch.len_utf8()),
        },
        b'`' if skip_spans.is_some() => Some(
            skip_spans
                .and_then(|spans| spans.get(&idx).copied())
                .unwrap_or_else(|| idx + count_backticks(text, idx)),
        ),
        b'[' => {
            *depth += 1;
            Some(idx + 1)
        }
        _ => Some(idx + next_char_len(text, idx, byte)),
    }
}

#[derive(Debug, Default)]
struct CodeSpanIndex {
    ends_by_start: HashMap<usize, usize>,
}

impl CodeSpanIndex {
    fn build(text: &str, destinations: &DestinationIndex) -> Self {
        if !text.contains('`') {
            return Self::default();
        }
        let runs = collect_backtick_runs(text);
        let prev_ends = collect_prev_same_len_ends(&runs);
        let bytes = text.as_bytes();
        let mut builder = CodeSpanBuilder::new(text, destinations);
        for (run, prev_end) in runs.into_iter().zip(prev_ends).rev() {
            builder.maybe_record(run.start, run.len, run.line);
            if run.len >= 2
                && run.start.checked_sub(1).and_then(|prev| bytes.get(prev)) == Some(&b'\\')
            {
                builder.maybe_record(run.start + 1, run.len - 1, run.line);
            }
            builder.record_chain_state(run, prev_end);
        }
        Self {
            ends_by_start: builder.ends_by_start,
        }
    }

    fn match_from(&self, idx: usize) -> Option<usize> {
        self.ends_by_start.get(&idx).copied()
    }
}

#[derive(Debug, Clone, Copy)]
struct RunChainState {
    start: usize,
    line: usize,
    stray_cost: usize,
    next_stray_cost: usize,
}

struct CodeSpanBuilder<'a> {
    text: &'a str,
    destinations: &'a DestinationIndex,
    balance: PlainBracketBalance,
    plain_closes: BracketCloseIndex,
    after_code_closes: BracketCloseIndex,
    after_open_code_closes: BracketCloseIndex,
    next_by_len: HashMap<usize, RunChainState>,
    ends_by_start: HashMap<usize, usize>,
    after_code_spans: HashMap<usize, usize>,
    open_after_code_spans: HashMap<usize, usize>,
}

impl<'a> CodeSpanBuilder<'a> {
    fn new(text: &'a str, destinations: &'a DestinationIndex) -> Self {
        Self {
            text,
            destinations,
            balance: PlainBracketBalance::build(text, destinations),
            plain_closes: BracketCloseIndex::new(text.len()),
            after_code_closes: BracketCloseIndex::new(text.len()),
            after_open_code_closes: BracketCloseIndex::new(text.len()),
            next_by_len: HashMap::new(),
            ends_by_start: HashMap::new(),
            after_code_spans: HashMap::new(),
            open_after_code_spans: HashMap::new(),
        }
    }

    fn maybe_record(&mut self, open_start: usize, len: usize, open_line: usize) {
        let Some(&next) = self.next_by_len.get(&len) else {
            return;
        };
        if open_line != next.line {
            return;
        }
        let body_start = open_start + len;
        let close_start = next.start;
        let code_end = close_start + len;
        if !self.is_valid_label_code_span(body_start, next, code_end) {
            return;
        }
        self.ends_by_start.insert(open_start, code_end);
        if self.balance.in_valid_dest(close_start) {
            return;
        }
        let has_unclosed_open = self.balance.has_unclosed_open(body_start, close_start);
        let bridges_open_bracket =
            has_unclosed_open && !self.balance.is_only_brackets_or_ws(body_start, close_start);
        let closes_link_after_open = has_unclosed_open
            && self.text.as_bytes().get(code_end) == Some(&b']')
            && self.destinations.get(code_end + 1).is_some();
        let starts_with_ws = self
            .text
            .get(body_start..close_start)
            .and_then(|s| s.chars().next())
            .is_some_and(char::is_whitespace);
        if !(bridges_open_bracket || (closes_link_after_open && starts_with_ws)) {
            self.after_code_spans.insert(open_start, code_end);
            if !closes_link_after_open {
                self.open_after_code_spans.insert(open_start, code_end);
            }
        }
    }

    fn record_chain_state(&mut self, run: BacktickRun, prev_end: Option<usize>) {
        let next = self
            .next_by_len
            .get(&run.len)
            .copied()
            .filter(|n| n.line == run.line);
        let next_cost = next.map_or(0, |n| n.stray_cost);
        let next_next_cost = next.map_or(0, |n| n.next_stray_cost);
        let stray_cost = if self.balance.in_valid_dest(run.start) {
            next_cost
        } else {
            let mut best = if self.is_literal_in_link(run, prev_end, next) {
                next_cost
            } else {
                next_cost + 1
            };
            if self.open_after_code_spans.contains_key(&run.start)
                && next.is_some_and(|n| self.is_clean_code_span_pair(run, n))
            {
                best = best.min(next_next_cost);
            }
            best
        };
        self.next_by_len.insert(
            run.len,
            RunChainState {
                start: run.start,
                line: run.line,
                stray_cost,
                next_stray_cost: next_cost,
            },
        );
    }

    fn is_clean_code_span_pair(&self, run: BacktickRun, next: RunChainState) -> bool {
        let open_end = run.start + run.len;
        let close_end = next.start + run.len;
        let open_is_closing_only = is_preceded_by_non_ws_non_open_punct(self.text, run.start)
            && is_followed_by_closing_boundary(self.text, open_end);
        let open_is_opening_only = is_preceded_by_ws(self.text, run.start)
            && is_followed_by_non_ws_non_close_punct(self.text, open_end);
        let close_is_opening_only = is_preceded_by_ws(self.text, next.start)
            && is_followed_by_non_ws_non_close_punct(self.text, close_end);
        !open_is_closing_only && (open_is_opening_only || !close_is_opening_only)
    }

    fn is_literal_in_link(
        &mut self,
        run: BacktickRun,
        prev_end: Option<usize>,
        next: Option<RunChainState>,
    ) -> bool {
        let Some(prev_end) = prev_end else {
            return false;
        };
        if !self.balance.has_unclosed_open(prev_end, run.start) {
            return false;
        }
        let Some(close_bracket) = self.plain_closes.first_unmatched_close(
            self.text,
            run.start + run.len,
            self.destinations,
            None,
        ) else {
            return false;
        };
        self.destinations.get(close_bracket + 1).is_some()
            && next.is_none_or(|n| n.start > close_bracket)
    }

    fn is_valid_label_code_span(
        &mut self,
        body_start: usize,
        next: RunChainState,
        code_end: usize,
    ) -> bool {
        let close_start = next.start;
        let Some(unmatched_close) =
            self.plain_closes
                .first_unmatched_close(self.text, body_start, self.destinations, None)
        else {
            return true;
        };
        if unmatched_close >= close_start {
            return true;
        }
        let dest = self.destinations.get(unmatched_close + 1);
        let paren_close = dest
            .map(|d| d.close_paren)
            .or_else(|| self.destinations.close_paren(unmatched_close + 1));
        if dest.is_some_and(|d| d.close_paren >= close_start)
            || self.balance.in_valid_dest(close_start)
        {
            return false;
        }
        let closed_paren = paren_close.filter(|&cp| cp < close_start);
        let search_from = closed_paren.map_or(unmatched_close + 1, |cp| cp + 1);
        if self.balance.has_unclosed_open(search_from, close_start) {
            if dest.is_some() {
                if self.unclosed_open_closes_valid_link(close_start, code_end) {
                    return false;
                }
            } else if closed_paren.is_some()
                || !self
                    .balance
                    .is_only_brackets_or_ws(search_from, close_start)
            {
                return false;
            }
        }
        self.has_valid_outer_close(next, code_end)
    }

    fn unclosed_open_closes_valid_link(&mut self, close_start: usize, code_end: usize) -> bool {
        let from_code_end = self.after_code_closes.first_unmatched_close(
            self.text,
            code_end,
            self.destinations,
            Some(&self.after_code_spans),
        );
        if from_code_end.is_some_and(|close| self.destinations.get(close + 1).is_some()) {
            return true;
        }
        if !self.after_code_spans.contains_key(&close_start) {
            return false;
        }
        let from_close_start = self.after_code_closes.first_unmatched_close(
            self.text,
            close_start,
            self.destinations,
            Some(&self.after_code_spans),
        );
        from_close_start.is_some_and(|close| self.destinations.get(close + 1).is_some())
    }

    fn has_valid_outer_close(&mut self, next: RunChainState, code_end: usize) -> bool {
        let after_close = if is_preceded_by_ws(self.text, next.start) {
            self.after_open_code_closes.first_unmatched_close(
                self.text,
                code_end,
                self.destinations,
                Some(&self.open_after_code_spans),
            )
        } else {
            self.after_code_closes.first_unmatched_close(
                self.text,
                code_end,
                self.destinations,
                Some(&self.after_code_spans),
            )
        };
        if after_close.is_some_and(|close| self.destinations.get(close + 1).is_some()) {
            return true;
        }
        next.next_stray_cost <= next.stray_cost
    }
}

fn collect_prev_same_len_ends(runs: &[BacktickRun]) -> Vec<Option<usize>> {
    let mut prev_by_len: HashMap<usize, (usize, usize)> = HashMap::new();
    let mut prev_ends = Vec::with_capacity(runs.len());
    for run in runs {
        let prev = prev_by_len
            .get(&run.len)
            .copied()
            .filter(|&(_, line)| line == run.line)
            .map(|(end, _)| end);
        prev_ends.push(prev);
        prev_by_len.insert(run.len, (run.start + run.len, run.line));
    }
    prev_ends
}

fn is_opening_punct(ch: char) -> bool {
    matches!(ch, '(' | '[' | '{')
}

fn is_closing_or_sentence_punct(ch: char) -> bool {
    matches!(
        ch,
        '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\''
    )
}

fn is_preceded_by_ws(text: &str, start: usize) -> bool {
    text.get(..start)
        .and_then(|s| s.chars().next_back())
        .is_some_and(char::is_whitespace)
}

fn is_preceded_by_non_ws_non_open_punct(text: &str, start: usize) -> bool {
    text.get(..start)
        .and_then(|s| s.chars().next_back())
        .is_some_and(|c| !c.is_whitespace() && !is_opening_punct(c))
}

fn is_followed_by_closing_boundary(text: &str, end: usize) -> bool {
    let mut chars = text.get(end..).map(str::chars).into_iter().flatten();
    match chars.next() {
        None => true,
        Some(ch) if ch.is_whitespace() => true,
        Some(ch) if is_closing_or_sentence_punct(ch) => {
            chars.next().is_none_or(char::is_whitespace)
        }
        Some(_) => false,
    }
}

fn is_followed_by_non_ws_non_close_punct(text: &str, end: usize) -> bool {
    text.get(end..)
        .and_then(|s| s.chars().next())
        .is_some_and(|c| !c.is_whitespace() && !is_closing_or_sentence_punct(c))
}

fn collect_backtick_runs(text: &str) -> Vec<BacktickRun> {
    let mut runs = Vec::new();
    let bytes = text.as_bytes();
    let mut idx = 0;
    let mut line = 0usize;
    while let Some(&b) = bytes.get(idx) {
        if b == b'\n' {
            line += 1;
            idx += 1;
        } else if b == b'`' {
            let len = count_backticks(text, idx);
            runs.push(BacktickRun {
                start: idx,
                len,
                line,
            });
            idx += len;
        } else {
            idx += 1;
        }
    }
    runs
}

fn count_backticks(text: &str, start: usize) -> usize {
    text.as_bytes()
        .get(start..)
        .map_or(0, |slice| slice.iter().take_while(|&&b| b == b'`').count())
}

fn next_char_len(text: &str, idx: usize, byte: u8) -> usize {
    if byte.is_ascii() {
        1
    } else {
        text.get(idx..)
            .and_then(|s| s.chars().next())
            .map_or(1, char::len_utf8)
    }
}

#[derive(Debug, Clone, Copy)]
enum ScanMemo {
    Unvisited,
    NoClose,
    CloseAt(usize),
}

enum MemoStep {
    Stop,
    Jump(usize),
    Process,
}

#[derive(Debug, Default)]
struct ScanMemoTable {
    slots: Vec<ScanMemo>,
}

impl ScanMemoTable {
    fn new(len: usize) -> Self {
        Self {
            slots: vec![ScanMemo::Unvisited; len],
        }
    }

    fn step(&self, idx: usize, depth: usize, pending: &mut Vec<(usize, usize)>) -> MemoStep {
        match self.slots.get(idx).copied() {
            Some(ScanMemo::NoClose) | None => MemoStep::Stop,
            Some(ScanMemo::CloseAt(close_idx)) if close_idx > idx => MemoStep::Jump(close_idx),
            Some(ScanMemo::CloseAt(_)) => MemoStep::Process,
            Some(ScanMemo::Unvisited) => {
                pending.push((depth, idx));
                MemoStep::Process
            }
        }
    }

    fn record_close(
        &mut self,
        close_idx: usize,
        cur_depth: usize,
        pending: &mut Vec<(usize, usize)>,
    ) {
        while let Some(&(depth, pos)) = pending.last() {
            if depth < cur_depth {
                break;
            }
            pending.pop();
            if let Some(slot) = self.slots.get_mut(pos) {
                *slot = ScanMemo::CloseAt(close_idx);
            }
        }
    }

    fn mark_no_close(&mut self, pending: &[(usize, usize)]) {
        for &(_, pos) in pending {
            if let Some(slot) = self.slots.get_mut(pos) {
                *slot = ScanMemo::NoClose;
            }
        }
    }
}

#[derive(Debug, Default)]
struct LinkIndex {
    destinations: DestinationIndex,
    code_spans: CodeSpanIndex,
    resolved: HashMap<usize, Option<LinkMatch>>,
    memo: ScanMemoTable,
}

impl LinkIndex {
    fn build(text: &str, ctx: &MdContext) -> Self {
        if !text.contains("](") || !text.contains(')') {
            return Self::default();
        }
        let destinations = DestinationIndex::build(text, ctx);
        if destinations.is_empty() {
            return Self::default();
        }
        let code_spans = CodeSpanIndex::build(text, &destinations);
        Self {
            destinations,
            code_spans,
            resolved: HashMap::new(),
            memo: ScanMemoTable::new(text.len()),
        }
    }

    fn get(&mut self, text: &str, offset: usize) -> Option<LinkMatch> {
        if self.destinations.is_empty() {
            return None;
        }
        if let Some(&cached) = self.resolved.get(&offset) {
            return cached;
        }
        self.scan_from(text, offset);
        self.resolved.get(&offset).copied().flatten()
    }

    fn scan_from(&mut self, text: &str, offset: usize) {
        let bytes = text.as_bytes();
        let mut open_brackets = vec![offset];
        let mut pending: Vec<(usize, usize)> = Vec::new();
        let mut idx = offset + 1;

        while let Some(&b) = bytes.get(idx) {
            if b == b'\n' {
                break;
            }
            match self.memo.step(idx, open_brackets.len(), &mut pending) {
                MemoStep::Stop => break,
                MemoStep::Jump(close_idx) => {
                    idx = close_idx;
                    continue;
                }
                MemoStep::Process => {}
            }
            match b {
                b'\\' => match text.get(idx + 1..).and_then(|s| s.chars().next()) {
                    Some('\n') | None => break,
                    Some(ch) => idx += 1 + ch.len_utf8(),
                },
                b'`' => {
                    if let Some(end) = self.code_spans.match_from(idx) {
                        idx = end;
                    } else {
                        idx += count_backticks(text, idx);
                    }
                }
                b'[' => {
                    open_brackets.push(idx);
                    idx += 1;
                }
                b']' => {
                    idx = self.close_bracket(idx, &mut open_brackets, &mut pending);
                    if open_brackets.is_empty() {
                        break;
                    }
                }
                _ => idx += next_char_len(text, idx, b),
            }
        }
        self.finish_unclosed(&open_brackets, &pending);
    }

    fn close_bracket(
        &mut self,
        close_idx: usize,
        open_brackets: &mut Vec<usize>,
        pending: &mut Vec<(usize, usize)>,
    ) -> usize {
        self.memo
            .record_close(close_idx, open_brackets.len(), pending);
        let Some(open) = open_brackets.pop() else {
            return close_idx + 1;
        };
        if let Some(dest) = self.destinations.get(close_idx + 1) {
            self.resolved.insert(
                open,
                Some(LinkMatch {
                    close_bracket: close_idx,
                    close_paren: dest.close_paren,
                    url_start: dest.url_start,
                    url_end: dest.url_end,
                }),
            );
            dest.close_paren + 1
        } else {
            self.resolved.insert(open, None);
            close_idx + 1
        }
    }

    fn finish_unclosed(&mut self, open_brackets: &[usize], pending: &[(usize, usize)]) {
        self.memo.mark_no_close(pending);
        for &open in open_brackets {
            self.resolved.insert(open, None);
        }
    }
}

fn is_valid_candidate_url(
    raw_url: &str,
    url_start: usize,
    last_unsafe: Option<usize>,
    last_colon: Option<usize>,
    ctx: &MdContext,
) -> bool {
    if raw_url.is_empty()
        || raw_url.len() > MAX_URL_LEN
        || raw_url.starts_with("//")
        || last_unsafe.is_some_and(|u| u >= url_start)
    {
        return false;
    }
    if let Some(frag) = raw_url.strip_prefix('#') {
        return !frag.is_empty();
    }
    if has_allowed_scheme(raw_url) {
        return true;
    }
    if last_colon.is_some_and(|c| c >= url_start) {
        return false;
    }
    ctx.repo.is_some() && ctx.git_ref.is_some()
}

fn try_link(
    text: &str,
    offset: usize,
    links: &mut LinkIndex,
    ctx: &MdContext,
) -> Option<(MdSpan, usize)> {
    let m = links.get(text, offset)?;
    let label = text.get(offset + 1..m.close_bracket)?;
    let raw_url = text.get(m.url_start..m.url_end)?;
    let target = resolve_link_target(raw_url, ctx)?;
    let display = if label.is_empty() { raw_url } else { label };
    Some((
        MdSpan::Link {
            label: display.to_owned(),
            target,
        },
        m.close_paren + 1 - offset,
    ))
}

fn is_unsafe_url_char(ch: char) -> bool {
    matches!(ch, '\u{0000}'..='\u{0020}' | '\u{007f}'..='\u{009f}' | '\\') || ch.is_whitespace()
}

fn has_allowed_scheme(url: &str) -> bool {
    let bytes = url.as_bytes();
    bytes
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"http://") || p.eq_ignore_ascii_case(b"mailto:"))
        || bytes
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"https://"))
}

fn resolve_link_target(url: &str, ctx: &MdContext) -> Option<MdLinkTarget> {
    if url.is_empty()
        || url.len() > MAX_URL_LEN
        || url.starts_with("//")
        || url.chars().any(is_unsafe_url_char)
    {
        return None;
    }
    if let Some(frag) = url.strip_prefix('#') {
        return (!frag.is_empty()).then(|| MdLinkTarget::Fragment(frag.to_owned()));
    }
    if has_allowed_scheme(url) {
        return Some(MdLinkTarget::External(url.to_owned()));
    }
    if url.contains(':') {
        return None;
    }
    let repo = ctx.repo.as_deref()?;
    let git_ref = ctx.git_ref.as_deref()?;
    let (path_part, frag) = url.split_once('#').unwrap_or((url, ""));
    let resolved = join_relative_path(&ctx.base_dir, path_part);
    let is_dir = resolved.is_empty()
        || path_part.ends_with('/')
        || path_part == "."
        || path_part == ".."
        || ctx.known_dirs.contains(&resolved);
    if is_dir {
        Some(MdLinkTarget::Tree {
            repo: repo.to_owned(),
            git_ref: git_ref.to_owned(),
            path: resolved,
        })
    } else {
        let line = frag
            .strip_prefix('L')
            .and_then(|n| n.split('-').next())
            .and_then(|n| n.parse::<u64>().ok());
        Some(MdLinkTarget::Blob {
            repo: repo.to_owned(),
            git_ref: git_ref.to_owned(),
            path: resolved,
            line,
        })
    }
}

fn join_relative_path(base_dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if rel.starts_with('/') {
        Vec::new()
    } else {
        base_dir.split('/').filter(|s| !s.is_empty()).collect()
    };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn try_issue_autolink(rest: &str, ctx: &MdContext) -> Option<(MdSpan, usize)> {
    let repo = ctx.repo.as_deref()?;
    let digits = rest
        .get(1..)?
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    if digits == 0 {
        return None;
    }
    let end = 1 + digits;
    if rest
        .get(end..)
        .and_then(|s| s.chars().next())
        .is_some_and(char::is_alphanumeric)
    {
        return None;
    }
    let number = rest.get(1..end)?.parse::<u64>().ok()?;
    if number == 0 {
        return None;
    }
    Some((
        MdSpan::Link {
            label: format!("#{number}"),
            target: MdLinkTarget::Issue {
                repo: repo.to_owned(),
                number,
            },
        },
        end,
    ))
}

fn try_sha_autolink(rest: &str, ctx: &MdContext) -> Option<(MdSpan, usize)> {
    if !ctx.commits_enabled {
        return None;
    }
    let repo = ctx.repo.as_deref()?;
    let hex_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        .count();
    if !(7..=40).contains(&hex_len) {
        return None;
    }
    if rest
        .get(hex_len..)
        .and_then(|s| s.chars().next())
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    let sha = rest.get(..hex_len)?;
    if !sha.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let label: String = sha.chars().take(7).collect();
    Some((
        MdSpan::Link {
            label,
            target: MdLinkTarget::Commit {
                repo: repo.to_owned(),
                sha: sha.to_owned(),
            },
        },
        hex_len,
    ))
}
