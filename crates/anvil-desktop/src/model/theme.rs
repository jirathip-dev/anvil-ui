//! Color schemes and semantic palettes matching `dist/@/schemes/{clean,github-dark,paper}.json`.

use super::config::SchemeChoice;

/// Platform-independent sRGB color with 8-bit alpha (`0xRRGGBB` + `alpha`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaColor {
    pub rgb: u32,
    pub alpha: u8,
}

impl RgbaColor {
    /// Opaque RGB hex color (`0xRRGGBB`).
    #[must_use]
    pub(crate) const fn rgb(rgb: u32) -> Self {
        Self { rgb, alpha: 0xff }
    }

    /// Translucent RGB hex color with explicit 8-bit alpha.
    #[must_use]
    pub(crate) const fn rgba(rgb: u32, alpha: u8) -> Self {
        Self { rgb, alpha }
    }

    /// Packed `0xRRGGBBAA` integer suitable for GPUI `rgba(...)`.
    #[must_use]
    pub(crate) fn packed_rgba(self) -> u32 {
        (self.rgb << 8) | u32::from(self.alpha)
    }

    /// Returns the same RGB color with a new alpha channel.
    #[must_use]
    pub(crate) const fn with_alpha(self, alpha: u8) -> Self {
        Self {
            rgb: self.rgb,
            alpha,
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
    /// Resolves a [`SchemeChoice`] given whether macOS is currently in dark appearance.
    #[must_use]
    pub(crate) const fn resolve(choice: SchemeChoice, system_dark: bool) -> Self {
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
    pub(crate) const fn clean_dark() -> Self {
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
    pub(crate) const fn clean_light() -> Self {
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
    pub(crate) const fn github_dark() -> Self {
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
    pub(crate) const fn paper() -> Self {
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
    pub(crate) const fn stat_color(&self, index: usize) -> RgbaColor {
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
