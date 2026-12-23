use anvil_client::{
    MdContext, MdImage, MdLinkTarget, MdSource, Route, SvgImage,
    markdown::display::{MdBlock, Run, parse_markdown},
};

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

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiMdImage {
    pub repo: String,
    pub git_ref: String,
    pub path: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl From<MdImage> for FfiMdImage {
    fn from(v: MdImage) -> Self {
        Self {
            repo: v.repo,
            git_ref: v.git_ref,
            path: v.path,
            width: v.width,
            height: v.height,
        }
    }
}

impl From<FfiMdImage> for MdImage {
    fn from(v: FfiMdImage) -> Self {
        Self {
            repo: v.repo,
            git_ref: v.git_ref,
            path: v.path,
            width: v.width,
            height: v.height,
        }
    }
}

/// True when the image comes from one commit, so a client may keep it without asking again.
#[must_use]
#[uniffi::export]
pub fn image_is_pinned(image: FfiMdImage) -> bool {
    MdImage::from(image).is_pinned()
}

/// Checked SVG as a `data:` URL for an image element, with its capped size in points.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiImage {
    pub data_url: String,
    pub width: f32,
    pub height: f32,
}

impl FfiImage {
    pub(crate) fn new(svg: &SvgImage, asked: &MdImage) -> Self {
        let (width, height) = svg.drawn_size(asked.width, asked.height);
        Self {
            data_url: svg.data_url(),
            width,
            height,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent inline styles compose in a single attributed Swift text run"
)]
pub struct FfiMdSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub target: Option<FfiMdDestination>,
    /// Image to draw in place of `text`, which holds its alt text.
    pub image: Option<FfiMdImage>,
}

fn spans(parts: Vec<Run>) -> Vec<FfiMdSpan> {
    parts
        .into_iter()
        .map(|part| FfiMdSpan {
            text: part.text,
            bold: part.emphasis.bold,
            italic: part.emphasis.italic,
            strike: part.emphasis.strike,
            code: part.code,
            target: part.target.and_then(destination),
            image: part.image.map(Into::into),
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

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiMdSource {
    Discussion,
    File,
}

impl From<FfiMdSource> for MdSource {
    fn from(source: FfiMdSource) -> Self {
        match source {
            FfiMdSource::Discussion => Self::Discussion,
            FfiMdSource::File => Self::File,
        }
    }
}

/// Where Markdown text belongs: what its links, commit names and images resolve against.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiMdContext {
    #[uniffi(default)]
    pub repo: Option<String>,
    #[uniffi(default)]
    pub git_ref: Option<String>,
    #[uniffi(default)]
    pub commit: Option<String>,
    #[uniffi(default)]
    pub base_dir: String,
    #[uniffi(default)]
    pub known_dirs: Vec<String>,
    #[uniffi(default)]
    pub commits_enabled: bool,
    pub source: FfiMdSource,
}

impl From<FfiMdContext> for MdContext {
    fn from(v: FfiMdContext) -> Self {
        Self {
            repo: v.repo,
            git_ref: v.git_ref,
            commit: v.commit,
            base_dir: v.base_dir,
            commits_enabled: v.commits_enabled,
            known_dirs: v.known_dirs.into_iter().collect(),
            source: v.source.into(),
        }
    }
}

/// Resolve article and README links in the same repository context as the other clients.
#[allow(clippy::needless_pass_by_value, reason = "UniFFI arguments are owned")]
#[uniffi::export]
#[must_use]
pub fn markdown_blocks(text: String, context: FfiMdContext) -> Vec<FfiMdBlock> {
    parse_markdown(&text, &context.into())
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
            FfiMdContext {
                repo: Some("repo".into()),
                git_ref: Some("topic".into()),
                commit: None,
                base_dir: "src".into(),
                known_dirs: vec![],
                commits_enabled: true,
                source: FfiMdSource::Discussion,
            },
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
            .filter_map(|span| span.target.as_ref())
            .collect();
        assert!(matches!(links.as_slice(), [
            FfiMdDestination::Issue{number:7,..},
            FfiMdDestination::Blob{rest,line:Some(3),..}
        ] if rest == "topic/src/main.rs"));
    }

    #[test]
    fn only_file_text_flows_wrapped_lines() {
        let first = |source| {
            markdown_blocks(
                "a code browser,\ncommits".into(),
                FfiMdContext {
                    repo: None,
                    git_ref: None,
                    commit: None,
                    base_dir: String::new(),
                    known_dirs: vec![],
                    commits_enabled: false,
                    source,
                },
            )
            .into_iter()
            .next()
        };
        for (source, want) in [
            (FfiMdSource::File, "a code browser, commits"),
            (FfiMdSource::Discussion, "a code browser,\ncommits"),
        ] {
            assert!(
                matches!(first(source), Some(FfiMdBlock::Paragraph { parts })
                    if matches!(parts.as_slice(), [part] if part.text == want))
            );
        }
    }

    #[test]
    fn images_reach_swift_with_their_commit_size_and_alt_text() {
        let blocks = markdown_blocks(
            "# <img src=\"logo.svg\" width=\"48\" alt=\"mark\"> name".into(),
            FfiMdContext {
                repo: Some("repo".into()),
                git_ref: Some("topic".into()),
                commit: Some("abc1234".into()),
                base_dir: "docs".into(),
                known_dirs: vec![],
                commits_enabled: true,
                source: FfiMdSource::File,
            },
        );
        let [FfiMdBlock::Heading { parts, .. }] = blocks.as_slice() else {
            unreachable!("expected one heading");
        };
        assert!(matches!(parts.as_slice(), [logo, name]
        if logo.text == "mark" && name.text == " name" && name.image.is_none()
            && logo.image == Some(FfiMdImage {
                repo: "repo".into(),
                git_ref: "abc1234".into(),
                path: "docs/logo.svg".into(),
                width: Some(48),
                height: None,
            })));
    }
}
