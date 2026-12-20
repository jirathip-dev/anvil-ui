//! Safe pure-Rust Markdown subset parser matching `dist/@/lib/md.js`.
//!
//! Raw HTML is treated as plain text and only `http://`, `https://`, `mailto:`, and safe
//! relative repository links are parsed as clickable links (`javascript:` etc. stay plain text).

use super::route::Route;

/// Context for resolving `#123` issue/PR autolinks, short-SHA commit links, and relative paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MdContext {
    pub repo: Option<String>,
    pub git_ref: Option<String>,
    pub base_dir: String,
    pub commits_enabled: bool,
}

/// Destination of a parsed Markdown link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    External(String),
    Route(Route),
}

/// Inline styled span inside a Markdown block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdSpan {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    Link { label: String, target: LinkTarget },
}

/// One item in a bullet, numbered, or task list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdListItem {
    pub checked: Option<bool>,
    pub spans: Vec<MdSpan>,
}

/// Top-level block emitted by [`parse_markdown`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        spans: Vec<MdSpan>,
    },
    Paragraph(Vec<MdSpan>),
    CodeBlock {
        lang: String,
        code: String,
    },
    Blockquote(Vec<MdSpan>),
    List {
        ordered: bool,
        items: Vec<MdListItem>,
    },
    Rule,
}

/// Parses Markdown text into safe structured blocks.
#[must_use]
pub(crate) fn parse_markdown(input: &str, ctx: &MdContext) -> Vec<MdBlock> {
    let lines: Vec<&str> = input.lines().collect();
    let mut blocks = Vec::new();
    let mut idx = 0;
    while let Some(&raw) = lines.get(idx) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            idx += 1;
            continue;
        }
        if let Some((block, next)) = try_parse_fence(&lines, idx) {
            blocks.push(block);
            idx = next;
        } else if is_rule(trimmed) {
            blocks.push(MdBlock::Rule);
            idx += 1;
        } else if let Some(heading) = try_parse_heading(trimmed, ctx) {
            blocks.push(heading);
            idx += 1;
        } else if trimmed.starts_with('>') {
            let (block, next) = parse_blockquote(&lines, idx, ctx);
            blocks.push(block);
            idx = next;
        } else if list_marker(trimmed).is_some() {
            let (block, next) = parse_list(&lines, idx, ctx);
            blocks.push(block);
            idx = next;
        } else {
            let (block, next) = parse_paragraph(&lines, idx, ctx);
            blocks.push(block);
            idx = next;
        }
    }
    blocks
}

fn try_parse_fence(lines: &[&str], start: usize) -> Option<(MdBlock, usize)> {
    let first = lines.get(start)?.trim_start();
    let fence_ch = if first.starts_with("```") {
        '`'
    } else if first.starts_with("~~~") {
        '~'
    } else {
        return None;
    };
    let fence_len = first.chars().take_while(|&c| c == fence_ch).count();
    let lang = first
        .get(fence_len..)
        .unwrap_or("")
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_owned();
    let mut body = Vec::new();
    let mut idx = start + 1;
    while let Some(&line) = lines.get(idx) {
        let t = line.trim();
        let closes = t.len() >= fence_len && t.chars().all(|c| c == fence_ch);
        if closes {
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
    if trimmed.len() < 3 {
        return false;
    }
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    matches!(first, '-' | '*' | '_') && trimmed.chars().all(|c| c == first || c == ' ')
}

fn try_parse_heading(trimmed: &str, ctx: &MdContext) -> Option<MdBlock> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = trimmed.get(hashes..)?.strip_prefix(' ')?;
    let level = u8::try_from(hashes).unwrap_or(6);
    Some(MdBlock::Heading {
        level,
        spans: parse_inlines(rest.trim(), ctx),
    })
}

fn parse_blockquote(lines: &[&str], start: usize, ctx: &MdContext) -> (MdBlock, usize) {
    let mut acc = Vec::new();
    let mut idx = start;
    while let Some(&line) = lines.get(idx) {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix('>') else {
            break;
        };
        acc.push(rest.strip_prefix(' ').unwrap_or(rest));
        idx += 1;
    }
    (MdBlock::Blockquote(parse_inlines(&acc.join(" "), ctx)), idx)
}

fn list_marker(trimmed: &str) -> Option<(bool, &str)> {
    for prefix in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return Some((false, rest));
        }
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0
        && let Some(after) = trimmed.get(digits..)
        && let Some(rest) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
    {
        return Some((true, rest));
    }
    None
}

