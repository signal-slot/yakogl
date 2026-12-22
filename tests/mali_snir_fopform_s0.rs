// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Fragment operand-form and colour-word dEQP-GLES2 programs that the old
//! walk refuses (`FsOperandForm`, a gl_FragColor lane or colour pair) and
//! that the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251, docs/notes/mali-shader-nir.md)
//! already compiles to Mesa 26.2.1's words (plan #494 item
//! snir-pin-fopform-s0, from tools/mali/snir_deqp.py over the OK3572-C
//! 02d37ba7 slices' not-pass cases). Each program is a reference pair
//! (`tools/mali/testdata/<name>.expect.json`, drawn by
//! tools/mali/deqp_ref.sh): the `deqp_snir_fopform_*` ones made for this
//! test, the other ones of earlier tests that hold the same program text.
//! The test pins the path's words byte for byte; the FAU words are the
//! product's record's, made after the path, and are not compared. The
//! product (the old walk) still refuses these programs, so only the path
//! is pinned. A program the path stops giving Mesa's words for fails. The
//! programs with a flat varying (Mesa's nir_opt_varyings makes the load of
//! a varying of uniforms flat) were left out until plan #494 item
//! flat-vary-b took away `product::compile_program`'s refusal of them; they
//! are pinned in [`FLAT`], which also asserts the fragment stage's
//! `uses_flat_shading` (the frame then allows no rotating primitives).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fopform_s0
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words: the references made for
/// this test.
const LOWERED: &[&str] = &[
    "deqp_snir_fopform_01f4c9520743d181",
    "deqp_snir_fopform_0763a958dca0890a",
    "deqp_snir_fopform_07b0575985253c62",
    "deqp_snir_fopform_08ded0aec7e28c1b",
    "deqp_snir_fopform_0b419877a8f5c01f",
    "deqp_snir_fopform_0c65dd084f644364",
    "deqp_snir_fopform_11c97087205a268b",
    "deqp_snir_fopform_159bf6cb4c0d3279",
    "deqp_snir_fopform_1633c96d495b61fb",
    "deqp_snir_fopform_17caf1e504dbce24",
    "deqp_snir_fopform_1e75b409f9270b28",
    "deqp_snir_fopform_20c0725e92f99ae4",
    "deqp_snir_fopform_2104d22afcd13fc3",
    "deqp_snir_fopform_23b589dff523f140",
    "deqp_snir_fopform_2597e13d6a11fea4",
    "deqp_snir_fopform_25e261e9c3e5db89",
    "deqp_snir_fopform_2b31cf5373404e86",
    "deqp_snir_fopform_2b7ec1277bbb2d31",
    "deqp_snir_fopform_2e14bcac43bc8bc5",
    "deqp_snir_fopform_2e60d196604895e3",
    "deqp_snir_fopform_2ed4377c1bc9fe5d",
    "deqp_snir_fopform_32146fa7ad239b32",
    "deqp_snir_fopform_341007f9ba0cbf5c",
    "deqp_snir_fopform_350f4c7648a24ba0",
    "deqp_snir_fopform_376d9b61274270a4",
    "deqp_snir_fopform_3872771c81f752ed",
    "deqp_snir_fopform_3a6e6370dbdcffd2",
    "deqp_snir_fopform_3c484ab5d7e6e9f7",
    "deqp_snir_fopform_3e8b57ca73d235ee",
    "deqp_snir_fopform_41dc17ac95296862",
    "deqp_snir_fopform_47d9abadcc62a346",
    "deqp_snir_fopform_4bb705928a8efe01",
    "deqp_snir_fopform_4c82f090e9e30bfd",
    "deqp_snir_fopform_4dcf6f55f813590e",
    "deqp_snir_fopform_4dde1f7e5a1f5c73",
    "deqp_snir_fopform_4fa5af97c7df1c17",
    "deqp_snir_fopform_4fab8975265e072b",
    "deqp_snir_fopform_529bc7d4cb56364c",
    "deqp_snir_fopform_54a099b5339c8bb5",
    "deqp_snir_fopform_5517e266e0b7744c",
    "deqp_snir_fopform_573ecc09976c8124",
    "deqp_snir_fopform_5b76c6d7034d3d29",
    "deqp_snir_fopform_5c6595799c7a09ff",
    "deqp_snir_fopform_5cc1e63e8cbee660",
    "deqp_snir_fopform_5df6b467ca2c6cab",
    "deqp_snir_fopform_600bb36d4d9dfa6a",
    "deqp_snir_fopform_60a5f5df8e39ccf8",
    "deqp_snir_fopform_68c9dcc439678a14",
    "deqp_snir_fopform_6d84503ca059669c",
    "deqp_snir_fopform_6d973deea047c946",
    "deqp_snir_fopform_71ef723e2b2a2e24",
    "deqp_snir_fopform_749b9e0849d64a57",
    "deqp_snir_fopform_766d50592ca2a51e",
    "deqp_snir_fopform_772604f0c5e8538a",
    "deqp_snir_fopform_79b9b70c49da206c",
    "deqp_snir_fopform_833c79daa031840a",
    "deqp_snir_fopform_8644d22d02f2ec66",
    "deqp_snir_fopform_873f641e3fcd8818",
    "deqp_snir_fopform_88addc06cd73f20c",
    "deqp_snir_fopform_893b93c2f93b1c6f",
    "deqp_snir_fopform_8b2e21a0accef93d",
    "deqp_snir_fopform_93814e37447462ee",
    "deqp_snir_fopform_9673e01aae421164",
    "deqp_snir_fopform_9b81acdb7be89803",
    "deqp_snir_fopform_9ef9351250904eeb",
    "deqp_snir_fopform_a04b71a6aae58149",
    "deqp_snir_fopform_a22c2fb355c05541",
    "deqp_snir_fopform_a8288205521a8491",
    "deqp_snir_fopform_aa7aa404d6261989",
    "deqp_snir_fopform_ab6ba0791fcb9138",
    "deqp_snir_fopform_ac50d89193768f87",
    "deqp_snir_fopform_acd10be272cdaa0b",
    "deqp_snir_fopform_ad63bccc2f11f994",
    "deqp_snir_fopform_ae8e681c23d6857d",
    "deqp_snir_fopform_b2a631b2df6f6333",
    "deqp_snir_fopform_b65e53fe080c384d",
    "deqp_snir_fopform_b7ba4f2c63bee214",
    "deqp_snir_fopform_b8f9f07642d073c5",
    "deqp_snir_fopform_ba62f4545ebe3691",
    "deqp_snir_fopform_bb326ff558c1914f",
    "deqp_snir_fopform_bd40d306e0b3c1f6",
    "deqp_snir_fopform_bee9d4c150d6efe5",
    "deqp_snir_fopform_bf925d2a6c4fef17",
    "deqp_snir_fopform_c1eead486a6f4eae",
    "deqp_snir_fopform_c3b384191265cd2a",
    "deqp_snir_fopform_c661ad1d2401236c",
    "deqp_snir_fopform_c663e23082b82158",
    "deqp_snir_fopform_c7f55ceeb7d2b289",
    "deqp_snir_fopform_ca4d12eac86a288c",
    "deqp_snir_fopform_cb5b5d62abd24daa",
    "deqp_snir_fopform_d0f1edc11d660528",
    "deqp_snir_fopform_d9d325e3ba75b971",
    "deqp_snir_fopform_da33ecbedcf52bc0",
    "deqp_snir_fopform_e07f6644f1c1ed5a",
    "deqp_snir_fopform_e160afbe03229210",
    "deqp_snir_fopform_e1b1a78a9b93a589",
    "deqp_snir_fopform_e38b08616d7a9a63",
    "deqp_snir_fopform_e4c6d04524cf1d02",
    "deqp_snir_fopform_e7ca619374836a6a",
    "deqp_snir_fopform_e858044f48fe19f2",
    "deqp_snir_fopform_e8d960bdf72182fe",
    "deqp_snir_fopform_ea9d57d5aacde0ca",
    "deqp_snir_fopform_ed86def1518a7c12",
    "deqp_snir_fopform_efcab3d56622be62",
    "deqp_snir_fopform_f0461c3b7f2862fa",
    "deqp_snir_fopform_f0a0137ec8d224c2",
    "deqp_snir_fopform_f36767390730899f",
    "deqp_snir_fopform_f385619f147a1a07",
    "deqp_snir_fopform_f8eaf3ac4b1b258d",
    "deqp_snir_fopform_fb443962da951fe9",
    "deqp_snir_fopform_fdfb41fed3a753f4",
];

