//! Zero-dependency multi-language syntax highlighter with diff emphasis overlay.
//!
//! Produces sorted, non-overlapping UTF-8 byte ranges shared across Web, Desktop, and iOS.

use crate::diff::EmphasisSpan;

/// Supported syntax highlighting languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxLang {
    Rust,
    JavaScript,
    Swift,
    Python,
    Go,
    CStyle,
    Shell,
    Json,
    Toml,
    Yaml,
    Html,
    Css,
    Sql,
    Plain,
}

impl SyntaxLang {
    /// Detects language from a file path or markdown fence language tag.
    #[must_use]
    pub fn from_path_or_tag(input: &str) -> Self {
        let lower = input.trim().to_ascii_lowercase();
        let ext = lower
            .rsplit('/')
            .next()
            .and_then(|name| name.rsplit_once('.').map(|(_, e)| e))
            .unwrap_or(lower.as_str());
        match ext {
            "rs" | "rust" => Self::Rust,
            "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "javascript" | "typescript" => {
                Self::JavaScript
            }
            "swift" => Self::Swift,
            "py" | "pyi" | "python" => Self::Python,
            "go" | "golang" => Self::Go,
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "m" | "mm" | "java" | "kt" | "cs" => {
                Self::CStyle
            }
            "sh" | "bash" | "zsh" | "fish" | "shell" => Self::Shell,
            "json" | "jsonc" | "webmanifest" => Self::Json,
            "toml" => Self::Toml,
            "yml" | "yaml" => Self::Yaml,
            "html" | "htm" | "xml" | "svg" => Self::Html,
            "css" | "scss" => Self::Css,
            "sql" => Self::Sql,
            _ => Self::Plain,
        }
    }

    const fn line_comment_prefix(self) -> Option<&'static str> {
        match self {
            Self::Rust | Self::JavaScript | Self::Swift | Self::Go | Self::CStyle | Self::Css => {
                Some("//")
            }
            Self::Python | Self::Shell | Self::Toml | Self::Yaml => Some("#"),
            Self::Sql => Some("--"),
            Self::Json | Self::Html | Self::Plain => None,
        }
    }
}

/// Semantic syntax token category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    Type,
    String,
    Comment,
    Number,
    Macro,
}

/// One highlighted UTF-8 byte range `[start, end)` within a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
    pub emphasized: bool,
}

/// Lossless runs for text renderers. Slicing happens once, on Rust UTF-8 boundaries.
/// Native UTF-16 and grapheme indexing can otherwise shift inline diff emphasis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeRun<'a> {
    pub text: &'a str,
    pub kind: TokenKind,
    pub emphasized: bool,
}

#[must_use]
pub fn code_runs(lang: SyntaxLang, text: &str, emphasis: Option<EmphasisSpan>) -> Vec<CodeRun<'_>> {
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let mut offset = 0;
        let spans = highlight_diff_line(lang, line, emphasis);
        for span in spans {
            let Some(piece) = line.get(span.start..span.end) else {
                continue;
            };
            if let Some(gap) = line.get(offset..span.start).filter(|s| !s.is_empty()) {
                out.push(CodeRun {
                    text: gap,
                    kind: TokenKind::Plain,
                    emphasized: false,
                });
            }
            out.push(CodeRun {
                text: piece,
                kind: span.kind,
                emphasized: span.emphasized,
            });
            offset = span.end;
        }
        if let Some(tail) = line.get(offset..).filter(|s| !s.is_empty()) {
            out.push(CodeRun {
                text: tail,
                kind: TokenKind::Plain,
                emphasized: false,
            });
        }
    }
    out
}

/// Highlights a single line of code into sorted, non-overlapping byte spans.
#[must_use]
pub fn highlight_line(lang: SyntaxLang, line: &str) -> Vec<HighlightSpan> {
    if line.is_empty() || lang == SyntaxLang::Plain {
        return Vec::new();
    }
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let (next, kind) = scan_next_token(lang, line, bytes, i);
        if let Some(k) = kind {
            push_span(&mut spans, i, next, k);
        }
        i = next;
    }
    spans
}

