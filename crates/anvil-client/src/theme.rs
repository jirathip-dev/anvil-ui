//! Color schemes, diff presentation mode, and semantic palettes matching
//! `dist/@/schemes/{clean,github-dark,paper}.json` and `dist/@/app.css`.

use serde::{Deserialize, Serialize};

/// Default diff auto-collapse threshold in lines.
pub const DEFAULT_COLLAPSE_LINES: u64 = 400;
/// Minimum configurable diff auto-collapse threshold.
pub const MIN_COLLAPSE_LINES: u64 = 20;
/// Maximum configurable diff auto-collapse threshold.
pub const MAX_COLLAPSE_LINES: u64 = 100_000;

/// Clamps a diff auto-collapse threshold to the supported range.
#[must_use]
pub fn clamp_collapse_lines(lines: u64) -> u64 {
    lines.clamp(MIN_COLLAPSE_LINES, MAX_COLLAPSE_LINES)
}

/// User-selectable color scheme matching `dist/@/schemes/*.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SchemeChoice {
    #[default]
    Auto,
    CleanDark,
    CleanLight,
    GithubDark,
    Paper,
}

impl SchemeChoice {
    /// All choices in cycle order.
    pub const ALL: [Self; 3] = [Self::Auto, Self::CleanLight, Self::CleanDark];

    /// Migrate retired palettes without changing the user's light/dark preference.
    #[must_use]
    pub const fn appearance(self) -> Self {
        match self {
            Self::GithubDark => Self::CleanDark,
            Self::Paper => Self::CleanLight,
            other => other,
        }
    }

    /// Human-readable name, independent of the persisted key.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "System",
            Self::CleanLight | Self::Paper => "Light",
            Self::CleanDark | Self::GithubDark => "Dark",
        }
    }

    /// Short display label and storage identifier.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::CleanDark => "clean-dark",
            Self::CleanLight => "clean-light",
            Self::GithubDark => "github-dark",
            Self::Paper => "paper",
        }
    }

    /// Parses a stored scheme string, defaulting to [`Self::Auto`].
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "clean-dark" => Self::CleanDark,
            "clean-light" => Self::CleanLight,
            "github-dark" => Self::GithubDark,
            "paper" => Self::Paper,
            _ => Self::Auto,
        }
    }

    /// Next scheme in cycle order (`t` shortcut).
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::CleanLight,
            Self::CleanLight | Self::Paper => Self::CleanDark,
            Self::CleanDark | Self::GithubDark => Self::Auto,
        }
    }
}

/// Diff presentation mode (unified vs. side-by-side split).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffMode {
    #[default]
    Unified,
    Split,
}

impl DiffMode {
    /// Short display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unified => "unified",
            Self::Split => "split",
        }
    }

    /// Parses a stored diff mode string, defaulting to [`Self::Unified`].
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "split" => Self::Split,
            _ => Self::Unified,
        }
    }

    /// Toggles between unified and split (`u` shortcut).
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Unified => Self::Split,
            Self::Split => Self::Unified,
        }
    }
}

/// Platform-independent sRGB color with 8-bit alpha (`0xRRGGBB` + `alpha`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaColor {
    pub rgb: u32,
    pub alpha: u8,
}

impl RgbaColor {
    /// Opaque RGB hex color (`0xRRGGBB`).
    #[must_use]
    pub const fn rgb(rgb: u32) -> Self {
        Self { rgb, alpha: 0xff }
    }

    /// Translucent RGB hex color with explicit 8-bit alpha.
    #[must_use]
    pub const fn rgba(rgb: u32, alpha: u8) -> Self {
        Self { rgb, alpha }
    }

    /// Packed `0xRRGGBBAA` integer suitable for GPUI `rgba(...)`.
    #[must_use]
    pub fn packed_rgba(self) -> u32 {
        (self.rgb << 8) | u32::from(self.alpha)
    }

