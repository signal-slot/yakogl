// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment control-flow and indexing dEQP-GLES2 programs
//! (`shaders.loops.*`, `shaders.indexing.*`) that the OK3572-C does not pass
//! at 02d37ba7 and that the Mali shader NIR path (feature `mali-shader-nir`,
//! issue #11251, docs/notes/mali-shader-nir.md) already compiles to Mesa's
//! words (plan #494, item snir-pin-fcflow-r0; measured with
//! tools/mali/snir_deqp.py). Each program is a reference pair under
//! `tools/mali/testdata/deqp_snir_fcflow_<program id>.*` (the harvest's
//! program id; Mesa 26.2.1's words drawn by tools/mali/deqp_ref.sh), and the
//! path, reached through `snir::product::compile_program`, must give those
//! words byte for byte, a kept loop's pass counter left out (the product
//! adds it, `snir/loop_cap.rs`; Mesa has none). The FAU words are the product's record's, made after
//! the path, so they are not compared here (as tests/mali_snir_returns.rs).
//! This pins what the path does; it moves no class of snir/scope.rs.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fcflow_r0
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{loop_cap, product, PassError};
/// Each program, with the case that names it in the harvest and whether the old path
/// compiles it today.
const PROGRAMS: &[&str] = &[
    /* indexing.matrix_subscript.mat2_dynamic_write_dynamic_loop_read_fragment (old path: refused) */
    "deqp_snir_fcflow_20e000281865af86",
    /* indexing.matrix_subscript.mat2_dynamic_write_dynamic_read_fragment (old path: refused) */
    "deqp_snir_fcflow_f42fbb8158a5bfaa",
    /* indexing.matrix_subscript.mat2_dynamic_write_static_loop_read_fragment (old path: refused) */
    "deqp_snir_fcflow_927eac639f73756e",
    /* indexing.matrix_subscript.mat2_dynamic_write_static_read_fragment (old path: refused) */
    "deqp_snir_fcflow_c04af97e4b4316f2",
    /* indexing.matrix_subscript.mat2_static_write_dynamic_read_fragment (old path: compiles) */
    "deqp_snir_fcflow_b72635a956d49002",
    /* indexing.matrix_subscript.mat3_static_write_dynamic_read_fragment (old path: compiles) */
    "deqp_snir_fcflow_be930960b0341b32",
    /* indexing.matrix_subscript.mat4_static_write_dynamic_read_fragment (old path: compiles) */
    "deqp_snir_fcflow_58babb886b92609b",
    /* indexing.tmp_array.float_dynamic_write_dynamic_loop_read_fragment (old path: refused) */
    "deqp_snir_fcflow_f3948e2de166d150",
    /* indexing.tmp_array.float_dynamic_write_dynamic_read_fragment (old path: refused) */
    "deqp_snir_fcflow_6e228b96f2f2dad9",
    /* indexing.tmp_array.float_dynamic_write_static_loop_read_fragment (old path: refused) */
    "deqp_snir_fcflow_779e34071e3fadfe",
    /* indexing.tmp_array.float_dynamic_write_static_read_fragment (old path: refused) */
    "deqp_snir_fcflow_fe0ca8dfa7d40c6f",
    /* indexing.tmp_array.float_static_write_dynamic_read_fragment (old path: compiles) */
    "deqp_snir_fcflow_3b8fef42b905d579",
    /* indexing.tmp_array.vec2_static_write_dynamic_read_fragment (old path: compiles) */
    "deqp_snir_fcflow_4fd11396ca754430",
    /* indexing.tmp_array.vec3_static_write_dynamic_read_fragment (old path: compiles) */
    "deqp_snir_fcflow_1e746a6f05cb4dd7",
    /* indexing.tmp_array.vec4_static_write_dynamic_read_fragment (old path: compiles) */
    "deqp_snir_fcflow_9c5cff72b707507d",
    /* indexing.varying_array.float_dynamic_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_7745705851ef06e7",
    /* indexing.varying_array.float_dynamic_write_dynamic_read (old path: compiles) */
    "deqp_snir_fcflow_67698c1253022491",
    /* indexing.varying_array.float_static_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_cea53b0d936a1e66",
    /* indexing.varying_array.float_static_write_dynamic_read (old path: compiles) */
    "deqp_snir_fcflow_8aabd8f0ef5fe602",
    /* indexing.varying_array.vec2_dynamic_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_dbccabb9932cc6a3",
    /* indexing.varying_array.vec2_dynamic_write_dynamic_read (old path: compiles) */
    "deqp_snir_fcflow_cb6275f53d291c05",
    /* indexing.varying_array.vec2_static_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_3637d747eda65f60",
    /* indexing.varying_array.vec2_static_write_dynamic_read (old path: compiles) */
    "deqp_snir_fcflow_1350b0eb6f2c9b19",
    /* indexing.varying_array.vec3_dynamic_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_f9cf3bed65a27bb9",
    /* indexing.varying_array.vec3_dynamic_write_dynamic_read (old path: compiles) */
    "deqp_snir_fcflow_da0fa8d0ca0a8581",
    /* indexing.varying_array.vec3_dynamic_write_static_loop_read (old path: refused) */
    "deqp_snir_fcflow_ec5aa2b7aee7812f",
    /* indexing.varying_array.vec3_static_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_afbbd40391a49dcf",
    /* indexing.varying_array.vec3_static_write_dynamic_read (old path: compiles) */
    "deqp_snir_fcflow_278af77f6eba5de8",
    /* indexing.varying_array.vec3_static_write_static_loop_read (old path: refused) */
    "deqp_snir_fcflow_6d973deea047c946",
    /* indexing.varying_array.vec4_dynamic_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_3311cdf8de003886",
    /* indexing.varying_array.vec4_static_write_dynamic_loop_read (old path: refused) */
    "deqp_snir_fcflow_60b4737eb71335dc",
    /* indexing.vector_subscript.vec4_component_write_component_read_fragment (old path: refused) */
    "deqp_snir_fcflow_4dcf6f55f813590e",
    /* indexing.vector_subscript.vec4_component_write_direct_read_fragment (old path: refused) */
    "deqp_snir_fcflow_cfafe3f2c6d95458",
    /* indexing.vector_subscript.vec4_component_write_static_subscript_read_fragment (old path: refused) */
    "deqp_snir_fcflow_a04b71a6aae58149",
    /* indexing.vector_subscript.vec4_static_subscript_write_component_read_fragment (old path: refused) */
    "deqp_snir_fcflow_5b76c6d7034d3d29",
    /* indexing.vector_subscript.vec4_static_subscript_write_direct_read_fragment (old path: refused) */
    "deqp_snir_fcflow_ab6ba0791fcb9138",
    /* indexing.vector_subscript.vec4_static_subscript_write_static_subscript_read_fragment (old path: refused) */
    "deqp_snir_fcflow_3872771c81f752ed",
    /* loops.do_while_constant_iterations.101_iterations_fragment (old path: compiles) */
    "deqp_snir_fcflow_0872789425c2262d",
    /* loops.do_while_dynamic_iterations.basic_highp_float_fragment (old path: compiles) */
    "deqp_snir_fcflow_bacf8a497c4fcb10",
    /* loops.do_while_dynamic_iterations.conditional_break_fragment (old path: compiles) */
    "deqp_snir_fcflow_fdfb0cd2369e35e7",
    /* loops.do_while_dynamic_iterations.conditional_break_vertex (old path: compiles) */
    "deqp_snir_fcflow_382f9727f4cc061f",
    /* loops.do_while_dynamic_iterations.conditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_68ef8a5bfe950895",
    /* loops.do_while_dynamic_iterations.double_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_8b4830e76e254470",
    /* loops.do_while_dynamic_iterations.infinite_with_conditional_break_fragment (old path: refused) */
    "deqp_snir_fcflow_3653963a4a4ae9e6",
    /* loops.do_while_dynamic_iterations.mixed_break_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_9ab6e2b32cd4442a",
    /* loops.do_while_dynamic_iterations.mixed_break_continue_vertex (old path: compiles) */
    "deqp_snir_fcflow_d7f7ff315e2360a1",
    /* loops.do_while_dynamic_iterations.nested_fragment (old path: compiles) */
    "deqp_snir_fcflow_6a189faa59366263",
    /* loops.do_while_dynamic_iterations.nested_sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_92a36a12c60f191b",
    /* loops.do_while_dynamic_iterations.nested_sequence_vertex (old path: compiles) */
    "deqp_snir_fcflow_7a2515e5c7206ed9",
    /* loops.do_while_dynamic_iterations.nested_tricky_dataflow_1_fragment (old path: compiles) */
    "deqp_snir_fcflow_1fb96de42b6e249a",
    /* loops.do_while_dynamic_iterations.nested_tricky_dataflow_1_vertex (old path: compiles) */
    "deqp_snir_fcflow_b7d9db0544754415",
    /* loops.do_while_dynamic_iterations.nested_tricky_dataflow_2_fragment (old path: refused) */
    "deqp_snir_fcflow_006b56805330f9bf",
    /* loops.do_while_dynamic_iterations.nested_tricky_dataflow_2_vertex (old path: compiles) */
    "deqp_snir_fcflow_4c934b8afdadf199",
    /* loops.do_while_dynamic_iterations.nested_vertex (old path: compiles) */
    "deqp_snir_fcflow_e4bd5baeabaf5d15",
    /* loops.do_while_dynamic_iterations.select_iteration_count_fragment (old path: refused) */
    "deqp_snir_fcflow_add16ced809e792d",
    /* loops.do_while_dynamic_iterations.sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_33615ebacd82a6b7",
    /* loops.do_while_dynamic_iterations.unconditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_067bc2538d9b8b12",
    /* loops.do_while_uniform_iterations.basic_highp_float_fragment (old path: compiles) */
    "deqp_snir_fcflow_fa84d45654a6c28d",
    /* loops.do_while_uniform_iterations.conditional_break_fragment (old path: compiles) */
    "deqp_snir_fcflow_17a7511dc7504adb",
    /* loops.do_while_uniform_iterations.conditional_break_vertex (old path: compiles) */
    "deqp_snir_fcflow_0803e2cdb807fdef",
    /* loops.do_while_uniform_iterations.conditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_8e360569e66643aa",
    /* loops.do_while_uniform_iterations.double_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_43a4c2885b46669e",
    /* loops.do_while_uniform_iterations.infinite_with_conditional_break_fragment (old path: refused) */
    "deqp_snir_fcflow_f0a0320d46d80a40",
    /* loops.do_while_uniform_iterations.mixed_break_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_c5fa2f111233d9c8",
    /* loops.do_while_uniform_iterations.mixed_break_continue_vertex (old path: compiles) */
    "deqp_snir_fcflow_a75547ea19b8bdbd",
    /* loops.do_while_uniform_iterations.nested_fragment (old path: compiles) */
    "deqp_snir_fcflow_0c04448084094d8f",
    /* loops.do_while_uniform_iterations.nested_sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_78441131551446e9",
    /* loops.do_while_uniform_iterations.nested_sequence_vertex (old path: compiles) */
    "deqp_snir_fcflow_73fdd5706681186c",
    /* loops.do_while_uniform_iterations.nested_tricky_dataflow_1_fragment (old path: compiles) */
    "deqp_snir_fcflow_aa0e8c92c89d15f7",
    /* loops.do_while_uniform_iterations.nested_tricky_dataflow_1_vertex (old path: compiles) */
    "deqp_snir_fcflow_8ab7143af7583c04",
    /* loops.do_while_uniform_iterations.nested_tricky_dataflow_2_fragment (old path: refused) */
    "deqp_snir_fcflow_96fbba9f8c063469",
    /* loops.do_while_uniform_iterations.nested_tricky_dataflow_2_vertex (old path: compiles) */
    "deqp_snir_fcflow_a8167e2955e98efa",
    /* loops.do_while_uniform_iterations.nested_vertex (old path: compiles) */
    "deqp_snir_fcflow_36354d8f35999c9c",
    /* loops.do_while_uniform_iterations.sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_0fe48bbc606e9290",
    /* loops.do_while_uniform_iterations.unconditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_f5f6999ff2c65f08",
    /* loops.for_dynamic_iterations.basic_highp_float_fragment (old path: compiles) */
    "deqp_snir_fcflow_2296cdee89660650",
    /* loops.for_dynamic_iterations.nested_fragment (old path: compiles) */
    "deqp_snir_fcflow_1a2013d83f74feab",
    /* loops.for_dynamic_iterations.nested_sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_26bb16da53c75897",
    /* loops.for_dynamic_iterations.nested_tricky_dataflow_1_fragment (old path: compiles) */
    "deqp_snir_fcflow_2327151f65039a3b",
    /* loops.for_dynamic_iterations.nested_tricky_dataflow_1_vertex (old path: compiles) */
    "deqp_snir_fcflow_0eb8016fb799e640",
    /* loops.for_dynamic_iterations.nested_tricky_dataflow_2_fragment (old path: compiles) */
    "deqp_snir_fcflow_0a7a568b84d5b1b4",
    /* loops.for_dynamic_iterations.nested_tricky_dataflow_2_vertex (old path: compiles) */
    "deqp_snir_fcflow_5b604046378abfb8",
    /* loops.for_dynamic_iterations.select_iteration_count_fragment (old path: refused) */
    "deqp_snir_fcflow_d06a8c498ae64249",
    /* loops.for_dynamic_iterations.sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_ab5f38ba4fa34606",
    /* loops.for_dynamic_iterations.unconditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_672804aba5389b23",
    /* loops.for_uniform_iterations.basic_highp_float_fragment (old path: compiles) */
    "deqp_snir_fcflow_216eaed3a86e7db2",
    /* loops.for_uniform_iterations.nested_fragment (old path: compiles) */
    "deqp_snir_fcflow_e70d1db4120bc8eb",
    /* loops.for_uniform_iterations.nested_sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_0fefbfda3fcdf75d",
    /* loops.for_uniform_iterations.nested_tricky_dataflow_1_fragment (old path: compiles) */
    "deqp_snir_fcflow_486dabb5ed134ade",
    /* loops.for_uniform_iterations.nested_tricky_dataflow_1_vertex (old path: compiles) */
    "deqp_snir_fcflow_279b9e5d555d7191",
    /* loops.for_uniform_iterations.nested_tricky_dataflow_2_fragment (old path: compiles) */
    "deqp_snir_fcflow_697df7d80d67ee8f",
    /* loops.for_uniform_iterations.nested_tricky_dataflow_2_vertex (old path: compiles) */
    "deqp_snir_fcflow_c6c89b2a1ae7237a",
    /* loops.for_uniform_iterations.sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_fa24406015780bfd",
    /* loops.for_uniform_iterations.unconditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_493dd3c37c007eb6",
    /* loops.while_constant_iterations.101_iterations_fragment (old path: compiles) */
    "deqp_snir_fcflow_073f7d1f4d3506c0",
    /* loops.while_dynamic_iterations.basic_highp_float_fragment (old path: compiles) */
    "deqp_snir_fcflow_224819cdd3c731ef",
    /* loops.while_dynamic_iterations.infinite_with_conditional_break_fragment (old path: refused) */
    "deqp_snir_fcflow_2e8542db7ffdab19",
    /* loops.while_dynamic_iterations.nested_fragment (old path: compiles) */
    "deqp_snir_fcflow_06b1967d2b046a9e",
    /* loops.while_dynamic_iterations.nested_sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_38bfc5974561b0de",
    /* loops.while_dynamic_iterations.nested_sequence_vertex (old path: compiles) */
    "deqp_snir_fcflow_a6208c72aec68c07",
    /* loops.while_dynamic_iterations.nested_tricky_dataflow_1_fragment (old path: compiles) */
    "deqp_snir_fcflow_cbc6d9847ea7e53a",
    /* loops.while_dynamic_iterations.nested_tricky_dataflow_1_vertex (old path: compiles) */
    "deqp_snir_fcflow_840b0e6db59d77a1",
    /* loops.while_dynamic_iterations.nested_tricky_dataflow_2_fragment (old path: compiles) */
    "deqp_snir_fcflow_264aadf411a6eac4",
    /* loops.while_dynamic_iterations.nested_tricky_dataflow_2_vertex (old path: compiles) */
    "deqp_snir_fcflow_e301c42fbb4c4e1e",
    /* loops.while_dynamic_iterations.nested_vertex (old path: compiles) */
    "deqp_snir_fcflow_d8c3246bfc433e7c",
    /* loops.while_dynamic_iterations.select_iteration_count_fragment (old path: refused) */
    "deqp_snir_fcflow_110f370e5a028465",
    /* loops.while_dynamic_iterations.sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_2cbb01656770ab9f",
    /* loops.while_dynamic_iterations.unconditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_d7db6677e178a0f0",
    /* loops.while_uniform_iterations.basic_highp_float_fragment (old path: compiles) */
    "deqp_snir_fcflow_a321585b7ec09389",
    /* loops.while_uniform_iterations.infinite_with_conditional_break_fragment (old path: refused) */
    "deqp_snir_fcflow_ffd18f630e76ab37",
    /* loops.while_uniform_iterations.nested_fragment (old path: compiles) */
    "deqp_snir_fcflow_c18f2ea4bcd5c281",
    /* loops.while_uniform_iterations.nested_sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_e0b6d23a28c30462",
    /* loops.while_uniform_iterations.nested_sequence_vertex (old path: compiles) */
    "deqp_snir_fcflow_1f00b1f00f017932",
    /* loops.while_uniform_iterations.nested_tricky_dataflow_1_fragment (old path: compiles) */
    "deqp_snir_fcflow_0c44a805a8462142",
    /* loops.while_uniform_iterations.nested_tricky_dataflow_1_vertex (old path: compiles) */
    "deqp_snir_fcflow_ca389214e9a0e895",
    /* loops.while_uniform_iterations.nested_tricky_dataflow_2_fragment (old path: compiles) */
    "deqp_snir_fcflow_3c9920032bf7de84",
    /* loops.while_uniform_iterations.nested_tricky_dataflow_2_vertex (old path: compiles) */
    "deqp_snir_fcflow_8d3b3a36830ea389",
    /* loops.while_uniform_iterations.nested_vertex (old path: compiles) */
    "deqp_snir_fcflow_735ae96db89d6370",
    /* loops.while_uniform_iterations.sequence_fragment (old path: compiles) */
    "deqp_snir_fcflow_f7cc8cf5eaaae240",
    /* loops.while_uniform_iterations.unconditional_continue_fragment (old path: compiles) */
    "deqp_snir_fcflow_710130a048aee865",
];
/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("keep");
    let mut buf = vec![0u8; 16 << 20];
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
#[test]
fn each_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let diff = |pair: &mali_ref::Pair| -> Vec<String> {
                    mali_ref::differences(&r, pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
                };
                let mut d = diff(&pair);
                if !d.is_empty() {
                    /* a kept loop's pass counter (snir/loop_cap.rs), this
                     * back end's one deliberate deviation from Mesa
                     * (docs/notes/mali-loop-board-failures.md): the
                     * program without it must be Mesa's */
                    if let Ok(plain) = loop_cap::without(|| program(&r.vs, &r.fs)) {
                        if diff(&plain).is_empty() {
                            d.clear();
                        }
                    }
                }
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}