fn scan_next_token(
    lang: SyntaxLang,
    line: &str,
    bytes: &[u8],
    i: usize,
) -> (usize, Option<TokenKind>) {
    if lang
        .line_comment_prefix()
        .is_some_and(|p| line.get(i..).is_some_and(|s| s.starts_with(p)))
    {
        return (bytes.len(), Some(TokenKind::Comment));
    }
    if line.get(i..).is_some_and(|s| s.starts_with("/*")) {
        let end = line
            .get(i + 2..)
            .and_then(|s| s.find("*/").map(|p| i + 4 + p))
            .unwrap_or(bytes.len());
        return (end, Some(TokenKind::Comment));
    }
    let Some(&b) = bytes.get(i) else {
        return (bytes.len(), None);
    };
    scan_byte_token(lang, line, bytes, i, b)
}

fn scan_byte_token(
    lang: SyntaxLang,
    line: &str,
    bytes: &[u8],
    i: usize,
    b: u8,
) -> (usize, Option<TokenKind>) {
    if b == b'"'
        || (b == b'\'' && lang != SyntaxLang::Rust)
        || (b == b'`' && lang == SyntaxLang::JavaScript)
    {
        return (scan_string(bytes, i, b), Some(TokenKind::String));
    }
    if b == b'\'' && lang == SyntaxLang::Rust {
        let end = scan_rust_quote(bytes, i);
        let kind = if end > i + 1 && bytes.get(end - 1) == Some(&b'\'') {
            TokenKind::String
        } else {
            TokenKind::Type
        };
        return (end, Some(kind));
    }
    if b.is_ascii_digit() {
        return (scan_number(bytes, i), Some(TokenKind::Number));
    }
    if b == b'#'
        && lang == SyntaxLang::Rust
        && line
            .get(i..)
            .is_some_and(|s| s.starts_with("#[") || s.starts_with("#!["))
    {
        let end = line
            .get(i..)
            .and_then(|s| s.find(']').map(|p| i + p + 1))
            .unwrap_or(bytes.len());
        return (end, Some(TokenKind::Macro));
    }
    if b == b'@'
        && matches!(
            lang,
            SyntaxLang::Swift | SyntaxLang::Python | SyntaxLang::JavaScript
        )
    {
        return (scan_ident(bytes, i + 1), Some(TokenKind::Macro));
    }
    if is_ident_start(b) {
        let end = scan_ident(bytes, i);
        if lang == SyntaxLang::Rust && bytes.get(end) == Some(&b'!') {
            return (end + 1, Some(TokenKind::Macro));
        }
        return (end, classify_word(lang, line.get(i..end).unwrap_or("")));
    }
    (next_char_boundary(line, i), None)
}

/// Highlights a diff line and overlays an optional char-indexed [`EmphasisSpan`].
#[must_use]
pub fn highlight_diff_line(
    lang: SyntaxLang,
    line: &str,
    emphasis: Option<EmphasisSpan>,
) -> Vec<HighlightSpan> {
    let base = highlight_line(lang, line);
    let Some(em_range) = emphasis.and_then(|span| char_span_to_bytes(line, span)) else {
        return base;
    };
    overlay_emphasis(&base, line.len(), em_range.0, em_range.1)
}

