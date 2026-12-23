use std::borrow::Cow;
use std::collections::BTreeMap;

use pulldown_cmark::{Event, Parser};

use super::{
    InlineCodeIndex, MAX_URL_LEN, MdContext, MdSource, MdSpan, count_backticks, flow,
    has_allowed_scheme, is_unsafe_url_char, join_relative_path, line_starts_block, try_parse_fence,
};
use crate::route::percent_decode;

const MAX_TAG_LEN: usize = 16 * 1024;
const MAX_TITLE_LEN: usize = 512;
const MAX_PAREN_DEPTH: usize = 32;

/// Image file in a repository at one revision, with the size its author asked for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MdImage {
    pub repo: String,
    pub git_ref: String,
    pub path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl MdImage {
    /// True when the image comes from one commit, so it can never change.
    #[must_use]
    pub fn is_pinned(&self) -> bool {
        matches!(self.git_ref.len(), 40 | 64) && self.git_ref.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

/// Where a Markdown image points; only [`Self::Repo`] may be drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdImageSource {
    Repo(MdImage),
    External(String),
    Blocked,
}

pub(super) enum Piece<'a> {
    Text(&'a str),
    Image { alt: String, source: MdImageSource },
}

enum Markup<'a> {
    Markdown { alt: &'a str, url: &'a str },
    Html(Vec<(&'a str, &'a str)>),
}

struct Found<'a> {
    start: usize,
    end: usize,
    markup: Markup<'a>,
}

fn find_images<'a>(
    text: &'a str,
    until: usize,
    codes: &InlineCodeIndex,
    source: MdSource,
) -> Vec<Found<'a>> {
    let mut out = Vec::new();
    let Some(block) = text.get(..until) else {
        return out;
    };
    let bytes = block.as_bytes();
    let mut brackets: Vec<(usize, bool)> = Vec::new();
    let mut idx = 0;
    while let Some(&byte) = bytes.get(idx) {
        let mut next = idx + 1;
        match byte {
            b'\\' => next = idx + 2,
            b'`' => {
                next = codes.spans.get(&idx).map_or_else(
                    || idx + count_backticks(block, idx),
                    |&(close, len)| close + len,
                );
            }
            b'\n' if ends_text(block, next, source) => brackets.clear(),
            b'!' if bytes.get(next) == Some(&b'[') => {
                brackets.push((idx, true));
                next = idx + 2;
            }
            b'[' => brackets.push((idx, false)),
            b']' => {
                if let Some((start, true)) = brackets.pop()
                    && bytes.get(next) == Some(&b'(')
                    && let Some((end, url)) = destination(block, idx + 2)
                    && let Some(alt) = block.get(start + 2..idx)
                {
                    let markup = Markup::Markdown { alt, url };
                    out.push(Found { start, end, markup });
                    next = end;
                }
            }
            b'<' => {
                if let Some((end, attrs)) = img_tag(text, idx) {
                    out.push(Found {
                        start: idx,
                        end,
                        markup: Markup::Html(attrs),
                    });
                    next = end;
                }
            }
            _ => {}
        }
        idx = next;
    }
    out
}

fn ends_text(text: &str, line_start: usize, source: MdSource) -> bool {
    let line = text
        .get(line_start..)
        .and_then(|rest| rest.lines().next())
        .unwrap_or_default()
        .trim();
    line.is_empty() || starts_block(line, source)
}

fn starts_block(trimmed: &str, source: MdSource) -> bool {
    line_starts_block(trimmed, source)
        || (source == MdSource::File && flow::opens_item(trimmed, None))
}

fn may_have_image(text: &str) -> bool {
    text.contains("![") || has_img_tag(text)
}

struct LineText<'a> {
    text: String,
    starts: Vec<usize>,
    lines: Vec<&'a str>,
}

impl<'a> LineText<'a> {
    fn new(lines: Vec<&'a str>) -> Self {
        let mut text = String::new();
        let mut starts = Vec::with_capacity(lines.len());
        for line in &lines {
            starts.push(text.len());
            text.push_str(line);
            text.push('\n');
        }
        Self {
            text,
            starts,
            lines,
        }
    }

    fn start(&self, line: usize) -> usize {
        self.starts.get(line).copied().unwrap_or(self.text.len())
    }

    fn line_at(&self, offset: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1)
    }
}

struct BlockStart {
    line: usize,
    offset: usize,
    quoted: bool,
}