/// The same, programs whose reference an earlier test made.
const LOWERED_EARLIER: &[&str] = &[
    "deqp_arith_op_geometric_cross_fs_mediump",
    "deqp_c1_fobasic_bs80",
    "deqp_constres_n3_cond_fragment_17",
    "deqp_ctrlres_fs_float_cond_bvec_else",
    "deqp_ctrlres_fs_int_uniform_dead_bvec",
    "deqp_ctrlres_fs_ivec4_eq_else_colour",
    "deqp_ctrlres_fs_ivec_nested",
    "deqp_fclane_op_pair_other",
    "deqp_fclane_rnd_vec4",
    "deqp_fclres_f2f32_swizzle",
    "deqp_fcr4_mat3_mat3_mul_lp",
    "deqp_fcr4_mat3_mat3_mul_mp",
    "deqp_fcr4_mat3_mulassign_mp",
    "deqp_fsconstb_conditionals_32",
    "deqp_fsintres_rnd_sconv68",
    "deqp_fsopform_cn_rnd_expr59",
    "deqp_fsopform_if_inter_21",
    "deqp_fsopform_ma_rnd_swz0",
    "deqp_fsopform_maob_rnd_cond40",
    "deqp_fsopform_maob_rnd_expr1",
    "deqp_fsopform_mb_cond4_combined",
    "deqp_fsopform_mbf_matdiv_mat3",
    "deqp_fsopform_mbf_rnd_expr51",
    "deqp_fsopform_nf_cross_highp",
    "deqp_fsopform_ob_rnd_expr0",
    "deqp_fsopform_tw_rnd_cond42",
    "deqp_fsopform_tw_rnd_expr11",
    "deqp_fsopform_tw_rnd_expr15",
    "deqp_fsopform_tw_rnd_expr98",
    "deqp_fsopform_tw_rnd_sconv85",
    "deqp_fsunires_mat4_div_mat4",
    "deqp_halfswap_c236_c3_vecsub_component_write_direct_read",
    "deqp_intrnd_bool_uniform_select_comb",
    "deqp_intrnd_trunc_lane_fs",
    "deqp_intval3_rsg_condcomb80_fs",
    "deqp_intval3_rsg_exp76_fs",
    "deqp_intvalue2_rsg_cmp27",
    "deqp_kfold_c_conv74_fs",
    "deqp_misc2_algebraic_random13",
    "deqp_mixprec2_rnd_swz4",
    "deqp_posvaryres_var_vec3_sloop",
    "deqp_texbias_tk_rnd_2d_sum_shared",
    "deqp_unitype_other_cond55",
];

