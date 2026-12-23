use super::{
    Fence, InlineCodeIndex, MdBlock, MdSource, count_backticks, is_heading, is_rule,
    is_table_separator, split_marker,
};

const CODE_INDENT: usize = 4;
const BLANKS: [char; 2] = [' ', '\t'];

fn column_after_blanks(text: &str, column: usize) -> usize {
    text.chars()
        .take_while(|ch| BLANKS.contains(ch))
        .fold(column, |at, ch| match ch {
            '\t' => (at / CODE_INDENT + 1) * CODE_INDENT,
            _ => at + 1,
        })
}

pub(super) fn indent(line: &str) -> usize {
    column_after_blanks(line, 0)
}

pub(super) struct Item<'a> {
    pub(super) ordered: bool,
    pub(super) text: &'a str,
    pub(super) content: usize,
}

pub(super) fn item(line: &str) -> Option<Item<'_>> {
    let marker = line.trim_start();
    let (ordered, rest) = split_marker(marker)?;
    let text = rest.trim_start_matches(BLANKS);
    if !text.is_empty() && text.len() == rest.len() {
        return None;
    }
    let marker_end = indent(line) + marker.len() - rest.len();
    let content = column_after_blanks(rest, marker_end);
    let starts_with_code = content > marker_end + CODE_INDENT;
    Some(if text.is_empty() || starts_with_code {
        Item {
            ordered,
            text: rest.get(1..).unwrap_or_default(),
            content: marker_end + 1,
        }
    } else {
        Item {
            ordered,
            text,
            content,
        }
    })
}

pub(super) fn opens_item(line: &str, content: Option<usize>) -> bool {
    item(line).is_some_and(|item| {
        !item.ordered
            || !item.text.trim().is_empty()
            || content.is_some_and(|content| indent(line) < content || line.ends_with(BLANKS))
    })
}

#[derive(Default)]
pub(super) struct Nesting {
    items: Vec<usize>,
    in_text: bool,
    code_end: usize,
}

impl Nesting {
    pub(super) fn blank(&mut self) {
        self.in_text = false;
    }

    pub(super) fn code_end(&mut self, lines: &[&str], idx: usize) -> Option<usize> {
        if idx < self.code_end {
            return Some(self.code_end);
        }
        let start = indent(lines.get(idx)?);
        let code = self.enter(start);
        if self.in_text || start < code {
            return None;
        }
        let more = lines.iter().skip(idx);
        self.code_end = idx
            + more
                .take_while(|line| !line.trim().is_empty() && indent(line) >= code)
                .count();
        Some(self.code_end)
    }

    pub(super) fn follow(&mut self, block: &MdBlock, lines: &[&str]) {
        self.in_text = matches!(block, MdBlock::Paragraph(_) | MdBlock::List { .. });
        if matches!(block, MdBlock::List { .. }) {
            for line in lines {
                if opens_item(line, self.items.last().copied())
                    && let Some(item) = item(line)
                    && indent(line) < self.enter(indent(line))
                {
                    self.items.push(item.content);
                }
            }
        }
    }

    fn enter(&mut self, indent: usize) -> usize {
        while self.items.pop_if(|content| indent < *content).is_some() {}
        self.items.last().copied().unwrap_or(0) + CODE_INDENT
    }
}

#[derive(Default)]
pub(super) struct Joiner<'a> {
    parts: Vec<String>,
    run: Vec<&'a str>,
    fence: Option<Fence>,
    in_table: bool,
}

impl<'a> Joiner<'a> {
    pub(super) fn push(&mut self, line: &'a str) {
        let trimmed = line.trim();
        let fence = match self.fence {
            Some(open) => (!open.closed_by(trimmed)).then_some(open),
            None => Fence::open(trimmed),
        };
        let fenced = self.fence.is_some() || fence.is_some();
        self.in_table =
            !fenced && (self.in_table && trimmed.contains('|') || self.take_table_header(line));
        let literal = fenced
            || self.in_table
            || trimmed.starts_with('|')
            || trimmed.bytes().all(|b| b == b'=')
            || is_rule(trimmed)
            || is_heading(trimmed, MdSource::File)
            || (self.run.is_empty() && indent(line) >= CODE_INDENT);
        if literal || trimmed.starts_with('>') || self.breaks_before(line) {
            self.flush();
        }
        if literal {
            self.parts.push(line.to_owned());
        } else {
            self.run.push(line);
        }
        self.fence = fence;
    }

    pub(super) fn push_lazy(&mut self, line: &'a str) {
        if self.breaks_before(line) {
            self.flush();
        }
        self.run.push(line);
    }

    fn take_table_header(&mut self, separator: &str) -> bool {
        if !is_table_separator(separator) || self.breaks_before(separator) {
            return false;
        }
        let Some(header) = self.run.pop_if(|line| line.contains('|')) else {
            let above = self.parts.last().filter(|_| self.run.is_empty());
            return above.is_some_and(|line| line.trim_start().starts_with('|'));
        };
        self.flush();
        self.parts.push(header.to_owned());
        true
    }

    pub(super) fn ends_in_text(&self) -> bool {
        !self.run.is_empty()
    }

    pub(super) fn breaks_before(&self, line: &str) -> bool {
        let item = self.run.first().and_then(|first| {
            let item = item(first)?;
            let empty = self.run.len() == 1 && item.text.trim().is_empty();
            Some((item.content, empty))
        });
        opens_item(line, item.map(|(content, _)| content))
            || item.is_some_and(|(content, empty)| empty && indent(line) < content)
    }

    pub(super) fn finish(mut self) -> String {
        self.flush();
        self.parts.join("\n")
    }

    fn flush(&mut self) {
        if !self.run.is_empty() {
            let lines: Vec<&str> = self.run.iter().map(|line| line.trim_start()).collect();
            self.parts.push(unwrap_lines(&lines.join("\n")));
            self.run.clear();
        }
    }
}

fn unwrap_lines(text: &str) -> String {
    let text = text.trim_end();
    let codes = InlineCodeIndex::build(text);
    let mut out = String::with_capacity(text.len());
    let mut idx = 0;
    while let Some(rest) = text.get(idx..)
        && let Some(ch) = rest.chars().next()
    {
        let mut taken = ch.len_utf8();
        if rest.starts_with("\\\n") {
            out.push('\n');
            taken = 2;
        } else if ch == '\n' {
            let deliberate = out.ends_with("  ");
            out.truncate(out.trim_end_matches([' ', '\t']).len());
            out.push(if deliberate { '\n' } else { ' ' });
        } else {
            if rest.starts_with("\\\\") || rest.starts_with("\\`") {
                taken = 2;
            } else if ch == '`' {
                taken = codes
                    .match_span(text, idx)
                    .map_or_else(|| count_backticks(text, idx), |(_, len)| len);
            }
            out.push_str(&rest.get(..taken).unwrap_or(rest).replace('\n', " "));
        }
        idx += taken;
    }
    out
}