struct ImageJoiner<'a> {
    plain: LineText<'a>,
    unquoted: LineText<'a>,
    source: MdSource,
    group_end: usize,
    joined: Vec<Option<&'a str>>,
}

impl<'a> ImageJoiner<'a> {
    fn new(lines: &[&'a str], source: MdSource) -> Self {
        Self {
            plain: LineText::new(lines.to_vec()),
            unquoted: LineText::new(lines.iter().map(|line| without_quote(line)).collect()),
            source,
            group_end: 0,
            joined: vec![None; lines.len()],
        }
    }

    fn join_all(&mut self) {
        let mut line = 0;
        while let Some(raw) = self.plain.lines.get(line) {
            if raw.trim().is_empty() {
                line += 1;
            } else if let Some((_, next)) = try_parse_fence(&self.plain.lines, line) {
                line = next;
            } else {
                line = self.join_from(line);
            }
        }
    }

    fn join_from(&mut self, line: usize) -> usize {
        if self.group_end <= line {
            self.group_end = self.end_of(line, ends_group);
        }
        let quoted = self.plain.lines.get(line).is_some_and(|raw| is_quote(raw));
        let view = if quoted { &self.unquoted } else { &self.plain };
        let mut block = BlockStart {
            line,
            offset: view.start(line),
            quoted,
        };
        loop {
            let (end, rest) = self.join_block(&block);
            let Some(rest) = rest else {
                return end;
            };
            block = rest;
        }
    }

    fn end_of(&self, line: usize, ends: impl Fn(&str) -> bool) -> usize {
        self.plain
            .lines
            .iter()
            .enumerate()
            .skip(line + 1)
            .find(|(_, raw)| ends(raw))
            .map_or(self.plain.lines.len(), |(at, _)| at)
    }

    fn join_block(&mut self, block: &BlockStart) -> (usize, Option<BlockStart>) {
        let quoted = block.quoted;
        let block_end = self
            .end_of(block.line, |raw| {
                ends_group(raw)
                    || (starts_block(raw.trim(), self.source) && !(quoted && is_quote(raw)))
            })
            .min(self.group_end);
        let view = if quoted { &self.unquoted } else { &self.plain };
        let until = view.start(block_end) - block.offset;
        let text = view
            .text
            .get(block.offset..view.start(self.group_end))
            .unwrap_or_default();
        let codes = InlineCodeIndex::build(text.get(..until).unwrap_or_default());
        let mut rest = None;
        for found in find_images(text, until, &codes, self.source) {
            let first = view.line_at(block.offset + found.start);
            let offset = block.offset + found.end;
            let last = view.line_at(offset - 1);
            for line in first + 1..=last {
                if let Some(slot) = self.joined.get_mut(line) {
                    *slot = view.lines.get(line).copied();
                }
            }
            if last >= block_end {
                rest = Some(BlockStart {
                    line: last,
                    offset,
                    quoted,
                });
            }
        }
        (block_end, rest)
    }

    fn into_text(self) -> String {
        let mut out = String::with_capacity(self.plain.text.len());
        for (line, joined) in self.plain.lines.iter().zip(self.joined) {
            if let Some(rest) = joined {
                out.push(' ');
                out.push_str(rest.trim_start());
            } else {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(line);
            }
        }
        out
    }
}

fn is_quote(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

fn without_quote(line: &str) -> &str {
    line.trim_start().strip_prefix('>').unwrap_or(line)
}

fn ends_group(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with("```") || line.starts_with("~~~")
}

pub(super) fn join_image_lines(input: &str, source: MdSource) -> Cow<'_, str> {
    if !may_have_image(input) {
        return Cow::Borrowed(input);
    }
    let lines: Vec<&str> = input.lines().collect();
    let mut joiner = ImageJoiner::new(&lines, source);
    joiner.join_all();
    if joiner.joined.iter().all(Option::is_none) {
        Cow::Borrowed(input)
    } else {
        Cow::Owned(joiner.into_text())
    }
}

#[derive(Debug, Default)]
pub(super) struct ImageIndex {
    spans: BTreeMap<usize, (usize, String, MdImageSource)>,
}

impl ImageIndex {
    pub(super) fn build(text: &str, codes: &InlineCodeIndex, ctx: &MdContext) -> Self {
        if !may_have_image(text) {
            return Self::default();
        }
        let spans = find_images(text, text.len(), codes, ctx.source)
            .into_iter()
            .map(|found| {
                let (alt, source) = match found.markup {
                    Markup::Markdown { alt, url } => {
                        (plain_alt(alt), resolve_image(url, None, None, ctx))
                    }
                    Markup::Html(attrs) => html_image(&attrs, ctx),
                };
                (found.start, (found.end, alt, source))
            })
            .collect();
        Self { spans }
    }