    /// Returns the same RGB color with a new alpha channel.
    #[must_use]
    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self {
            rgb: self.rgb,
            alpha,
        }
    }

    /// Formats as `#rrggbb` when opaque or `rgba(r, g, b, a)` when translucent.
    #[must_use]
    pub fn to_css(self) -> String {
        if self.alpha == 0xff {
            format!("#{:06x}", self.rgb & 0x00ff_ffff)
        } else {
            let r = (self.rgb >> 16) & 0xff;
            let g = (self.rgb >> 8) & 0xff;
            let b = self.rgb & 0xff;
            let a = f64::from(self.alpha) / 255.0;
            format!("rgba({r}, {g}, {b}, {a:.2})")
        }
    }
}

/// Complete resolved semantic palette matching Anvil Web UI CSS tokens plus syntax colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub is_dark: bool,
    pub bg: RgbaColor,
    pub card: RgbaColor,
    pub edge: RgbaColor,
    pub line: RgbaColor,
    pub scrim: RgbaColor,
    pub fg: RgbaColor,
    pub mute: RgbaColor,
    pub accent: RgbaColor,
    pub link: RgbaColor,
    pub ok: RgbaColor,
    pub warn: RgbaColor,
    pub bad: RgbaColor,
    pub merged: RgbaColor,
    pub info: RgbaColor,
    pub add_bg: RgbaColor,
    pub add_em_bg: RgbaColor,
    pub del_bg: RgbaColor,
    pub del_em_bg: RgbaColor,
    pub hl_bg: RgbaColor,
    pub mark_bg: RgbaColor,
    pub syn_keyword: RgbaColor,
    pub syn_type: RgbaColor,
    pub syn_string: RgbaColor,
    pub syn_comment: RgbaColor,
    pub syn_number: RgbaColor,
    pub syn_macro: RgbaColor,
}

impl Palette {
    /// Resolves a [`SchemeChoice`] given whether the host OS prefers dark appearance.
    #[must_use]
    pub const fn resolve(choice: SchemeChoice, system_dark: bool) -> Self {
        match choice {
            SchemeChoice::Auto => {
                if system_dark {
                    Self::clean_dark()
                } else {
                    Self::clean_light()
                }
            }
            SchemeChoice::CleanDark => Self::clean_dark(),
            SchemeChoice::CleanLight => Self::clean_light(),
            SchemeChoice::GithubDark => Self::github_dark(),
            SchemeChoice::Paper => Self::paper(),
        }
    }