fn parse_list(lines: &[&str], start: usize, ctx: &MdContext) -> (MdBlock, usize) {
    let first_ordered = lines
        .get(start)
        .and_then(|l| list_marker(l.trim_start()))
        .is_some_and(|(ord, _)| ord);
    let mut items = Vec::new();
    let mut idx = start;
    while let Some(&line) = lines.get(idx) {
        let Some((ordered, rest)) = list_marker(line.trim_start()) else {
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
        items.push(MdListItem {
            checked,
            spans: parse_inlines(text, ctx),
        });
        idx += 1;
    }
    (
        MdBlock::List {
            ordered: first_ordered,
            items,
        },
        idx,
    )
}

fn parse_paragraph(lines: &[&str], start: usize, ctx: &MdContext) -> (MdBlock, usize) {
    let mut acc = Vec::new();
    let mut idx = start;
    while let Some(&line) = lines.get(idx) {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("```")
            || trimmed.starts_with("~~~")
            || trimmed.starts_with('>')
            || is_rule(trimmed)
            || try_parse_heading(trimmed, ctx).is_some()
            || list_marker(trimmed).is_some()
        {
            break;
        }
        acc.push(trimmed);
        idx += 1;
    }
    (MdBlock::Paragraph(parse_inlines(&acc.join(" "), ctx)), idx)
}

/// Parses inline Markdown spans (code, bold, italic, links, `#N` and SHA autolinks).
#[must_use]
pub(crate) fn parse_inlines(text: &str, ctx: &MdContext) -> Vec<MdSpan> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut idx = 0;
    while let Some(rest) = text.get(idx..) {
        if rest.is_empty() {
            break;
        }
        if let Some((span, consumed)) = try_inline_token(rest, idx, text, ctx) {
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

fn try_inline_token(
    rest: &str,
    offset: usize,
    full: &str,
    ctx: &MdContext,
) -> Option<(MdSpan, usize)> {
    if rest.starts_with('`') {
        return try_delimited(rest, "`", MdSpan::Code);
    }
    if rest.starts_with("**") {
        return try_delimited(rest, "**", MdSpan::Bold);
    }
    if rest.starts_with('*') && !rest.starts_with("* ") {
        return try_delimited(rest, "*", MdSpan::Italic);
    }
    if rest.starts_with('[')
        && let Some(link) = try_link(rest, ctx)
    {
        return Some(link);
    }
    let at_boundary = offset == 0
        || full
            .get(..offset)
            .and_then(|s| s.chars().next_back())
            .is_some_and(|c| !c.is_alphanumeric() && c != '_');
    if at_boundary {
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

fn try_delimited(rest: &str, delim: &str, build: fn(String) -> MdSpan) -> Option<(MdSpan, usize)> {
    let after = rest.strip_prefix(delim)?;
    let end = after.find(delim)?;
    if end == 0 {
        return None;
    }
    let inner = after.get(..end)?;
    Some((build(inner.to_owned()), delim.len() * 2 + end))
}

fn try_link(rest: &str, ctx: &MdContext) -> Option<(MdSpan, usize)> {
    let close_bracket = rest.find("](")?;
    let label = rest.get(1..close_bracket)?;
    let after = rest.get(close_bracket + 2..)?;
    let close_paren = after.find(')')?;
    let raw_url = after.get(..close_paren)?.trim();
    let target = resolve_link_target(raw_url, ctx)?;
    let display = if label.is_empty() { raw_url } else { label };
    Some((
        MdSpan::Link {
            label: display.to_owned(),
            target,
        },
        close_bracket + 2 + close_paren + 1,
    ))
}

fn resolve_link_target(url: &str, ctx: &MdContext) -> Option<LinkTarget> {
    if url.is_empty() || url.starts_with("//") {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
    {
        return Some(LinkTarget::External(url.to_owned()));
    }
    // Reject any other scheme (e.g. `javascript:`, `data:`, `vbscript:`).
    if url.contains(':') {
        return None;
    }
    let repo = ctx.repo.as_deref()?;
    let git_ref = ctx.git_ref.as_deref()?;
    let (path_part, frag) = url.split_once('#').unwrap_or((url, ""));
    let resolved = join_relative_path(&ctx.base_dir, path_part);
    let is_dir =
        resolved.is_empty() || path_part.ends_with('/') || path_part == "." || path_part == "..";
    let route = if is_dir {
        Route::tree(repo, git_ref, &resolved)
    } else {
        let line = frag
            .strip_prefix('L')
            .and_then(|n| n.split('-').next())
            .and_then(|n| n.parse::<u64>().ok());
        Route::blob(repo, git_ref, &resolved, line)
    };
    Some(LinkTarget::Route(route))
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
            target: LinkTarget::Route(Route::IssueDetail {
                repo: repo.to_owned(),
                number,
            }),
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
    // Require at least one digit and one hex letter to avoid matching plain words like `deadbeef`?
    // Actually require at least one digit so English words like "decaded" don't become commit links.
    if !sha.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let label: String = sha.chars().take(7).collect();
    Some((
        MdSpan::Link {
            label,
            target: LinkTarget::Route(Route::Commit {
                repo: repo.to_owned(),
                sha: sha.to_owned(),
            }),
        },
        hex_len,
    ))
}