    pub(super) fn end_at(&self, offset: usize) -> Option<usize> {
        self.spans.get(&offset).map(|(end, ..)| *end)
    }

    pub(super) fn token(&self, offset: usize) -> Option<(MdSpan, usize)> {
        let (end, alt, source) = self.spans.get(&offset)?;
        Some((
            MdSpan::Image {
                alt: alt.clone(),
                source: source.clone(),
            },
            end - offset,
        ))
    }
}

pub(super) fn pieces<'a>(text: &'a str, ctx: &MdContext) -> Vec<Piece<'a>> {
    let index = ImageIndex::build(text, &InlineCodeIndex::build(text), ctx);
    let mut out = Vec::new();
    let mut from = 0;
    for (start, (end, alt, source)) in index.spans {
        let Some(before) = text.get(from..start) else {
            continue;
        };
        if !before.is_empty() {
            out.push(Piece::Text(before));
        }
        out.push(Piece::Image { alt, source });
        from = end;
    }
    if let Some(tail) = text.get(from..).filter(|t| !t.is_empty()) {
        out.push(Piece::Text(tail));
    }
    out
}

pub(super) fn has_img_tag(text: &str) -> bool {
    text.match_indices('<')
        .any(|(at, _)| img_name_end(text, at).is_some())
}

fn img_name_end(text: &str, at: usize) -> Option<usize> {
    let end = at + 4;
    let bytes = text.as_bytes();
    (bytes.get(at + 1..end)?.eq_ignore_ascii_case(b"img")
        && bytes
            .get(end)
            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>')))
    .then_some(end)
}

fn img_tag(text: &str, at: usize) -> Option<(usize, Vec<(&str, &str)>)> {
    let (end, attrs) = attributes(text, img_name_end(text, at)?)?;
    let is_marker = |name: &str| name.starts_with(['-', '*', '+', '#']) || starts_with_digit(name);
    let split_by_block =
        text.get(at..end)?.contains('\n') && attrs.iter().any(|(n, _)| is_marker(n));
    (!split_by_block).then_some((end, attrs))
}

fn starts_with_digit(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_digit())
}

fn html_image(attrs: &[(&str, &str)], ctx: &MdContext) -> (String, MdImageSource) {
    let value = |name: &str| {
        attrs
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| unescape(value))
    };
    let alt = value("alt").unwrap_or_default().replace('\n', " ");
    let source = resolve_image(
        &value("src").unwrap_or_default(),
        value("width").as_deref().and_then(pixels),
        value("height").as_deref().and_then(pixels),
        ctx,
    );
    (alt, source)
}

pub(crate) fn attributes(text: &str, from: usize) -> Option<(usize, Vec<(&str, &str)>)> {
    let bytes = text
        .as_bytes()
        .get(..text.len().min(from.saturating_add(MAX_TAG_LEN)))?;
    let skip = |mut at: usize, stop: fn(u8) -> bool| {
        while bytes.get(at).is_some_and(|&b| !stop(b)) {
            at += 1;
        }
        at
    };
    let mut out = Vec::new();
    let mut idx = from;
    loop {
        idx = skip(idx, |b| !b.is_ascii_whitespace() && b != b'/');
        match bytes.get(idx)? {
            b'>' => return Some((idx + 1, out)),
            b'<' => return None,
            _ => {}
        }
        let name_end = skip(idx + 1, |b| {
            b.is_ascii_whitespace() || matches!(b, b'=' | b'/' | b'<' | b'>')
        });
        let name = text.get(idx..name_end)?;
        idx = skip(name_end, |b| !b.is_ascii_whitespace());
        if bytes.get(idx) != Some(&b'=') {
            out.push((name, ""));
            continue;
        }
        idx = skip(idx + 1, |b| !b.is_ascii_whitespace());
        let (start, end) = match bytes.get(idx)? {
            b'"' => (idx + 1, skip(idx + 1, |b| b == b'"')),
            b'\'' => (idx + 1, skip(idx + 1, |b| b == b'\'')),
            _ => (
                idx,
                skip(idx, |b| b.is_ascii_whitespace() || matches!(b, b'<' | b'>')),
            ),
        };
        out.push((name, text.get(start..end)?));
        idx = end + usize::from(start > idx);
    }
}

