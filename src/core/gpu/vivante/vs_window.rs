// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! The vertex-window words: `VS_HALTI5_OUTPUT_COUNT` (0x870) and
//! `VS_HALTI5_UNK008A0` (0x8A0, `VS_VERTEX_CACHE_CONFIG` in Mesa 26.3) from
//! the sizes of a chip's shader cache, for any vertex output count.
//!
//! The arithmetic is Mesa main's (merge request 44701): the cache split is
//! `etna_core_usc_attrib_size` and `etna_core_vs_usc_budget` (commit
//! 40aa77ac5d76, src/etnaviv/common/etna_core_info.h), the two words are
//! `etna_halti5_cache_state` (commit 05e6c9622e13,
//! src/gallium/drivers/etnaviv/etnaviv_shader.c), and which database values
//! go in is commit e3be2786ead0 (src/etnaviv/hwdb/etna_hwdb.c).
//!
//! NXP's driver, captured on the i.MX 8M Nano EVK, writes the same two words
//! for one output (docs/notes/gc-vs-output-unk008a0.md). On the parts of
//! [`DEFAULT_PARTS`] every draw writes them: on the i.MX 8M Nano they end the
//! GPU hang of glmark2's `[loop]` scenes (issue #36745). On the i.MX8MP and
//! the STM32MP257F a draw writes them only under the `[loop]` hang knob's modes
//! 4, 5 and 8 ([`knob_loop_hang`](super::knob_loop_hang)); mode 5 also changes
//! a byte of `VS_LOAD_BALANCING`, and mode 8 also writes `GL_USC_CONTROL`. The
//! STM32MP257F's words are derived from its database row by the arithmetic
//! above; no vendor driver was seen to write them (issue #1281).

use super::profile::{ChipProfile, GC7000UL_IMX8MN, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST};

/// The values of a chip's hardware database row that the two words need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VsCache {
    /// `USC_MAX_PAGES`: the unified shader cache, in KB.
    pub usc_kb: u32,
    /// `L1CacheSize`: the nominal L1 texture cache, in KB.
    pub l1_kb: u32,
    /// `REG_TessellationShaders`.
    pub tessellation: bool,
    /// `RESULT_WINDOW_MAX_SIZE`: the largest result window.
    pub window_max: u32,
    /// `NumShaderCores`.
    pub shader_cores: u32,
}

/// The two words of one vertex output count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VsWindowWords {
    /// `VS_HALTI5_OUTPUT_COUNT`, 0x870.
    pub output_count: u32,
    /// `VS_HALTI5_UNK008A0`, 0x8A0.
    pub cache_config: u32,
}

impl VsWindowWords {
    /// The result window of the 0x8A0 word (bits 20-28).
    pub fn result_window(&self) -> u32 {
        self.cache_config >> 20 & 0x1ff
    }
}

/// The GC7000UL of the i.MX 8M Nano (revision 0x6203) and of the i.MX8MP
/// (0x6204). NXP's `gc_feature_database.h` (Mesa 26.2.1's copy) has the same
/// values in `gc7000ULN_v122` (:17969, :17964, :18259, :17987, :17957) and
/// `gc7000ULN_v123` (:18863, :18858, :19153, :18881, :18851).
const GC7000UL: VsCache = VsCache { usc_kb: 8, l1_kb: 8, tessellation: false, window_max: 0x10, shader_cores: 2 };

/// The GCNANOULTRA31_VIP2 of the STM32MP257F (revision 0x6205, product
/// 0x80003). ST's `gc_feature_database.h`
/// (github.com/STMicroelectronics/gcnano-binaries, commit c981b560,
/// gcnano-driver-stm32mp/hal/kernel/inc/) has, in the part's row,
/// `USC_MAX_PAGES` 0x10 (:4744), `L1CacheSize` 8 (:4739),
/// `REG_TessellationShaders` 0 (:5038), `RESULT_WINDOW_MAX_SIZE` 0x10 (:4762)
/// and `NumShaderCores` 2 (:4732).
const GCNANOULTRA31_ST: VsCache =
    VsCache { usc_kb: 16, l1_kb: 8, tessellation: false, window_max: 0x10, shader_cores: 2 };

/// The parts whose draws write these words without a knob. This list is the
/// one place that says so; a part in it needs its sizes in [`VsCache::of`].
pub const DEFAULT_PARTS: &[&ChipProfile] = &[&GC7000UL_IMX8MN];

/// Whether `a` and `b` are the same part, by the ids a lookup matches.
fn same_part(a: &ChipProfile, b: &ChipProfile) -> bool {
    (a.model, a.revision, a.product) == (b.model, b.revision, b.product)
}

/// The words a draw with `outputs` vertex outputs writes on `part` by
/// default; `None` for a part that is not in [`DEFAULT_PARTS`].
pub fn default_words(part: &ChipProfile, outputs: u32) -> Option<VsWindowWords> {
    if !DEFAULT_PARTS.iter().any(|p| same_part(p, part)) {
        return None;
    }
    VsCache::of(part).map(|c| c.words(outputs))
}

impl VsCache {
    /// The cache sizes of `part`; `None` for a part not named here. Having
    /// them does not make the words a part's default ([`DEFAULT_PARTS`]).
    pub fn of(part: &ChipProfile) -> Option<VsCache> {
        if same_part(part, &GC7000UL_IMX8MN) || same_part(part, &GC7000UL_IMX8MP) {
            Some(GC7000UL)
        } else {
            same_part(part, &GCNANOULTRA31_VIP2_ST).then_some(GCNANOULTRA31_ST)
        }
    }

