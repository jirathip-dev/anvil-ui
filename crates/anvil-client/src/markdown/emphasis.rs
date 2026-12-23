use std::collections::{HashMap, HashSet};

use super::{ImageIndex, LinkIndex, MdContext, MdSpan, at_word_boundary, try_link};

#[derive(Debug, Default)]
pub(super) struct EmphasisIndex {
    run_end: Vec<usize>,
    tick_runs: HashMap<usize, Vec<usize>>,
    dead: HashSet<(u8, usize, usize)>,
}

pub(super) struct Links<'a> {
    pub(super) index: &'a mut LinkIndex,
    pub(super) images: &'a ImageIndex,
    pub(super) ctx: &'a MdContext,
}

impl Links<'_> {
    fn label_end(&mut self, full: &str, open: usize) -> Option<usize> {
        try_link(full, open, self.index, self.ctx)?;
        self.index.get(full, open).map(|m| m.close_bracket)
    }
}

enum MarkerRun {
    Close(usize),
    Mismatch,
    ToggleNested,
    Skip,
}

impl EmphasisIndex {
    pub(super) fn build(text: &str) -> Self {
        let bytes = text.as_bytes();
        if !bytes.iter().any(|b| matches!(b, b'*' | b'_' | b'~')) {
            return Self::default();
        }
        let mut run_end = Vec::with_capacity(bytes.len());
        let mut end = bytes.len();
        for (i, b) in bytes.iter().enumerate().rev() {
            if bytes.get(i + 1) != Some(b) {
                end = i + 1;
            }
            run_end.push(end);
        }
        run_end.reverse();
        let mut tick_runs: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut i = 0;
        while let Some(&end) = run_end.get(i) {
            if bytes.get(i) == Some(&b'`') {
                tick_runs.entry(end - i).or_default().push(i);
            }
            i = end;
        }
        Self {
            run_end,
            tick_runs,
            dead: HashSet::new(),
        }
    }

    pub(super) fn try_token(
        &mut self,
        full: &str,
        offset: usize,
        links: &mut Links<'_>,
    ) -> Option<(MdSpan, usize)> {
        let rest = full.get(offset..)?;
        let (mut delim, mut build): (&str, fn(String) -> MdSpan) = if rest.starts_with("**") {
            ("**", MdSpan::Bold)
        } else if rest.starts_with("__") {
            ("__", MdSpan::Bold)
        } else if rest.starts_with("~~") {
            ("~~", MdSpan::Strikethrough)
        } else if rest.starts_with('*') && !rest.starts_with("* ") {
            ("*", MdSpan::Italic)
        } else if rest.starts_with('_') && !rest.starts_with("_ ") && at_word_boundary(offset, full)
        {
            ("_", MdSpan::Italic)
        } else {
            return None;
        };
        let (mut end, mismatched) =
            self.closing_delimiter(full, offset + delim.len(), delim, links)?;
        if mismatched
            && let Some(single) = delim.get(..1)
            && let Some((single_end, _)) = self.closing_delimiter(full, offset + 1, single, links)
            && single_end > 0
        {
            delim = single;
            build = MdSpan::Italic;
            end = single_end;
        }
        if end == 0 {
            return None;
        }
        let from = offset + delim.len();
        let inner = full.get(from..from + end)?;
        Some((build(inner.to_owned()), delim.len() * 2 + end))
    }

    fn run_len(&self, at: usize) -> usize {
        self.run_end.get(at).map_or(0, |&end| end - at)
    }

    fn closing_delimiter(
        &mut self,
        full: &str,
        from: usize,
        delim: &str,
        links: &mut Links<'_>,
    ) -> Option<(usize, bool)> {
        let bytes = full.as_bytes();
        let marker = *delim.as_bytes().first()?;
        let key = |at: usize| (marker, delim.len(), at);
        let mut visited = Vec::new();
        let mut nested_open = false;
        let mut abutting = None;
        let mut i = from;
        while let Some(&b) = bytes.get(i) {
            if self.dead.contains(&key(i)) {
                break;
            }
            visited.push(i);
            if b == b'\\' {
                i += 2;
            } else if b == b'`' {
                let after = i + self.run_len(i);
                let end = self.skip_code_span(i);
                if end > after && abutting.is_none() && bytes.get(after) == Some(&marker) {
                    abutting = self.close_at(delim, after, from, nested_open);
                }
                i = end;
            } else if matches!(b, b'!' | b'<')
                && let Some(end) = links.images.end_at(i)
            {
                i = end;
            } else if b == b'['
                && let Some(close_bracket) = links.label_end(full, i)
            {
                i = close_bracket + 1;
            } else if b == marker {
                let run = self.run_len(i);
                match classify_marker_run(delim, run, nested_open) {
                    MarkerRun::ToggleNested => nested_open = !nested_open,
                    MarkerRun::Skip => {}
                    _ => return self.close_at(delim, i, from, nested_open),
                }
                i += run;
            } else {
                i += 1;
            }
        }
        if abutting.is_none() {
            self.dead.extend(visited.into_iter().map(key));
        }
        abutting
    }

    fn close_at(&self, delim: &str, at: usize, from: usize, nested: bool) -> Option<(usize, bool)> {
        match classify_marker_run(delim, self.run_len(at), nested) {
            MarkerRun::Close(shift) => Some((at - from + shift, false)),
            MarkerRun::Mismatch => Some((at - from, true)),
            MarkerRun::ToggleNested | MarkerRun::Skip => None,
        }
    }

    fn skip_code_span(&self, start: usize) -> usize {
        let open = self.run_len(start);
        let after = start + open;
        self.tick_runs
            .get(&open)
            .and_then(|starts| starts.get(starts.partition_point(|&s| s < after)))
            .map_or(after, |&close| close + open)
    }
}

fn classify_marker_run(delim: &str, run: usize, nested_open: bool) -> MarkerRun {
    match (delim, run) {
        ("~~", 1) => MarkerRun::Skip,
        ("**" | "__", 1) | ("*" | "_", 2) => MarkerRun::ToggleNested,
        ("**" | "__", 2) if nested_open => MarkerRun::Mismatch,
        ("**" | "__", 3..) if nested_open => MarkerRun::Close(1),
        ("*" | "_", 3..) if nested_open => MarkerRun::Close(2),
        _ => MarkerRun::Close(0),
    }
}