fn overlay_emphasis(
    base: &[HighlightSpan],
    len: usize,
    em_start: usize,
    em_end: usize,
) -> Vec<HighlightSpan> {
    let mut cuts = vec![0, len, em_start, em_end];
    for span in base {
        cuts.push(span.start);
        cuts.push(span.end);
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut out = Vec::new();
    // Both inputs are sorted. A second scan for every token makes long diffs quadratic.
    let mut cursor = base.iter().peekable();
    for pair in cuts.windows(2) {
        let Some(&a) = pair.first() else { continue };
        let Some(&b) = pair.get(1) else { continue };
        if a >= b {
            continue;
        }
        while cursor.peek().is_some_and(|s| s.end <= a) {
            cursor.next();
        }
        let kind = cursor
            .peek()
            .filter(|s| s.start <= a && b <= s.end)
            .map_or(TokenKind::Plain, |s| s.kind);
        let emphasized = a >= em_start && b <= em_end;
        if kind != TokenKind::Plain || emphasized {
            out.push(HighlightSpan {
                start: a,
                end: b,
                kind,
                emphasized,
            });
        }
    }
    out
}

fn char_span_to_bytes(line: &str, span: EmphasisSpan) -> Option<(usize, usize)> {
    let start_ch = usize::try_from(span.start).ok()?;
    let end_ch = usize::try_from(span.end).ok()?;
    if end_ch <= start_ch {
        return None;
    }
    let mut start_byte = None;
    let mut end_byte = None;
    for (idx, (byte_idx, _)) in line.char_indices().enumerate() {
        if idx == start_ch {
            start_byte = Some(byte_idx);
        }
        if idx == end_ch {
            end_byte = Some(byte_idx);
            break;
        }
    }
    let start = start_byte?;
    let end = end_byte.unwrap_or(line.len());
    (end > start).then_some((start, end))
}

fn push_span(spans: &mut Vec<HighlightSpan>, start: usize, end: usize, kind: TokenKind) {
    if end > start {
        spans.push(HighlightSpan {
            start,
            end,
            kind,
            emphasized: false,
        });
    }
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    s.get(idx..)
        .and_then(|tail| tail.chars().next())
        .map_or(s.len(), |c| idx + c.len_utf8())
}

const fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

const fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn scan_ident(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while let Some(&b) = bytes.get(i) {
        if !is_ident_continue(b) {
            break;
        }
        i += 1;
    }
    i
}

fn scan_number(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while let Some(&b) = bytes.get(i) {
        if !(b.is_ascii_hexdigit() || matches!(b, b'_' | b'.' | b'x' | b'X' | b'o' | b'b')) {
            break;
        }
        i += 1;
    }
    i
}

fn scan_string(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while let Some(&b) = bytes.get(i) {
        if b == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn scan_rust_quote(bytes: &[u8], start: usize) -> usize {
    if bytes.get(start + 1) == Some(&b'\\') {
        let mut i = start + 2;
        while let Some(&b) = bytes.get(i) {
            i += 1;
            if b == b'\'' {
                return i;
            }
        }
        return (start + 1).min(bytes.len());
    }
    if bytes.get(start + 2) == Some(&b'\'') {
        return start + 3;
    }
    scan_ident(bytes, start + 1)
}

fn classify_word(lang: SyntaxLang, word: &str) -> Option<TokenKind> {
    if is_keyword(lang, word) {
        return Some(TokenKind::Keyword);
    }
    if is_type_name(lang, word) {
        return Some(TokenKind::Type);
    }
    None
}

fn is_type_name(lang: SyntaxLang, word: &str) -> bool {
    let first_upper = word.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
        && word.bytes().any(|b| b.is_ascii_lowercase());
    match lang {
        SyntaxLang::Rust => {
            first_upper
                || matches!(
                    word,
                    "bool"
                        | "char"
                        | "str"
                        | "u8"
                        | "u16"
                        | "u32"
                        | "u64"
                        | "u128"
                        | "usize"
                        | "i8"
                        | "i16"
                        | "i32"
                        | "i64"
                        | "i128"
                        | "isize"
                        | "f32"
                        | "f64"
                )
        }
        SyntaxLang::Go => {
            first_upper
                || matches!(
                    word,
                    "bool"
                        | "byte"
                        | "error"
                        | "int"
                        | "int32"
                        | "int64"
                        | "rune"
                        | "string"
                        | "uint"
                        | "uint32"
                        | "uint64"
                        | "any"
                )
        }
        SyntaxLang::JavaScript | SyntaxLang::Swift | SyntaxLang::Python | SyntaxLang::CStyle => {
            first_upper
        }
        _ => false,
    }
}

const RUST_KW: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
];
const JS_KW: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "of",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "yield",
];
const SWIFT_KW: &[&str] = &[
    "actor",
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "continue",
    "default",
    "defer",
    "do",
    "else",
    "enum",
    "extension",
    "false",
    "for",
    "func",
    "guard",
    "if",
    "import",
    "in",
    "init",
    "internal",
    "is",
    "let",
    "nil",
    "open",
    "private",
    "protocol",
    "public",
    "repeat",
    "return",
    "self",
    "Self",
    "some",
    "static",
    "struct",
    "switch",
    "throw",
    "throws",
    "true",
    "try",
    "typealias",
    "var",
    "where",
    "while",
];
const PY_KW: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while",
    "with", "yield",
];
const GO_KW: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "false",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "nil",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "true",
    "type",
    "var",
];
const C_KW: &[&str] = &[
    "auto",
    "bool",
    "break",
    "case",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "false",
    "float",
    "for",
    "if",
    "inline",
    "int",
    "long",
    "namespace",
    "new",
    "nullptr",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "template",
    "this",
    "true",
    "typedef",
    "typename",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
];
const SH_KW: &[&str] = &[
    "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if", "in",
    "local", "return", "set", "then", "until", "while",
];
const SQL_KW: &[&str] = &[
    "SELECT", "FROM", "WHERE", "INSERT", "INTO", "UPDATE", "DELETE", "CREATE", "TABLE", "INDEX",
    "JOIN", "LEFT", "RIGHT", "INNER", "ON", "AND", "OR", "NOT", "NULL", "ORDER", "BY", "GROUP",
    "LIMIT", "AS", "VALUES", "SET", "PRIMARY", "KEY",
];

