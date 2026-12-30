// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The i.MX 8M Nano's GPU profile (`profile::GC7000UL_IMX8MN`, the
//! `vivante-imx8mn` feature): the ids its registers gave on the 8M Nano EVK,
//! Mesa 26.2.1's NXP row for them, and the i.MX8MP's and the ST's builds
//! unchanged without the feature.
//!
//! The board's ids are docs/notes/pre-study-imx8mn-evk.md section 1.2
//! (ChipID 0x7000, ChipRevision 0x6203, ProductID 0x70003, EcoID 0,
//! CustomerID 0x4, read through the GPU's registers and matching galcore's
//! report). They are NXP's `gc7000ULN_v122` row (Mesa 26.2.1
//! `src/etnaviv/hwdb/nxp/gc_feature_database.h` :17945), which differs from
//! the i.MX8MP's `gc7000ULN_v123` (:18839) in the revision, the customer id
//! and four bits no profile field holds; docs/notes/imx8mn-gc-differences.md
//! lists each difference with its evidence.
//!
//! Features: `cargo test --no-default-features --features
//! host-test,vivante-imx8mn,shaderc-online --test vivante_imx8mn_profile`
//! (the i.MX 8M Nano's build). Under `host-test,gpu-vivante` or
//! `host-test,vivante-st,shaderc-online` the same file shows that the active
//! part is still the i.MX8MP's or the ST's.
//!
//! gate: test host-test,vivante-imx8mn,shaderc-online

#![cfg(feature = "gpu-vivante")]

use yakogl::vivante::backend::line_width_range_of;
use yakogl::vivante::knobs_lane_z::{dual16_sh_config_for, flop_reset_for, st_init_word_for};
use yakogl::vivante::profile::{self, ChipProfile, GC7000UL_IMX8MN, GC7000UL_IMX8MP, PROFILES};

/// The identity words read on the board (pre-study section 1.2): ChipID
/// 0x020, ChipRevision 0x024, ProductID 0x0a8, EcoID 0x0e8, CustomerID 0x030.
const BOARD_IDS: (u32, u32, u32, u32, u32) = (0x7000, 0x6203, 0x70003, 0x0, 0x4);

fn ids(p: &ChipProfile) -> (u32, u32, u32, u32, u32) {
    (p.model, p.revision, p.product, p.eco, p.customer)
}

#[test]
fn the_imx8mn_profile_has_the_boards_ids() {
    assert_eq!(ids(&GC7000UL_IMX8MN), BOARD_IDS);
    assert_eq!(profile::lookup(0x7000, 0x6203, 0x70003), Some(&GC7000UL_IMX8MN));
    assert_eq!(GC7000UL_IMX8MN.name, c"Vivante GC7000UL (i.MX8MN)");
    /* the chip is a GC7000UL like the i.MX8MP's: GL_RENDERER names the chip */
    assert_eq!(GC7000UL_IMX8MN.renderer, b"Vivante GC7000UL (YakoGL)\0");
}

/// Each value of NXP's `gc7000ULN_v122` row (Mesa 26.2.1, the line beside it).
#[test]
fn the_imx8mn_profile_is_the_gc7000uln_v122_row() {
    let p = &GC7000UL_IMX8MN;
    assert_eq!(ids(p), (0x7000, 0x6203, 0x70003, 0, 0x4), ":17947-17951");
    assert_eq!(p.temp_registers, 0x40, ":17955");
    assert_eq!(p.threads, 0x200, ":17956");
    assert_eq!(p.shader_cores, 2, ":17957");
    assert_eq!(p.instructions, 0x200, ":17958");
    assert_eq!(p.constants, 0x140, ":17959");
    assert_eq!(p.pixel_pipes, 1, ":17972");
    assert_eq!(p.streams, 0x10, ":17981");
    assert_eq!(p.varyings, 0x10, ":17982");
    assert!(p.non_power_of_two, ":18142");
    assert!(!p.wideline_triangle_emu, ":18403");
    assert!(!p.no_oneconst_limit, ":18352");
    assert!(!p.no_index_const_on_a0, ":18351");
    assert!(p.movai_movar_dirty_data_fix, ":18751");
    assert!(!p.texld_u_fix, ":18378");
    assert!(!p.tx_border_clamp_fix, ":18397");
    assert!(!p.evis, ":18279");
    assert!(!p.fe_draw_direct, ":18421");
    assert!(!p.multiview_render, ":18420");
    assert!(!p.pe_advance_blend_part0, ":18381");
    assert!(!p.tx_unnormalized_coord, ":18423");
}

