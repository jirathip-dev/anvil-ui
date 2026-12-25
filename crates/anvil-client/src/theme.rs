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
    pub open: RgbaColor,
    pub checking: RgbaColor,
    pub needs_you: RgbaColor,
    pub bad: RgbaColor,
    pub merged: RgbaColor,
    pub info: RgbaColor,
    pub raised_top: RgbaColor,
    pub raised_bottom: RgbaColor,
    pub add_bg: RgbaColor,
    pub add_em_bg: RgbaColor,
    pub del_bg: RgbaColor,
    pub del_em_bg: RgbaColor,
    pub hl_bg: RgbaColor,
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
    pub fn css_decls(&self) -> Vec<(&'static str, String)> {
        let scheme = if self.is_dark { "dark" } else { "light" };
        let colors = [
            ("--bg", self.bg),
            ("--card", self.card),
            ("--edge", self.edge),
            ("--line", self.line),
            ("--scrim", self.scrim),
            ("--fg", self.fg),
            ("--mute", self.mute),
            ("--l", self.accent),
            ("--link", self.link),
            ("--g", self.ok),
            ("--a", self.needs_you),
            ("--r", self.bad),
            ("--p", self.merged),
            ("--c", self.info),
            ("--open", self.open),
            ("--check", self.checking),
            ("--lift-a", self.raised_top),
            ("--lift-b", self.raised_bottom),
            ("--add-bg", self.add_bg),
            ("--add-em", self.add_em_bg),
            ("--del-bg", self.del_bg),
            ("--del-em", self.del_em_bg),
            ("--hl", self.hl_bg),
            ("--kw", self.syn_keyword),
            ("--ty", self.syn_type),
            ("--st", self.syn_string),
            ("--nu", self.syn_number),
            ("--mc", self.syn_macro),
        ];
        std::iter::once(("color-scheme", scheme.to_owned()))
            .chain(colors.map(|(name, color)| (name, color.to_css())))
            .chain(crate::look::depth_css(self.is_dark))
            .collect()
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
            open: seed.link,
            checking: seed.info,
            needs_you: seed.needs_you,
            bad: seed.bad,
            merged: seed.merged,
            info: seed.info,
            raised_top: seed.card,
            raised_bottom: seed.card,
            add_bg: seed.ok.with_alpha(0x24),
            add_em_bg: seed.ok.with_alpha(0x4d),
            del_bg: seed.bad.with_alpha(0x24),
            del_em_bg: seed.bad.with_alpha(0x4d),
            hl_bg: seed.needs_you.with_alpha(0x2e),
            syn_keyword: seed.merged,
            syn_type: seed.info,
            syn_string: seed.ok,
            syn_comment: seed.mute,
            syn_number: seed.needs_you,
            syn_macro: seed.link,
        }
    }

    /// Exact tokens from `dist/@/schemes/clean.json` (`schemes.dark`).
    #[must_use]
    pub const fn clean_dark() -> Self {
        Self {
            open: RgbaColor::rgb(0x008a_b8f2),
            checking: RgbaColor::rgb(0x006d_d0c6),
            raised_top: RgbaColor::rgb(0x0026_2626),
            raised_bottom: RgbaColor::rgb(0x001f_1f1f),
            add_bg: RgbaColor::rgb(0x001b_2c20),
            add_em_bg: RgbaColor::rgb(0x0021_412b),
            del_bg: RgbaColor::rgb(0x0033_211f),
            del_em_bg: RgbaColor::rgb(0x0055_2a26),
            hl_bg: RgbaColor::rgb(0x0033_383d),
            syn_keyword: RgbaColor::rgb(0x00bb_aafa),
            syn_type: RgbaColor::rgb(0x0076_c6c8),
            syn_string: RgbaColor::rgb(0x0086_d0a2),
            syn_number: RgbaColor::rgb(0x00eb_bd7d),
            syn_macro: RgbaColor::rgb(0x008b_bcff),
            ..Self::build(PaletteSeed {
                is_dark: true,
                bg: RgbaColor::rgb(0x0016_1616),
                card: RgbaColor::rgb(0x0021_2121),
                edge: RgbaColor::rgb(0x004a_4a4a),
                line: RgbaColor::rgb(0x002e_2e2e),
                scrim: RgbaColor::rgba(0x00_00_00, 0x99),
                fg: RgbaColor::rgb(0x00f4_f4f4),
                mute: RgbaColor::rgb(0x00a6_a6a6),
                accent: RgbaColor::rgb(0x00f4_f4f4),
                link: RgbaColor::rgb(0x00c2_cad3),
                ok: RgbaColor::rgb(0x008f_d09b),
                needs_you: RgbaColor::rgb(0x00f0_b45c),
                bad: RgbaColor::rgb(0x00fb_998e),
                merged: RgbaColor::rgb(0x00b9_a6f7),
                info: RgbaColor::rgb(0x00b4_c0c0),
            })
        }
    }

    /// Exact tokens from `dist/@/schemes/clean.json` (`schemes.light`).
    #[must_use]
    pub const fn clean_light() -> Self {
        Self {
            open: RgbaColor::rgb(0x001f_5fb0),
            checking: RgbaColor::rgb(0x000b_6b6b),
            raised_top: RgbaColor::rgb(0x00ff_ffff),
            raised_bottom: RgbaColor::rgb(0x00fb_fbfb),
            add_bg: RgbaColor::rgb(0x00e3_f2e6),
            add_em_bg: RgbaColor::rgb(0x00c9_e8d0),
            del_bg: RgbaColor::rgb(0x00fb_e9e7),
            del_em_bg: RgbaColor::rgb(0x00f8_d3ce),
            hl_bg: RgbaColor::rgb(0x00df_e3e8),
            syn_keyword: RgbaColor::rgb(0x0069_4bae),
            syn_type: RgbaColor::rgb(0x0000_696d),
            syn_string: RgbaColor::rgb(0x0018_6a41),
            syn_number: RgbaColor::rgb(0x008c_5209),
            syn_macro: RgbaColor::rgb(0x0020_5db1),
            ..Self::build(PaletteSeed {
                is_dark: false,
                bg: RgbaColor::rgb(0x00f6_f5f4),
                card: RgbaColor::rgb(0x00f5_f5f5),
                edge: RgbaColor::rgb(0x00d2_d2d2),
                line: RgbaColor::rgb(0x00e6_e6e6),
                scrim: RgbaColor::rgba(0x00_00_00, 0x4d),
                fg: RgbaColor::rgb(0x001c_1c1c),
                mute: RgbaColor::rgb(0x005c_5c5c),
                accent: RgbaColor::rgb(0x001c_1c1c),
                link: RgbaColor::rgb(0x0044_525f),
                ok: RgbaColor::rgb(0x002b_7040),
                needs_you: RgbaColor::rgb(0x0094_580d),
                bad: RgbaColor::rgb(0x00b4_352f),
                merged: RgbaColor::rgb(0x0068_46b8),
                info: RgbaColor::rgb(0x0045_5d5d),
            })
        }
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
            needs_you: RgbaColor::rgb(0xd2_99_22),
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
            needs_you: RgbaColor::rgb(0x8a_5a_00),
            bad: RgbaColor::rgb(0xc4_20_2b),
            merged: RgbaColor::rgb(0x7c_4d_cf),
            info: RgbaColor::rgb(0x0b_74_80),
        })
    }

    /// Returns a chart color by slot index. State colors stay out of charts, so amber, green and red keep one meaning.
    #[must_use]
    pub const fn stat_color(&self, index: usize) -> RgbaColor {
        match index % 6 {
            0 => self.mute,
            1 => self.edge,
            2 => self.link,
            3 => self.checking,
            4 => self.open,
            _ => self.merged,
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
    needs_you: RgbaColor,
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
