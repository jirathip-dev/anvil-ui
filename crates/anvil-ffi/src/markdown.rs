//! A direct Swift projection of the shared Markdown syntax tree.
//! Links are typed destinations. Swift never opens an arbitrary Markdown URL.
use anvil_client::{MdBlock, MdContext, MdLinkTarget, MdSpan, Route, parse_markdown};

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiMdDestination {
    External {
        url: String,
    },
    Tree {
        repo: String,
        rest: String,
    },
    Blob {
        repo: String,
        rest: String,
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

fn destination(target: MdLinkTarget) -> Option<FfiMdDestination> {
    if let MdLinkTarget::External(url) = target {
        return Some(FfiMdDestination::External { url });
    }
    match Route::from_md_link(&target)? {
        Route::Tree {
            repo,
            rest: Some(rest),
        } => Some(FfiMdDestination::Tree { repo, rest }),
        Route::Blob { repo, rest, line } => Some(FfiMdDestination::Blob { repo, rest, line }),
        Route::IssueDetail { repo, number } => Some(FfiMdDestination::Issue { repo, number }),
        Route::Commit { repo, sha } => Some(FfiMdDestination::Commit { repo, sha }),
        _ => None,
    }
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiMdSpan {
    Text {
        value: String,
    },
    Bold {
        value: String,
    },
    Italic {
        value: String,
    },
    Strike {
        value: String,
    },
    Code {
        value: String,
    },
    Link {
        label: String,
        target: Option<FfiMdDestination>,
    },
}

fn spans(parts: Vec<MdSpan>) -> Vec<FfiMdSpan> {
    parts
        .into_iter()
        .map(|span| match span {
            MdSpan::Text(value) => FfiMdSpan::Text { value },
            MdSpan::Bold(value) => FfiMdSpan::Bold { value },
            MdSpan::Italic(value) => FfiMdSpan::Italic { value },
            MdSpan::Strikethrough(value) => FfiMdSpan::Strike { value },
            MdSpan::Code(value) => FfiMdSpan::Code { value },
            MdSpan::Link { label, target } => FfiMdSpan::Link {
                label,
                target: destination(target),
            },
        })
        .collect()
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiMdItem {
    pub checked: Option<bool>,
    pub parts: Vec<FfiMdSpan>,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiMdBlock {
    Heading {
        level: u8,
        parts: Vec<FfiMdSpan>,
    },
    Paragraph {
        parts: Vec<FfiMdSpan>,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    Quote {
        parts: Vec<FfiMdSpan>,
    },
    List {
        ordered: bool,
        items: Vec<FfiMdItem>,
    },
    Table {
        headers: Vec<Vec<FfiMdSpan>>,
        rows: Vec<Vec<Vec<FfiMdSpan>>>,
    },
    Rule,
}

impl From<MdBlock> for FfiMdBlock {
    fn from(block: MdBlock) -> Self {
        match block {
            MdBlock::Heading {
                level,
                spans: parts,
            } => Self::Heading {
                level,
                parts: spans(parts),
            },
            MdBlock::Paragraph(parts) => Self::Paragraph {
                parts: spans(parts),
            },
            MdBlock::CodeBlock { lang, code } => Self::CodeBlock { lang, code },
            MdBlock::Blockquote(parts) => Self::Quote {
                parts: spans(parts),
            },
            MdBlock::List { ordered, items } => Self::List {
                ordered,
                items: items
                    .into_iter()
                    .map(|item| FfiMdItem {
                        checked: item.checked,
                        parts: spans(item.spans),
                    })
                    .collect(),
            },
            MdBlock::Table { headers, rows } => Self::Table {
                headers: headers.into_iter().map(spans).collect(),
                rows: rows
                    .into_iter()
                    .map(|row| row.into_iter().map(spans).collect())
                    .collect(),
            },
            MdBlock::Rule => Self::Rule,
        }
    }
}

/// Resolve article and README links in the same repository context as the other clients.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn markdown_blocks(
    text: String,
    repo: Option<String>,
    git_ref: Option<String>,
    base_dir: String,
    known_dirs: Vec<String>,
    commits_enabled: bool,
) -> Vec<FfiMdBlock> {
    let ctx = MdContext {
        repo,
        git_ref,
        base_dir,
        commits_enabled,
        known_dirs: known_dirs.into_iter().collect(),
    };
    parse_markdown(&text, &ctx)
        .into_iter()
        .map(Into::into)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_links_never_treat_untrusted_schemes_as_external() {
        let blocks = markdown_blocks(
            "## History\n\nSee #7 or [code](main.rs#L3) and [bad](javascript:alert)".into(),
            Some("repo".into()),
            Some("topic".into()),
            "src".into(),
            vec![],
            true,
        );
        assert!(matches!(
            blocks.first(),
            Some(FfiMdBlock::Heading { level: 2, .. })
        ));
        let links: Vec<_> = blocks
            .iter()
            .filter_map(|block| match block {
                FfiMdBlock::Paragraph { parts } => Some(parts),
                _ => None,
            })
            .flatten()
            .filter_map(|span| match span {
                FfiMdSpan::Link { target, .. } => target.as_ref(),
                _ => None,
            })
            .collect();
        assert!(matches!(links.as_slice(), [
            FfiMdDestination::Issue{number:7,..},
            FfiMdDestination::Blob{rest,line:Some(3),..}
        ] if rest == "topic/src/main.rs"));
    }
}