fn unescape(value: &str) -> String {
    if !value.contains('&') {
        return value.to_owned();
    }
    [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(value.to_owned(), |text, (from, to)| text.replace(from, to))
}

fn pixels(value: &str) -> Option<u32> {
    let value = value.trim();
    let number = value.strip_suffix("px").unwrap_or(value).trim_end();
    let whole = number.split_once('.').map_or(number, |(whole, _)| whole);
    whole.parse().ok().filter(|&n| n > 0)
}

fn destination(text: &str, from: usize) -> Option<(usize, &str)> {
    let bytes = text.as_bytes();
    let spaces = |mut at: usize| {
        while matches!(bytes.get(at), Some(b' ' | b'\t' | b'\n')) {
            at += 1;
        }
        at
    };
    let mut idx = spaces(from);
    let mut start = idx;
    let end;
    if bytes.get(idx) == Some(&b'<') {
        start = idx + 1;
        end = scan_to(bytes, start, b'>', MAX_URL_LEN)?;
        idx = end + 1;
    } else {
        let mut depth = 0usize;
        loop {
            match bytes.get(idx)? {
                b'\\' => idx += 1,
                b'(' if depth == MAX_PAREN_DEPTH => return None,
                b'(' => depth += 1,
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                b if b.is_ascii_whitespace() || b.is_ascii_control() => break,
                _ => {}
            }
            idx += 1;
        }
        end = idx;
    }
    let url = text.get(start..end)?;
    idx = spaces(idx);
    let quote = match bytes.get(idx)? {
        b'"' => Some(b'"'),
        b'\'' => Some(b'\''),
        b'(' => Some(b')'),
        _ => None,
    };
    if let Some(quote) = quote {
        idx = spaces(scan_to(bytes, idx + 1, quote, MAX_TITLE_LEN)? + 1);
    }
    (bytes.get(idx) == Some(&b')')).then_some((idx + 1, url))
}

fn scan_to(bytes: &[u8], from: usize, stop: u8, limit: usize) -> Option<usize> {
    let mut idx = from;
    while idx <= from + limit {
        match *bytes.get(idx)? {
            b'\n' => return None,
            b'\\' => idx += 2,
            b if b == stop => return Some(idx),
            _ => idx += 1,
        }
    }
    None
}

fn plain_alt(raw: &str) -> String {
    if !raw.contains(['*', '_', '~', '`', '[', '<', '&', '\\']) {
        return raw.to_owned();
    }
    let mut alt = String::with_capacity(raw.len());
    for event in Parser::new(raw) {
        match event {
            Event::Text(text) | Event::Code(text) => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak => alt.push(' '),
            _ => {}
        }
    }
    alt
}

pub(super) fn resolve_image(
    src: &str,
    width: Option<u32>,
    height: Option<u32>,
    ctx: &MdContext,
) -> MdImageSource {
    let src = src.trim();
    if src.len() > MAX_URL_LEN || src.starts_with("//") {
        return MdImageSource::Blocked;
    }
    if has_allowed_scheme(src) {
        let is_mail = src
            .as_bytes()
            .first()
            .is_some_and(|b| matches!(b, b'm' | b'M'));
        return if is_mail || src.chars().any(is_unsafe_url_char) {
            MdImageSource::Blocked
        } else {
            MdImageSource::External(src.to_owned())
        };
    }
    repo_path(src, ctx).map_or(MdImageSource::Blocked, |(repo, git_ref, path)| {
        MdImageSource::Repo(MdImage {
            repo,
            git_ref,
            path,
            width,
            height,
        })
    })
}

fn repo_path(src: &str, ctx: &MdContext) -> Option<(String, String, String)> {
    if src.contains(':') {
        return None;
    }
    let path = percent_decode(src.split(['?', '#']).next()?, false)?;
    if path.chars().any(|c| c.is_control() || c == '\\') {
        return None;
    }
    let path = join_relative_path(&ctx.base_dir, &path);
    let git_ref = ctx.commit.as_ref().or(ctx.git_ref.as_ref())?;
    (!path.is_empty() && !git_ref.is_empty()).then_some((ctx.repo.clone()?, git_ref.clone(), path))
}