/// The programs with a flat varying the path compiles to Mesa's words
/// (plan #494 item flat-vary-b): the references made for it.
const FLAT: &[&str] = &[
    /* random.scalar_conversion.combined.31 */
    "deqp_snir_fopform_261af24ddcba8ea3",
    /* fragment_ops.interaction.basic_shader.51 */
    "deqp_snir_fopform_2e18b6f486672096",
    /* fragment_ops.interaction.basic_shader.46 */
    "deqp_snir_fopform_549af34a5fcf594e",
    /* random.conditionals.combined.89 */
    "deqp_snir_fopform_a52f505c0fe78718",
    /* random.basic_expression.combined.47 */
    "deqp_snir_fopform_ca8b09f7458d4233",
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_pinned_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED.iter().chain(LOWERED_EARLIER) {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_flat_program_is_mesa_s_words_on_the_path_and_sets_the_flag() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in FLAT {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        let r = mali_ref::Reference::load(name);
        let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
        let mut buf = vec![0u8; 64 << 20];
        let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
        let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
        match product::compile_program(src, &a) {
            Ok(p) if p.fs.info.uses_flat_shading => {}
            Ok(_) => bad.push(format!("{name}: the fragment stage does not set uses_flat_shading")),
            Err(_) => {} /* reported above */
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