    /// Returns `(property, value)` CSS custom property declarations for `dist/@/app.css`.
    #[must_use]
    pub fn css_decls(&self) -> [(&'static str, String); 15] {
        [
            (
                "color-scheme",
                if self.is_dark { "dark" } else { "light" }.to_owned(),
            ),
            ("--bg", self.bg.to_css()),
            ("--card", self.card.to_css()),
            ("--edge", self.edge.to_css()),
            ("--line", self.line.to_css()),
            ("--scrim", self.scrim.to_css()),
            ("--fg", self.fg.to_css()),
            ("--mute", self.mute.to_css()),
            ("--l", self.accent.to_css()),
            ("--link", self.link.to_css()),
            ("--g", self.ok.to_css()),
            ("--a", self.warn.to_css()),
            ("--r", self.bad.to_css()),
            ("--p", self.merged.to_css()),
            ("--c", self.info.to_css()),
        ]
    }

    /// Background hex value suitable for `<meta name="theme-color">`.
    #[must_use]
    pub fn bg_hex(&self) -> String {
        self.bg.to_css()
    }

    const fn build(seed: PaletteSeed) -> Self {
        Self {
            is_dark: seed.is_dark,
            bg: seed.bg,
            card: seed.card,
            edge: seed.edge,
            line: seed.line,
            scrim: seed.scrim,
            fg: seed.fg,
            mute: seed.mute,
            accent: seed.accent,
            link: seed.link,
            ok: seed.ok,
            warn: seed.warn,
            bad: seed.bad,
            merged: seed.merged,
            info: seed.info,
            add_bg: seed.ok.with_alpha(0x24),
            add_em_bg: seed.ok.with_alpha(0x4d),
            del_bg: seed.bad.with_alpha(0x24),
            del_em_bg: seed.bad.with_alpha(0x4d),
            hl_bg: seed.warn.with_alpha(0x2e),
            mark_bg: seed.warn.with_alpha(0x48),
            syn_keyword: seed.merged,
            syn_type: seed.info,
            syn_string: seed.ok,
            syn_comment: seed.mute,
            syn_number: seed.warn,
            syn_macro: seed.link,
        }
    }

    /// Exact tokens from `dist/@/schemes/clean.json` (`schemes.dark`).
    #[must_use]
    pub const fn clean_dark() -> Self {
        Self::build(PaletteSeed {
            is_dark: true,
            bg: RgbaColor::rgb(0x0016_1616),
            card: RgbaColor::rgb(0x1f_1f_1f),
            edge: RgbaColor::rgb(0x3a_3a_3a),
            line: RgbaColor::rgb(0x2a_2a_2a),
            scrim: RgbaColor::rgba(0x00_00_00, 0x99),
            fg: RgbaColor::rgb(0xec_ec_ec),
            mute: RgbaColor::rgb(0xa3_a3_a3),
            accent: RgbaColor::rgb(0xec_ec_ec),
            link: RgbaColor::rgb(0x8a_b4_f8),
            ok: RgbaColor::rgb(0x76_96_72),
            warn: RgbaColor::rgb(0xc5_a3_70),
            bad: RgbaColor::rgb(0xbb_77_6e),
            merged: RgbaColor::rgb(0xa2_95_bb),
            info: RgbaColor::rgb(0x6d_a1_a5),
        })
    }

    /// Exact tokens from `dist/@/schemes/clean.json` (`schemes.light`).
    #[must_use]
    pub const fn clean_light() -> Self {
        Self::build(PaletteSeed {
            is_dark: false,
            bg: RgbaColor::rgb(0xf6_f6_f6),
            card: RgbaColor::rgb(0xff_ff_ff),
            edge: RgbaColor::rgb(0xd0_d0_d0),
            line: RgbaColor::rgb(0xe4_e4_e4),
            scrim: RgbaColor::rgba(0x00_00_00, 0x4d),
            fg: RgbaColor::rgb(0x1c_1c_1c),
            mute: RgbaColor::rgb(0x5e_5e_5e),
            accent: RgbaColor::rgb(0x1c_1c_1c),
            link: RgbaColor::rgb(0x1d_4e_d8),
            ok: RgbaColor::rgb(0x54_78_50),
            warn: RgbaColor::rgb(0x92_72_36),
            bad: RgbaColor::rgb(0xa7_59_53),
            merged: RgbaColor::rgb(0x74_67_8e),
            info: RgbaColor::rgb(0x3c_79_7d),
        })
    }

    /// Exact tokens from `dist/@/schemes/github-dark.json`.
    #[must_use]
    pub const fn github_dark() -> Self {
        let link = RgbaColor::rgb(0x58_a6_ff);
        Self::build(PaletteSeed {
            is_dark: true,
            bg: RgbaColor::rgb(0x0d_11_17),
            card: RgbaColor::rgb(0x16_1b_22),
            edge: RgbaColor::rgb(0x30_36_3d),
            line: RgbaColor::rgb(0x21_26_2d),
            scrim: RgbaColor::rgba(0x00_00_00, 0xaa),
            fg: RgbaColor::rgb(0xc9_d1_d9),
            mute: RgbaColor::rgb(0x8b_94_9e),
            accent: link,
            link,
            ok: RgbaColor::rgb(0x3f_b9_50),
            warn: RgbaColor::rgb(0xd2_99_22),
            bad: RgbaColor::rgb(0xf8_51_49),
            merged: RgbaColor::rgb(0xbc_8c_ff),
            info: RgbaColor::rgb(0x39_c5_cf),
        })
    }

    /// Exact tokens from `dist/@/schemes/paper.json`.
    #[must_use]
    pub const fn paper() -> Self {
        let link = RgbaColor::rgb(0x0b_5c_ad);
        Self::build(PaletteSeed {
            is_dark: false,
            bg: RgbaColor::rgb(0xfb_f8_f1),
            card: RgbaColor::rgb(0xf3_ee_e2),
            edge: RgbaColor::rgb(0xd8_d0_bf),
            line: RgbaColor::rgb(0xe7_e0_d0),
            scrim: RgbaColor::rgba(0x2b_24_18, 0x66),
            fg: RgbaColor::rgb(0x24_29_2f),
            mute: RgbaColor::rgb(0x5b_61_6a),
            accent: link,
            link,
            ok: RgbaColor::rgb(0x19_7b_35),
            warn: RgbaColor::rgb(0x8a_5a_00),
            bad: RgbaColor::rgb(0xc4_20_2b),
            merged: RgbaColor::rgb(0x7c_4d_cf),
            info: RgbaColor::rgb(0x0b_74_80),
        })
    }

    /// Returns a categorical color for language/stats bars by slot index.
    #[must_use]
    pub const fn stat_color(&self, index: usize) -> RgbaColor {
        match index % 6 {
            0 => self.link,
            1 => self.ok,
            2 => self.merged,
            3 => self.info,
            4 => self.warn,
            _ => self.bad,
        }
    }
}

#[derive(Copy, Clone)]
struct PaletteSeed {
    is_dark: bool,
    bg: RgbaColor,
    card: RgbaColor,
    edge: RgbaColor,
    line: RgbaColor,
    scrim: RgbaColor,
    fg: RgbaColor,
    mute: RgbaColor,
    accent: RgbaColor,
    link: RgbaColor,
    ok: RgbaColor,
    warn: RgbaColor,
    bad: RgbaColor,
    merged: RgbaColor,
    info: RgbaColor,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_appearance_migrates_retired_palettes() {
        assert_eq!(
            SchemeChoice::ALL,
            [
                SchemeChoice::Auto,
                SchemeChoice::CleanLight,
                SchemeChoice::CleanDark
            ]
        );
        assert_eq!(SchemeChoice::Auto.appearance(), SchemeChoice::Auto);
        assert_eq!(
            SchemeChoice::CleanLight.appearance(),
            SchemeChoice::CleanLight
        );
        assert_eq!(
            SchemeChoice::CleanDark.appearance(),
            SchemeChoice::CleanDark
        );
        assert_eq!(
            SchemeChoice::GithubDark.appearance(),
            SchemeChoice::CleanDark
        );
        assert_eq!(SchemeChoice::Paper.appearance(), SchemeChoice::CleanLight);
    }