/// Apart from its name and the two ids, the profile is the i.MX8MP's, field
/// for field: the hwdb values because the rows agree there (`streams` is the
/// database's value, still to be read on the board), the six measured fields
/// (`reads_lane_z_literals`, `fs_mul_zw_split`, `vs_mul_zw_split`,
/// `dp_mul_mad`, `vs_out_zw_split`, `line_width_range`) because the imx8mn's
/// runs agree with the i.MX8MP's (docs/notes/imx8mn-gc-differences.md,
/// sections 4.1 and 4.2). A measured field added later has the i.MX8MP's
/// value until it is measured on the imx8mn. Written as one comparison so a
/// field added to `ChipProfile` is covered too.
#[test]
fn only_the_name_and_two_ids_differ_from_the_imx8mp() {
    let mp = &GC7000UL_IMX8MP;
    let mn = &GC7000UL_IMX8MN;
    assert_eq!((mn.revision, mn.customer), (0x6203, 0x4));
    assert_eq!((mp.revision, mp.customer), (0x6204, 0x11));
    let as_mp = ChipProfile { name: mp.name, revision: mp.revision, customer: mp.customer, ..*mn };
    assert_eq!(&as_mp, mp);
    assert_ne!(mn.name, mp.name);
    assert_eq!(mn.renderer, mp.renderer);
    assert!(mn.reads_lane_z_literals && !mn.fs_mul_zw_split && !mn.vs_mul_zw_split);
    assert_eq!(line_width_range_of(mn), [1.0, 16.0]);
}

/// The lane-z knobs that write a part's own words key on the ST part's ids;
/// for the imx8mn they give what they give for the i.MX8MP in every mode.
#[test]
fn the_knob_words_are_the_imx8mps() {
    for m in -1..=16 {
        assert_eq!(st_init_word_for(&GC7000UL_IMX8MN, m), st_init_word_for(&GC7000UL_IMX8MP, m), "mode {m}");
        assert_eq!(dual16_sh_config_for(&GC7000UL_IMX8MN, m), dual16_sh_config_for(&GC7000UL_IMX8MP, m), "mode {m}");
        assert_eq!(flop_reset_for(&GC7000UL_IMX8MN, m), flop_reset_for(&GC7000UL_IMX8MP, m), "mode {m}");
    }
}

#[test]
fn the_profiles_are_three_distinct_parts() {
    assert!(PROFILES.contains(&&GC7000UL_IMX8MN));
    for p in PROFILES {
        assert_eq!(profile::lookup(p.model, p.revision, p.product), Some(p), "{:?}", p.name);
    }
    /* the 0x6202 row (gc7000UL_6200, :15263) is not a profile: no board read it */
    assert_eq!(profile::lookup(0x7000, 0x6202, 0x70003), None);
}

/// With `vivante-imx8mn` the back end is built for the i.MX 8M Nano: its
/// name, and limits and placements that are the i.MX8MP's.
#[cfg(feature = "vivante-imx8mn")]
#[test]
fn with_vivante_imx8mn_the_active_part_is_the_imx8mn() {
    use yakogl::vivante::backend::{
        self, programmed_line_width, LINE_WIDTH_RANGE, NON_POWER_OF_TWO, READS_LANE_Z_LITERALS,
    };
    use yakogl::vivante::{regs, state};
    assert_eq!(profile::ACTIVE, &GC7000UL_IMX8MN);
    assert_eq!(ids(profile::ACTIVE), BOARD_IDS);
    // SAFETY: the backend's name is a static C string.
    let name = unsafe { core::ffi::CStr::from_ptr(backend::yakogl_backend_vivante.name) };
    assert_eq!(name, c"Vivante GC7000UL (i.MX8MN)");
    assert_eq!(LINE_WIDTH_RANGE, [1.0, 16.0]);
    for w in [0.25, 1.0, 5.0, 16.0, 40.0] {
        assert_eq!(programmed_line_width(w), w, "unclamped, as on the i.MX8MP");
    }
    assert!(std::hint::black_box(READS_LANE_Z_LITERALS));
    assert!(std::hint::black_box(NON_POWER_OF_TWO));
    assert_eq!(regs::GC_NUM_CONSTANTS, 320);
    assert_eq!(state::GC_MAX_UNIFORM_DWORDS, 320 * 4);
    assert_eq!(state::GC_MAX_VARYINGS, 16);
    assert_eq!(state::GC_MAX_VERTEX_ELEMENTS, 16);
    assert_eq!(yakogl::vivante::shader::GC_MAX_TEMPS, 63);
}

/// Without the feature the active part is what it was: the i.MX8MP's by
/// default, the ST's with `vivante-st`.
#[cfg(not(feature = "vivante-imx8mn"))]
#[test]
fn without_vivante_imx8mn_the_active_part_is_unchanged() {
    use yakogl::vivante::profile::GCNANOULTRA31_VIP2_ST;
    let want = if cfg!(feature = "vivante-st") { &GCNANOULTRA31_VIP2_ST } else { &GC7000UL_IMX8MP };
    assert_eq!(profile::ACTIVE, want);
    assert_ne!(profile::ACTIVE, &GC7000UL_IMX8MN);
}

/// `GL_RENDERER` is the GC7000UL string on the imx8mn, as on the i.MX8MP.
#[test]
fn the_renderer_is_the_active_chips() {
    // SAFETY: glGetString returns a static NUL-terminated string.
    let got = unsafe { core::ffi::CStr::from_ptr(yakogl::gl::state::glGetString(0x1F01) as *const _) };
    assert_eq!(got.to_bytes_with_nul(), profile::ACTIVE.renderer);
    if cfg!(feature = "vivante-imx8mn") {
        assert_eq!(got.to_bytes_with_nul(), b"Vivante GC7000UL (YakoGL)\0");
    }
}