    /// The KB of the shader cache left for vertex results: what the L1's
    /// share (in 32nds, the largest that fits) leaves, less 2, at most 31.
    fn budget_kb(&self) -> u32 {
        const SHARES: [u32; 8] = [32, 24, 16, 8, 4, 2, 1, 0];
        let attrib = if self.tessellation { 42 } else { 8 };
        let needed = if attrib < self.usc_kb { self.usc_kb - attrib } else { 2 };
        let share = SHARES.into_iter().find(|s| self.l1_kb * s <= needed * 32).unwrap_or(0);
        let left = self.usc_kb - self.l1_kb * share / 32;
        if left < 2 {
            31
        } else {
            (left - 2).min(31)
        }
    }

    /// The two words of a vertex shader with `outputs` outputs: the position,
    /// the varyings and the point size, as `VS_OUTPUT_COUNT`.
    ///
    /// Mesa asserts that an output has room (`narrow > 0`), which on the
    /// GC7000UL holds up to 21 outputs (more on the STM32MP257F, whose cache
    /// is larger); a draw has at most 17. Past that the
    /// smallest window and batch are given instead of a wrapped number, and 0
    /// outputs count as one.
    pub fn words(&self, outputs: u32) -> VsWindowWords {
        let n = outputs.max(1);
        let budget = self.budget_kb();
        let room = 16 * budget / n;
        let wide = (4 * room / 3).saturating_sub(2);
        let narrow = (4 * room / 5).saturating_sub(1).max(1);
        let window = if wide > 64 { wide.min(self.window_max) } else { narrow.max(3).min(self.window_max.min(31)) };
        let batch = 4 * self.shader_cores.min(narrow);
        VsWindowWords { output_count: n | (n * batch) << 8, cache_config: (budget + 1) | batch << 12 | window << 20 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARTS: [&ChipProfile; 2] = [&GC7000UL_IMX8MN, &GC7000UL_IMX8MP];

    #[test]
    fn the_words_of_both_gc7000ul_revisions() {
        for part in PARTS {
            let cache = VsCache::of(part).unwrap();
            assert_eq!(cache.shader_cores, part.shader_cores);
            for (n, output_count, cache_config) in [
                (1, 0x0801, 0x0100_8005), /* captured from NXP's driver on the 8M Nano */
                (2, 0x1002, 0x0100_8005),
                (3, 0x1803, 0x00f0_8005),
                (8, 0x4008, 0x0050_8005),
                (16, 0x8010, 0x0030_8005),
                (17, 0x4411, 0x0030_4005), /* room for one core's batch only */
            ] {
                let want = VsWindowWords { output_count, cache_config };
                assert_eq!(cache.words(n), want, "{:?}, {n} outputs", part.name);
            }
        }
    }

    #[test]
    fn no_output_count_asks_for_a_window_above_the_chips_16() {
        for part in PARTS {
            let cache = VsCache::of(part).unwrap();
            for n in 0..=64 {
                let w = cache.words(n);
                assert!((3..=16).contains(&w.result_window()), "{n} outputs: {w:x?}");
                assert_eq!(w.output_count & 0xff, n.max(1));
                assert_eq!(w.cache_config & !0x1ff7_f03f, 0, "{n} outputs: a bit outside the fields");
            }
        }
    }

    #[test]
    fn the_words_are_the_default_of_the_imx8mn_only() {
        let one = VsWindowWords { output_count: 0x0801, cache_config: 0x0100_8005 };
        assert_eq!(default_words(&GC7000UL_IMX8MN, 1), Some(one));
        assert_eq!(default_words(&GC7000UL_IMX8MP, 1), None);
        assert_eq!(default_words(&GCNANOULTRA31_VIP2_ST, 1), None);
    }

    /// The STM32MP257F's sizes give, with 16 KB of cache and an L1 of 8 KB:
    /// the L1 takes its full share (32/32, since 8 * 32 <= (16 - 8) * 32), so
    /// 16 - 8 = 8 KB are left and the budget is 8 - 2 = 6. With six outputs
    /// (position included): room = 16 * 6 / 6 = 16, wide = 4 * 16 / 3 - 2 =
    /// 19 (not above 64), narrow = 4 * 16 / 5 - 1 = 11, window = 11 (within 3
    /// to 16), batch = 4 * min(2, 11) = 8. So 0x870 = 6 | (6 * 8) << 8 =
    /// 0x3006 and 0x8A0 = (6 + 1) | 8 << 12 | 11 << 20 = 0x00B08007.
    #[test]
    fn the_words_of_the_stm32mp257f() {
        let cache = VsCache::of(&GCNANOULTRA31_VIP2_ST).unwrap();
        assert_eq!(cache.shader_cores, GCNANOULTRA31_VIP2_ST.shader_cores);
        assert_eq!(cache.budget_kb(), 6);
        for (n, output_count, cache_config) in [
            (1, 0x0801, 0x0100_8007),
            (2, 0x1002, 0x0100_8007),
            (3, 0x1803, 0x0100_8007),
            (6, 0x3006, 0x00b0_8007),
            (8, 0x4008, 0x0080_8007),
            (16, 0x8010, 0x0030_8007),
            (17, 0x8811, 0x0030_8007),
        ] {
            let want = VsWindowWords { output_count, cache_config };
            assert_eq!(cache.words(n), want, "{n} outputs");
        }
        for n in 0..=64 {
            let w = cache.words(n);
            assert!((3..=16).contains(&w.result_window()), "{n} outputs: {w:x?}");
        }
    }

    #[test]
    fn no_output_count_gives_the_stm32mp257f_default_words() {
        for n in 0..=64 {
            assert_eq!(default_words(&GCNANOULTRA31_VIP2_ST, n), None, "{n} outputs");
        }
    }
}