    #[test]
    fn scheme_display_names_match_simplified_labels() {
        assert_eq!(SchemeChoice::Auto.display_name(), "System");
        assert_eq!(SchemeChoice::CleanLight.display_name(), "Light");
        assert_eq!(SchemeChoice::Paper.display_name(), "Light");
        assert_eq!(SchemeChoice::CleanDark.display_name(), "Dark");
        assert_eq!(SchemeChoice::GithubDark.display_name(), "Dark");
    }

    #[test]
    fn scheme_next_cycles_and_advances_retired_variants() {
        assert_eq!(SchemeChoice::Auto.next(), SchemeChoice::CleanLight);
        assert_eq!(SchemeChoice::CleanLight.next(), SchemeChoice::CleanDark);
        assert_eq!(SchemeChoice::CleanDark.next(), SchemeChoice::Auto);
        assert_eq!(SchemeChoice::Paper.next(), SchemeChoice::CleanDark);
        assert_eq!(SchemeChoice::GithubDark.next(), SchemeChoice::Auto);
    }

    #[test]
    fn scheme_parse_and_label_roundtrip() {
        for choice in [
            SchemeChoice::Auto,
            SchemeChoice::CleanLight,
            SchemeChoice::CleanDark,
            SchemeChoice::GithubDark,
            SchemeChoice::Paper,
        ] {
            assert_eq!(SchemeChoice::parse(choice.label()), choice);
        }
        assert_eq!(SchemeChoice::parse("  paper \n"), SchemeChoice::Paper);
        assert_eq!(SchemeChoice::parse("unknown"), SchemeChoice::Auto);
        assert_eq!(
            Palette::resolve(SchemeChoice::Auto, true),
            Palette::clean_dark()
        );
        assert_eq!(
            Palette::resolve(SchemeChoice::Auto, false),
            Palette::clean_light()
        );
    }
}
