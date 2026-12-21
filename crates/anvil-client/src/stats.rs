//! Language color slot assignment and stacked SVG bar geometry for code stats.
//!
//! Shared across Web WASM (`crates/anvil-web`), macOS GPUI (`crates/anvil-desktop`), and iOS.

use std::collections::HashSet;

use crate::fmt::format_stats_pct;
use crate::models::{LanguageStat, LocSummary};

/// Semantic CSS color slot suffixes (`k-a`, `k-link`, `k-g`, `k-p`, `k-c`, `k-r`).
pub const SLOTS: [&str; 6] = ["a", "link", "g", "p", "c", "r"];

fn preferred_slot(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "rust" => Some("a"),
        "swift" | "html" => Some("r"),
        "typescript" | "python" => Some("link"),
        "javascript" => Some("g"),
        "css" | "markdown" => Some("p"),
        "shell" | "go" | "toml" | "json" | "yaml" => Some("c"),
        _ => None,
    }
}

/// Assigns a deterministic CSS slot (`a`, `link`, `g`, `p`, `c`, `r`, or `o` for overflow)
/// to each language name in order.
#[must_use]
pub fn language_slots(names: &[&str]) -> Vec<&'static str> {
    let mut used = HashSet::new();
    let mut out = Vec::with_capacity(names.len());
    for &name in names {
        let want = preferred_slot(name);
        let chosen = want
            .filter(|s| !used.contains(*s))
            .or_else(|| SLOTS.iter().copied().find(|s| !used.contains(*s)));
        if let Some(slot) = chosen {
            used.insert(slot);
            out.push(slot);
        } else {
            out.push("o");
        }
    }
    out
}

/// One language row normalized and sorted largest-first with its assigned color slot.
#[derive(Debug, Clone, PartialEq)]
pub struct LanguageRow {
    pub name: String,
    pub loc: u64,
    pub bytes: u64,
    pub files: u64,
    pub pct: f64,
    pub cls: &'static str,
}

/// One category row for the production/test/docs/config split bar.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitPart {
    pub name: &'static str,
    pub loc: u64,
    pub pct: f64,
    pub cls: &'static str,
}

/// One SVG `<rect>` segment inside a `0..100` `viewBox`.
#[derive(Debug, Clone, PartialEq)]
pub struct BarSegment {
    pub cls: &'static str,
    pub x: f64,
    pub w: f64,
    pub label: String,
}

/// Sorts languages largest-first, computes percentages, and assigns color slots.
#[must_use]
pub fn normalize_languages(raw: &[LanguageStat]) -> Vec<LanguageRow> {
    let mut filtered: Vec<&LanguageStat> = raw
        .iter()
        .filter(|l| !l.language.is_empty() && l.loc > 0)
        .collect();
    filtered.sort_by(|a, b| b.loc.cmp(&a.loc).then_with(|| a.language.cmp(&b.language)));
    let total: u64 = filtered.iter().map(|l| l.loc).sum();
    let names: Vec<&str> = filtered.iter().map(|l| l.language.as_str()).collect();
    let assigned = language_slots(&names);
    filtered
        .into_iter()
        .zip(assigned)
        .map(|(l, cls)| LanguageRow {
            name: l.language.clone(),
            loc: l.loc,
            bytes: l.bytes,
            files: l.files,
            pct: share(l.loc, total),
            cls,
        })
        .collect()
}

/// Builds the 4-part `(prod, test, docs, config)` split and effective `test_pct`.
#[must_use]
pub fn normalize_loc_split(loc: &LocSummary) -> (Vec<SplitPart>, Option<f64>) {
    let sum = loc
        .prod_loc
        .saturating_add(loc.test_loc)
        .saturating_add(loc.docs_loc)
        .saturating_add(loc.config_loc);
    let code = loc.prod_loc.saturating_add(loc.test_loc);
    let test_pct = if code > 0 {
        Some(share(loc.test_loc, code))
    } else if loc.test_pct.is_finite() && loc.test_pct >= 0.0 {
        Some(loc.test_pct)
    } else {
        None
    };
    let parts = vec![
        SplitPart {
            name: "prod",
            loc: loc.prod_loc,
            pct: share(loc.prod_loc, sum),
            cls: "link",
        },
        SplitPart {
            name: "test",
            loc: loc.test_loc,
            pct: share(loc.test_loc, sum),
            cls: "g",
        },
        SplitPart {
            name: "docs",
            loc: loc.docs_loc,
            pct: share(loc.docs_loc, sum),
            cls: "p",
        },
        SplitPart {
            name: "config",
            loc: loc.config_loc,
            pct: share(loc.config_loc, sum),
            cls: "a",
        },
    ];
    (parts, test_pct)
}

/// Converts `(name, pct, cls)` parts into stacked `0..100` SVG segments, collapsing overflow `"o"`
/// parts into one trailing `"other"` segment.
#[must_use]
pub fn bar_segments<'a>(
    parts: impl Iterator<Item = (&'a str, f64, &'static str)>,
) -> Vec<BarSegment> {
    let mut shown: Vec<(&'a str, f64, &'static str)> = Vec::new();
    let mut other_pct = 0.0_f64;
    for (name, pct, cls) in parts {
        if !pct.is_finite() || pct <= 0.0 {
            continue;
        }
        if cls == "o" {
            other_pct += pct;
        } else {
            shown.push((name, pct, cls));
        }
    }
    if other_pct > 0.0 {
        shown.push(("other", other_pct, "o"));
    }
    let mut out = Vec::with_capacity(shown.len());
    let mut x = 0.0_f64;
    for (name, pct, cls) in shown {
        out.push(BarSegment {
            cls,
            x: round3(x),
            w: round3(pct),
            label: format!("{name} {}", format_stats_pct(pct)),
        });
        x += pct;
    }
    out
}

#[allow(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "LOC counts fit comfortably within f64 mantissa for percentage bar calculations"
)]
fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64) * 100.0
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assigns_preferred_slots_and_overflow_other() {
        let slots = language_slots(&[
            "Rust",
            "TypeScript",
            "JavaScript",
            "CSS",
            "Shell",
            "Swift",
            "Zig",
            "Nix",
        ]);
        assert_eq!(slots, vec!["a", "link", "g", "p", "c", "r", "o", "o"]);

        let segs =
            bar_segments([("Rust", 50.0, "a"), ("Zig", 10.0, "o"), ("Nix", 5.0, "o")].into_iter());
        assert_eq!(segs.len(), 2);
        assert_eq!(segs.get(1).map(|s| s.cls), Some("o"));
        assert_eq!(segs.get(1).map(|s| s.label.as_str()), Some("other 15%"));
    }
}