fn is_keyword(lang: SyntaxLang, word: &str) -> bool {
    match lang {
        SyntaxLang::Rust => RUST_KW.contains(&word),
        SyntaxLang::JavaScript => JS_KW.contains(&word),
        SyntaxLang::Swift => SWIFT_KW.contains(&word),
        SyntaxLang::Python => PY_KW.contains(&word),
        SyntaxLang::Go => GO_KW.contains(&word),
        SyntaxLang::CStyle => C_KW.contains(&word),
        SyntaxLang::Shell => SH_KW.contains(&word),
        SyntaxLang::Json | SyntaxLang::Toml | SyntaxLang::Yaml => {
            matches!(word, "true" | "false" | "null" | "yes" | "no")
        }
        SyntaxLang::Sql => SQL_KW.contains(&word.to_ascii_uppercase().as_str()),
        SyntaxLang::Html | SyntaxLang::Css | SyntaxLang::Plain => false,
    }
}

#[cfg(test)]
mod rendering_tests {
    use super::*;
    #[test]
    fn clients_receive_lossless_bytes_and_scalar_emphasis() {
        let source = "let e\u{301} = \"🐎\"; // ไทย\nlet n = 42;\n";
        let runs = code_runs(SyntaxLang::Rust, source, None);
        assert_eq!(runs.iter().map(|s| s.text).collect::<String>(), source);
        assert!(
            runs.iter()
                .any(|s| s.kind == TokenKind::Keyword && s.text == "let")
        );
        assert!(
            runs.iter()
                .any(|s| s.kind == TokenKind::Number && s.text == "42")
        );
        let diff = "e\u{301}🐎 + 42";
        let marked = code_runs(
            SyntaxLang::Rust,
            diff,
            Some(EmphasisSpan { start: 2, end: 3 }),
        );
        assert_eq!(
            marked
                .iter()
                .filter(|s| s.emphasized)
                .map(|s| s.text)
                .collect::<String>(),
            "🐎"
        );
        assert_eq!(marked.iter().map(|s| s.text).collect::<String>(), diff);
        for sample in ["", " ", "a\n\n", "🪴", "a\r\nb", "<b>text</b>"] {
            assert_eq!(
                code_runs(SyntaxLang::Plain, sample, None)
                    .iter()
                    .map(|s| s.text)
                    .collect::<String>(),
                sample
            );
        }
    }
}
