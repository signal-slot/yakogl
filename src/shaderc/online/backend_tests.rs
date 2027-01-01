// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The tests of `online::backend` (its `tests` module): the entry points,
//! the cache and the record keys, on shaders the build's code generator
//! compiles.

use super::*;
use std::string::String;
use std::vec::Vec;

use super::store::test_lock;

/// shc_online_compiler_runs counts a compile the cache could not answer,
/// and not one it answered.
#[test]
fn the_compiler_run_count_counts_compiles_not_cache_hits() {
    let _serial = test_lock();
    let f = SHC_ONLINE.compile.unwrap();
    /* Text no other test compiles, so the first compile is a miss. */
    let src = b"precision mediump float; void main(){ gl_FragColor = vec4(0.5); } // compile count\n\0";
    let compile = || {
        let mut sh = crate::shaderc::ShcShader::ZERO;
        // SAFETY: a NUL-terminated source and a real output; no log.
        let rc = unsafe {
            f(
                crate::shaderc::SHC_STAGE_FRAGMENT,
                src.as_ptr() as *const core::ffi::c_char,
                &mut sh,
                core::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(rc, 0);
        sh
    };
    let runs = store::shc_online_compiler_runs;
    let n0 = runs();
    let a = compile();
    assert_eq!(runs(), n0.wrapping_add(1), "a miss is one run");
    let b = compile();
    assert_eq!(runs(), n0.wrapping_add(1), "a cache hit is not a run");
    crate::shaderc::release_shader(&b);
    crate::shaderc::release_shader(&a);
}

/// The known positive for the compiler-run counter on the GC7000, every
/// path a draw can take to the compiler: a stage compile, the link's
/// source check, the sampler-state question and a front-face variant each
/// move it; the same variant asked for again is a cache hit and does not.
/// A board record's "0 compiler runs" means none of these ran.
#[test]
#[cfg(feature = "gpu-vivante")]
fn every_draw_time_compiler_path_moves_the_run_counter_on_the_gc7000() {
    let _serial = test_lock();
    let runs = store::shc_online_compiler_runs;
    /* Text no other test compiles, so nothing is a cache hit by accident. */
    let vs_src = b"attribute vec4 p; varying vec2 t; void main(){ t = p.xy; gl_Position = p; } // runs vs\n\0";
    let fs_src = b"precision mediump float; uniform sampler2D s; varying vec2 t;\n\
            void main(){ gl_FragColor = gl_FrontFacing ? texture2D(s, t) : vec4(0.0); } // runs fs\n\0";
    let mut vs = ShcShader::ZERO;
    let mut fs = ShcShader::ZERO;
    let n0 = runs();
    // SAFETY: NUL-terminated sources, real outputs, no logs.
    unsafe {
        assert_eq!(
            online_compile(SHC_STAGE_VERTEX, vs_src.as_ptr() as *const c_char, &mut vs, core::ptr::null_mut(), 0),
            0
        );
        assert_eq!(
            online_compile(SHC_STAGE_FRAGMENT, fs_src.as_ptr() as *const c_char, &mut fs, core::ptr::null_mut(), 0),
            0
        );
    }
    assert_eq!(runs().wrapping_sub(n0), 2, "two stage compiles");
    let n1 = runs();
    // SAFETY: two shaders this back end compiled; no log.
    assert_eq!(unsafe { online_link(&vs, &mut fs, core::ptr::null_mut(), 0) }, 0);
    assert!(runs().wrapping_sub(n1) >= 1, "the link's source check runs the front end");
    let n2 = runs();
    // SAFETY: a shader this back end compiled.
    let _ = unsafe { online_lod_sensitivity(&fs) };
    assert_eq!(runs().wrapping_sub(n2), 1, "the sampler-state question runs the front end");
    let n3 = runs();
    let mut flipped = ShcShader::ZERO;
    let key = crate::shaderc::SHC_VIV_KEY_FRONT_FLIPPED;
    // SAFETY: a shader this back end compiled, a real output, no log.
    assert_eq!(unsafe { online_blend_variant(&fs, key, &mut flipped, core::ptr::null_mut(), 0) }, 0);
    assert_eq!(runs().wrapping_sub(n3), 1, "the front-face variant is a compile");
    let n4 = runs();
    let mut again = ShcShader::ZERO;
    // SAFETY: as above.
    assert_eq!(unsafe { online_blend_variant(&fs, key, &mut again, core::ptr::null_mut(), 0) }, 0);
    assert_eq!(runs(), n4, "asked again it is a cache hit");
    for sh in [&again, &flipped, &fs, &vs] {
        release(sh);
    }
}

/// A shader this compiler made is not a row of the offline table: its
/// `priv` points at its record in the keep region, and the table's
/// reader answers None for it (and "" for its name) instead of reading
/// the record as a row. A real row is found; a pointer into a row is not.
#[test]
#[cfg(not(feature = "no-shader-table"))]
fn a_compiled_shader_is_not_read_as_a_table_row() {
    let _serial = test_lock();
    let src = b"precision mediump float; void main(){ gl_FragColor = vec4(0.75); } // not a row\n\0";
    let mut sh = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source and a real output; no log.
    let rc =
        unsafe { online_compile(SHC_STAGE_FRAGMENT, src.as_ptr() as *const c_char, &mut sh, core::ptr::null_mut(), 0) };
    assert_eq!(rc, 0);
    assert!(!sh.priv_.is_null() && store::in_keep(sh.priv_ as *const u8), "the record is in the keep region");
    assert!(crate::shaderc::table_row_of(&sh).is_none());
    assert_eq!(crate::shaderc::shader_source_name(&sh), "");
    release(&sh);
    let row = &crate::shaderc::mesa_reference::SHC_BLOB_TABLE[0];
    let mut t = row.shader;
    t.priv_ = row as *const crate::shaderc::ShcBlob as *const core::ffi::c_void;
    assert!(core::ptr::eq(crate::shaderc::table_row_of(&t).expect("a row"), row));
    t.priv_ = (t.priv_ as usize + 8) as *const core::ffi::c_void;
    assert!(crate::shaderc::table_row_of(&t).is_none(), "inside a row is not a row");
}

/// A back end registered before the first `shaderc::backend()` call is
/// kept: the selection that installs this back end runs only when
/// nothing was registered. Without the registration counting, an image
/// with this compiler could not select the table at all (the first GL
/// call put this back end over it), which the host harness's A/B hit.
#[test]
#[cfg(not(feature = "no-shader-table"))]
fn an_explicit_registration_survives_the_first_selection() {
    let _serial = test_lock();
    // SAFETY: single-threaded under the test lock; both put back below.
    let (was_selected, was) = unsafe { (*SELECTED.get(), crate::shaderc::g_shaderc) };
    // SAFETY: as above.
    unsafe { *SELECTED.get() = false };
    // SAFETY: as above.
    unsafe { crate::shaderc::offline::shc_offline_register() };
    select(true);
    // SAFETY: as above.
    let kept = unsafe { crate::shaderc::g_shaderc };
    assert!(core::ptr::eq(kept, &crate::shaderc::offline::SHC_OFFLINE), "the registered table is kept");
    /* the control: nothing registered, the selection installs this one */
    // SAFETY: as above.
    unsafe { *SELECTED.get() = false };
    select(true);
    // SAFETY: as above.
    let installed = unsafe { crate::shaderc::g_shaderc };
    assert!(core::ptr::eq(installed, &SHC_ONLINE), "with no registration the compiler is installed");
    // SAFETY: as above.
    unsafe { (*SELECTED.get(), crate::shaderc::g_shaderc) = (was_selected, was) };
}

/// Run `online_compile` on `text`; the code and the log come back.
fn compile(stage: u32, text: &[u8]) -> (i32, String) {
    let mut src = Vec::from(text);
    src.push(0);
    let mut log = [0x55 as c_char; 512];
    let mut out = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source, a real output, and a log of the
    // announced size.
    let rc = unsafe { online_compile(stage, src.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the writer NUL-terminated the log.
    let text = unsafe { cstr_bytes(log.as_ptr()) };
    (rc, String::from_utf8_lossy(text).into_owned())
}

#[test]
fn a_null_source_is_refused_and_says_so() {
    let _serial = test_lock();
    let mut log = [0x55 as c_char; 128];
    let mut out = ShcShader::ZERO;
    // SAFETY: a null source with a valid output and log.
    let rc = unsafe { online_compile(SHC_STAGE_VERTEX, core::ptr::null(), &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, -EINVAL);
    // SAFETY: the writer NUL-terminated the log.
    let text = unsafe { cstr_bytes(log.as_ptr()) };
    assert!(String::from_utf8_lossy(text).contains("NULL"));
}

/// On the PowerVR a fragment shader the USC half cannot build yet (here
/// an output written inside a kept loop) says so as -ENOTSUP naming the gap: "this build cannot" and
/// "your shader is invalid" send a reader to different places.
#[cfg(feature = "gpu-powervr")]
#[test]
fn a_powervr_fragment_shader_the_back_end_cannot_build_is_a_named_gap_and_not_a_rejection() {
    let _serial = test_lock();
    let (rc, log) = compile(
            SHC_STAGE_FRAGMENT,
            b"precision mediump float; uniform int n; void main(){ for (int i = 0; i < 4; i++) { if (i >= n) break; gl_FragColor = vec4(1.0); } }",
        );
    assert_eq!(rc, -ENOTSUP, "{log}");
    assert!(log.contains("an output written inside a loop"), "the log names the missing part: {log}");
    assert!(log.contains("fragment"), "and the stage: {log}");
}

/// The fragment shader dEQP-GLES3's texture.shadow group builds
/// (glsTextureTestUtil.cpp's template, PROGRAM_2D_SHADOW, mediump)
/// compiles through `online_compile` on the PowerVR: sampled depth,
/// then compared in the shader (powervr/select.rs shadow_compare).
/// Until the shadow arm it was refused ("... a shadow compare ... is not
/// selected yet"), 288 of the AM62P's 432 texture.shadow failures
/// (RESULTS 1r). What it computes is checked at the selection level
/// (select.rs a_shadow_look_up_compares_the_reference_with_the_depth_by_the_samplers_function);
/// this checks the whole chain takes it, down to the USC encoding.
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[cfg(feature = "gpu-powervr")]
// the PowerVR back end only. The GC7000 build was left out when it refused the shadow look-up (main red in
// gpu-vivante,shaderc-online since 564c9479); it selects it now (select/tex_shadow.rs: texld with the reference
// in SRC2), pinned instruction by instruction in tests/es3_shadow_gc.rs.
#[test]
fn a_powervr_shadow_look_up_compiles_as_deqp_builds_it() {
    let _serial = test_lock();
    let (rc, log) = compile(
        SHC_STAGE_FRAGMENT,
        b"#version 300 es
layout(location = 0) out mediump vec4 dEQP_FragColor;
in mediump vec2 v_texCoord;
uniform mediump float u_bias;
uniform mediump float u_ref;
uniform mediump vec4 u_colorScale;
uniform mediump vec4 u_colorBias;
uniform mediump sampler2DShadow u_sampler;

void main (void)
{
    dEQP_FragColor = vec4(texture(u_sampler, vec3(v_texCoord, u_ref)), 0.0, 0.0, 1.0) * u_colorScale + u_colorBias;
}
",
    );
    assert_eq!(rc, 0, "the shadow look-up compiles: {log}");
}

/// A USC pair with a varying links through the entry `glLinkProgram`
/// reaches, and the link gives the fragment varying the vertex shader's
/// output dword (a vec4 after gl_Position: 4) -- the number the driver's
/// coefficient program reads.
#[cfg(feature = "gpu-powervr")]
#[test]
fn a_powervr_pair_with_a_varying_links() {
    let _serial = test_lock();
    let compile_to = |stage: u32, text: &[u8], out: &mut ShcShader| {
        let mut src = Vec::from(text);
        src.push(0);
        let mut log = [0 as c_char; 256];
        // SAFETY: a NUL-terminated source, a real output and log.
        let rc = unsafe { online_compile(stage, src.as_ptr() as *const c_char, out, log.as_mut_ptr(), log.len()) };
        // SAFETY: the writer NUL-terminated the log.
        (rc, String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned())
    };
    let (mut vs, mut fs) = (ShcShader::ZERO, ShcShader::ZERO);
    let (rc, log) = compile_to(
            SHC_STAGE_VERTEX,
            b"attribute vec4 a_pos; attribute vec4 a_color; varying vec4 v_color; void main(){ gl_Position = a_pos; v_color = a_color; }",
            &mut vs,
        );
    assert_eq!(rc, 0, "{log}");
    let (rc, log) = compile_to(
        SHC_STAGE_FRAGMENT,
        b"precision mediump float; varying vec4 v_color; void main(){ gl_FragColor = v_color; }",
        &mut fs,
    );
    assert_eq!(rc, 0, "{log}");
    let mut log = [0 as c_char; 256];
    // SAFETY: two shaders this back end produced, and a log.
    let rc = unsafe { online_link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    // SAFETY: the writer NUL-terminated the log.
    let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
    assert_eq!(rc, 0, "{text}");
    assert_eq!((vs.vs_output_size, vs.varyings[0].vtxout_off), (8, 4));
    assert_eq!((fs.num_varyings, fs.varyings[0].vtxout_off, fs.uses_w), (1, 4, 1));
}

/// And es100_drawstep's pair compiles, through the entry an application
/// reaches by `glCompileShader`.
#[cfg(feature = "gpu-powervr")]
#[test]
fn the_powervr_drawstep_pair_compiles_through_the_public_entry_point() {
    let _serial = test_lock();
    let (rc, log) = compile(SHC_STAGE_VERTEX, b"attribute vec4 a_pos; void main(){ gl_Position = a_pos; }");
    assert_eq!(rc, 0, "{log}");
    let (rc, log) = compile(SHC_STAGE_FRAGMENT, b"void main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }");
    assert_eq!(rc, 0, "{log}");
}

/// On the GPU the compiler targets, that same shader compiles, through the
/// entry point an application reaches by `glCompileShader`.
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_literal_colour_fragment_shader_compiles_through_the_public_entry_point() {
    let _serial = test_lock();
    let (rc, log) = compile(SHC_STAGE_FRAGMENT, b"void main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }");
    assert_eq!(rc, 0, "{log}");
}

/// A source no front end can accept is a rejection, with the front end's
/// own diagnostic in the log where an application scrapes it.
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_source_that_is_not_glsl_is_rejected_with_a_reason() {
    let _serial = test_lock();
    let (rc, log) = compile(SHC_STAGE_FRAGMENT, b"void main(){ this is not glsl }");
    assert_eq!(rc, -EINVAL, "a bad shader is EINVAL, not ENOTSUP: {log}");
    assert!(log.starts_with("0:"), "the log keeps glslang's shape: {log}");
    assert!(log.len() > 3, "and says something: {log}");
}

#[test]
fn a_bad_stage_is_reported_as_the_caller_error_it_is() {
    let _serial = test_lock();
    let (rc, log) = compile(9, b"void main(){}");
    assert_eq!(rc, -EINVAL);
    assert!(log.contains("stage 9"), "{log}");
}

#[test]
fn nothing_is_cached_for_a_compile_that_failed() {
    let _serial = test_lock();
    /* A cache that remembered a failure as a shader would hand the next
     * caller a zeroed ShcShader -- a null USC pointer and zero dwords,
     * which the backend would go on to submit. The record is only made
     * after the compile succeeds. */
    cache_clear();
    /* A source no front end accepts, so the failure is the compile's own
     * and not a missing back end. */
    let _ = compile(SHC_STAGE_VERTEX, b"void main(){ this is not glsl }");
    let (used, overflowed, _, _) = stats();
    assert_eq!((used, overflowed), (0, 0), "a failed compile leaves the cache empty");
}

#[test]
fn blend_variant_of_a_foreign_shader_is_refused_rather_than_guessed() {
    let _serial = test_lock();
    /* A shader from another back end (the table, the server) carries a
     * `priv` this module cannot read. Compiling "the source" would mean
     * guessing which source, so it is refused instead. */
    let fs = ShcShader::ZERO;
    let mut out = ShcShader::ZERO;
    // SAFETY: two valid distinct shaders.
    let rc = unsafe { online_blend_variant(&fs, 0x1234, &mut out, core::ptr::null_mut(), 0) };
    assert_eq!(rc, -EINVAL);
}

/// A draw's variant points at the text of the record it was compiled from
/// rather than keep a copy of it (issue #29236: Streets' line shader is
/// 12.6 KB of text, and each variant of it kept one), and holds that
/// record: the variant outlives the caller's copy of its base, and the
/// last holder of the two frees both. Revert check: with `publish_as`
/// copying the text, the two texts are at two addresses.
#[test]
#[cfg(any(feature = "gpu-powervr", feature = "gpu-vivante"))]
fn a_variant_points_at_its_bases_text() {
    let _serial = test_lock();
    let before = store::keep_in_use();
    let fs = compile_out(
        SHC_STAGE_FRAGMENT,
        "precision mediump float; uniform vec4 c; void main(){ gl_FragColor = c * 0.5; } // a shared text\n",
    );
    /* a key that is a compile on this GPU: the PowerVR lowers blending
     * into the shader; the GC7000 blends in hardware, and compiles a
     * variant for a flipped front face */
    #[cfg(feature = "gpu-powervr")]
    let key = crate::shaderc::shc_blend_key(
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BF_INV_SRC_ALPHA,
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BF_INV_SRC_ALPHA,
        crate::shaderc::SHC_BLEND_ADD,
        crate::shaderc::SHC_BLEND_ADD,
    );
    #[cfg(feature = "gpu-vivante")]
    let key = crate::shaderc::SHC_VIV_KEY_FRONT_FLIPPED;
    let mut bv = ShcShader::ZERO;
    // SAFETY: a shader this back end compiled, a real output, no log.
    assert_eq!(unsafe { online_blend_variant(&fs, key, &mut bv, core::ptr::null_mut(), 0) }, 0);
    assert_ne!(bv.priv_, fs.priv_, "a record of its own");
    let text = base_of(&fs).unwrap().source;
    assert_eq!(base_of(&bv).unwrap().source.as_ptr(), text.as_ptr(), "the variant's text is its base's");
    assert_eq!(holders(&fs), Some(2), "the variant holds its base");
    release(&fs);
    assert_eq!(holders(&fs), Some(1), "the base lives while its variant does");
    release(&bv);
    assert_eq!(holders(&fs), None, "the variant's release let go of its base");
    assert_eq!(store::keep_in_use(), before, "both freed");
}

#[test]
fn blend_key_zero_is_the_shader_itself() {
    let _serial = test_lock();
    /* The GL core asks for key 0 on every unblended draw; answering it
     * must not need a compile or a cache slot. */
    let mut fs = ShcShader::ZERO;
    fs.temps = 7;
    let mut out = ShcShader::ZERO;
    // SAFETY: two valid distinct shaders.
    let rc = unsafe { online_blend_variant(&fs, 0, &mut out, core::ptr::null_mut(), 0) };
    assert_eq!((rc, out.temps), (0, 7));
}

#[test]
fn the_backend_table_is_complete() {
    /* A `None` here is a null function pointer the GL core would call. */
    assert!(SHC_ONLINE.compile.is_some() && SHC_ONLINE.link.is_some() && SHC_ONLINE.blend_variant.is_some());
}

#[test]
fn a_published_shader_points_at_its_own_record_and_its_own_source() {
    let _serial = test_lock();
    /* What blend_variant depends on: `priv` leads back to the source, so
     * a variant is compiled from the text that made the base shader and
     * not from whatever the caller happened to pass last. */
    cache_clear();
    let txn = store::begin_keep().expect("no compile is open");
    let rec = publish(txn, [7; 32], SHC_STAGE_FRAGMENT, 0, b"void main(){}", None, ShcShader::ZERO, Kept::EMPTY)
        .expect("the keep arena has room for one record");
    let back = base_of(&rec.shader).expect("priv leads back to the record");
    assert_eq!(back.source, b"void main(){}");
    assert_eq!(back.sha, [7; 32]);
    assert_eq!(stats().0, 1, "and it is in the cache");
    let sh = rec.shader;
    release(&sh);
    assert!(base_of(&sh).is_none(), "the last release frees the record");
    assert_eq!(stats().0, 0, "and takes it out of the cache");
    cache_clear();
}

/// A vertex shader both GPUs' code generators build, different for each
/// `i` so that the cache cannot answer it.
fn distinct_vs(i: u32) -> std::string::String {
    std::format!("attribute vec4 a_pos; void main(){{ gl_Position = a_pos + vec4({i}.0); }}")
}

/// Run `online_compile` and hand back the shader it made.
fn compile_out(stage: u32, text: &str) -> ShcShader {
    let mut src = Vec::from(text.as_bytes());
    src.push(0);
    let mut log = [0 as c_char; 256];
    let mut out = ShcShader::ZERO;
    // SAFETY: a NUL-terminated source, a real output, and a log of the
    // announced size.
    let rc = unsafe { online_compile(stage, src.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the writer NUL-terminated the log.
    let text = unsafe { cstr_bytes(log.as_ptr()) };
    assert_eq!(rc, 0, "{}", String::from_utf8_lossy(text));
    out
}

/// The `if` lowering switch (`PVR_BACKEND_OPT_IF_LOWERING`) is read
/// when a source is compiled and keys the record: the same text
/// compiled after the switch changed is a second record with its own
/// program (here six control groups longer: gl_test 195's two forms on
/// one context), compiled again it is a cache hit, and a blend variant
/// of each keeps its base's lowering whatever the switch says when the
/// draw asks for it.
#[test]
#[cfg(feature = "gpu-powervr")]
fn the_if_lowering_switch_keys_the_record_and_its_variants_keep_it() {
    use crate::shaderc::{set_if_lowering, IfLowering};
    let _serial = test_lock();
    struct Put;
    impl Drop for Put {
        fn drop(&mut self) {
            set_if_lowering(IfLowering::Default.as_u32());
        }
    }
    let _put = Put;
    let src = "precision mediump float; uniform vec4 u; void main() { vec4 c; \
                   if (u.x > 0.0) { c = u * 2.0; } else { c = u + 1.0; } gl_FragColor = c; } // if lowering";
    let words = |sh: &ShcShader| -> Vec<u32> {
        // SAFETY: a record's code, `usc_dw` dwords.
        unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec()
    };
    set_if_lowering(IfLowering::Default.as_u32());
    let pred = compile_out(SHC_STAGE_FRAGMENT, src);
    set_if_lowering(IfLowering::Branch.as_u32());
    let branch = compile_out(SHC_STAGE_FRAGMENT, src);
    assert_ne!(pred.priv_, branch.priv_, "two records");
    assert_eq!(base_of(&branch).unwrap().if_lowering, IfLowering::Branch);
    assert!(branch.usc_dw > pred.usc_dw, "the branched program is longer");
    let again = compile_out(SHC_STAGE_FRAGMENT, src);
    assert_eq!(again.priv_, branch.priv_, "the same switch, the same record");
    set_if_lowering(IfLowering::Predicate.as_u32());
    let forced = compile_out(SHC_STAGE_FRAGMENT, src);
    assert_eq!(words(&forced), words(&pred), "forced predication is today's default");
    /* the variants, asked for with the switch on the other form */
    let key = crate::shaderc::shc_blend_key(
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BF_INV_SRC_ALPHA,
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BF_INV_SRC_ALPHA,
        crate::shaderc::SHC_BLEND_ADD,
        crate::shaderc::SHC_BLEND_ADD,
    );
    let variant = |sh: &ShcShader| {
        let mut out = ShcShader::ZERO;
        // SAFETY: a shader this back end compiled, a real output, no log.
        assert_eq!(unsafe { online_blend_variant(sh, key, &mut out, core::ptr::null_mut(), 0) }, 0);
        out
    };
    let bv = variant(&branch);
    set_if_lowering(IfLowering::Branch.as_u32());
    let pv = variant(&pred);
    assert_eq!(base_of(&bv).unwrap().if_lowering, IfLowering::Branch, "the branched base's variant branches");
    assert_eq!(base_of(&pv).unwrap().if_lowering, IfLowering::Default, "the default base's variant does not");
    assert_eq!(bv.usc_dw - pv.usc_dw, branch.usc_dw - pred.usc_dw, "the same six groups in the variants");
    for sh in [&bv, &pv, &forced, &again, &branch, &pred] {
        release(sh);
    }
}

/// THE product defect this pins: a process that compiles and frees for
/// ever runs in a bounded region. Before the free path every compile in
/// the process was refused with `Abi(OutOfMemory { left: 0 })` after
/// about 200 -- 10,000 is fifty times that, and the region in use after
/// each release is exactly what it was before the compile.
///
/// Checked: taking `store::free_keep` out of `release` fails this at
/// compile 0's equality.
#[test]
fn ten_thousand_compiles_each_released_keep_the_region_flat() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    for i in 0..10_000u32 {
        let sh = compile_out(SHC_STAGE_VERTEX, &distinct_vs(i));
        assert_eq!(holders(&sh), Some(1), "compile {i}: the caller is the one holder");
        assert!(store::keep_in_use() > before, "compile {i} kept its code");
        release(&sh);
        assert_eq!(store::keep_in_use(), before, "compile {i}: the region is back where it started");
    }
    assert_eq!(stats().0, 0, "nothing freed is left in the cache");
}

/// A uniform block's table rides in the shader's record: the accessor
/// finds it, each member's row is a row of the shader's own uniform
/// table, and releasing the shader gives the region back exactly -- the
/// table was allocated in the record's own keep transaction.
///
/// Revert check: publish `ShcBlocks::EMPTY` instead of the kept table
/// and the accessor finds no block.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_shaders_block_table_is_kept_with_it_and_freed_with_it() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let src = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                   layout(std140) uniform Light { vec4 colour; mat3 m; float f[2]; } light;\n\
                   void main() { o = light.colour + vec4(light.m[1], light.f[1]); }";
    let sh = compile_out(SHC_STAGE_FRAGMENT, src);
    let t = crate::shaderc::uniform_blocks(&sh);
    assert_eq!(t.blocks.len(), 1);
    assert_eq!((t.blocks[0].name, t.blocks[0].data_size), ("Light", 16 + 48 + 32));
    let names: std::vec::Vec<(&str, u32)> = t.members_of(&t.blocks[0]).iter().map(|m| (m.name, m.offset)).collect();
    assert_eq!(names, [("Light.colour", 0), ("Light.m", 16), ("Light.f", 64)]);
    for m in t.members {
        let row = sh.uniform_table()[usize::from(m.row)];
        let want = m.name.replacen("Light", "light", 1);
        assert_eq!(crate::util::name_bytes(&row.name), want.as_bytes(), "{} fills its own row", m.name);
    }
    release(&sh);
    assert_eq!(store::keep_in_use(), before, "the table went with the record");
}

/// `blocks_of` reads the record's own table (the draw path asks once per
/// uniform row and varying, so it builds no [`Base`]: issue #29257), and
/// none once the record is freed.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn blocks_of_is_the_records_table_without_its_base() {
    let _serial = test_lock();
    cache_clear();
    let src = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
               layout(std140) uniform Light { vec4 colour; } light;\n\
               void main() { o = light.colour; }";
    let sh = compile_out(SHC_STAGE_FRAGMENT, src);
    let got = blocks_of(&sh);
    assert_eq!((got.blocks.len(), got.blocks[0].name, got.members.len()), (1, "Light", 1));
    assert!(store::in_keep(got.blocks.as_ptr() as *const u8), "the record's table in the keep region");
    assert!(store::in_keep(got.members.as_ptr() as *const u8));
    release(&sh);
    assert!(blocks_of(&sh).blocks.is_empty(), "a freed record has no blocks");
    cache_clear();
}

/// The whole name the record keeps beside uniform table row `k`, when the
/// row's field cannot hold it (`ShcNames::uniforms`).
#[cfg(not(feature = "report-es2"))] // its tests compile GLSL ES 3.00
fn pooled(sh: &ShcShader, k: usize) -> Option<&'static str> {
    crate::shaderc::ShcNames::find(crate::shaderc::long_names(sh).uniforms, k).map(|n| n.name)
}

/// A shader of ordinary names has no name pool: nothing was cut, so
/// nothing is kept twice, and the record's keep footprint is the one it
/// had before the pool existed.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_shader_of_short_names_has_an_empty_name_pool() {
    let _serial = test_lock();
    cache_clear();
    let src = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                   layout(std140) uniform Light { vec4 colour; } light;\nuniform vec4 tint;\n\
                   void main() { o = light.colour * tint; }";
    let sh = compile_out(SHC_STAGE_FRAGMENT, src);
    assert!(crate::shaderc::long_names(&sh).uniforms.is_empty(), "no row was cut");
    for k in 0..sh.uniform_table().len() {
        assert_eq!(pooled(&sh, k), None);
        assert_eq!(crate::shaderc::uniform_row_name(&sh, k), crate::util::name_bytes(&sh.uniform_table()[k].name));
    }
    release(&sh);
}

/// dEQP-GLES3 `uniform_block.long_instance_name_fragment`: a block
/// instance name of 1,024 characters, so the member's row is named
/// `<1,024 a's>.uniformMember`, which the 64-byte field cuts at 63 a's.
/// The record's name pool keeps the whole name, the block table still
/// finds the member's row through it, the link accepts the stage (a
/// block member fills the row; the GL core never reads its field), and
/// the pool goes back with the record.
///
/// Revert check: resolve the member's row by the field alone again and
/// `row` is `SHC_BLOCK_NO_ROW`.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_block_member_row_the_field_cut_keeps_its_whole_name_and_links() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let instance = "a".repeat(1024);
    let src = std::format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o_color;\n\
             uniform UniformBlock {{ vec4 uniformMember; }} {instance};\n\
             void main() {{ o_color = {instance}.uniformMember; }}"
    );
    let sh = compile_out(SHC_STAGE_FRAGMENT, &src);
    let t = crate::shaderc::uniform_blocks(&sh);
    assert_eq!(t.blocks.len(), 1);
    assert_eq!((t.blocks[0].name, t.blocks[0].data_size), ("UniformBlock", 16));
    assert_eq!(t.members.len(), 1);
    let m = t.members[0];
    assert_eq!(m.name, "UniformBlock.uniformMember", "the GL name is the block's, and short");
    assert_ne!(m.row, crate::shaderc::SHC_BLOCK_NO_ROW, "the member found its row by the whole name");
    let k = usize::from(m.row);
    let row = sh.uniform_table()[k];
    assert_eq!(crate::util::name_bytes(&row.name), "a".repeat(63).as_bytes(), "the field holds 63 of them");
    let whole = std::format!("{instance}.uniformMember");
    assert_eq!(pooled(&sh, k), Some(whole.as_str()), "the pool holds the whole name");
    assert_eq!(crate::shaderc::uniform_row_name(&sh, k), whole.as_bytes());
    assert_eq!(crate::shaderc::long_names(&sh).uniforms.len(), 1, "and only that row");
    let vs = "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }";
    let (rc, text, prog) = link(vs, sh);
    assert_eq!(rc, 0, "the link accepts the cut row of a block member: {text}");
    release(&prog);
    assert_eq!(store::keep_in_use(), before, "the pool went with the record");
}

/// Two members of one long-named block: `<1,020 a's>.x` and
/// `<1,020 a's>.y` are the same 63 bytes in the field, and the pool
/// tells them apart by the rows' layout (two dword offsets), so each
/// member resolves to its own row and each whole name is its own.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn two_cut_rows_of_one_prefix_each_find_their_own_row() {
    let _serial = test_lock();
    cache_clear();
    let instance = "a".repeat(1020);
    let src = std::format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
             uniform B {{ vec4 x; vec4 y; }} {instance};\n\
             void main() {{ o = {instance}.x + {instance}.y; }}"
    );
    let sh = compile_out(SHC_STAGE_FRAGMENT, &src);
    let t = crate::shaderc::uniform_blocks(&sh);
    let ms: std::vec::Vec<(&str, u16, u32)> = t.members.iter().map(|m| (m.name, m.row, m.offset)).collect();
    assert_eq!(ms.len(), 2);
    assert_eq!((ms[0].0, ms[0].2), ("B.x", 0));
    assert_eq!((ms[1].0, ms[1].2), ("B.y", 16));
    assert!(ms[0].1 != crate::shaderc::SHC_BLOCK_NO_ROW && ms[1].1 != crate::shaderc::SHC_BLOCK_NO_ROW);
    assert_ne!(ms[0].1, ms[1].1, "two rows");
    let table = sh.uniform_table();
    assert_eq!(
        crate::util::name_bytes(&table[usize::from(ms[0].1)].name),
        crate::util::name_bytes(&table[usize::from(ms[1].1)].name),
        "which the field cannot tell apart"
    );
    assert_eq!(pooled(&sh, usize::from(ms[0].1)), Some(std::format!("{instance}.x").as_str()));
    assert_eq!(pooled(&sh, usize::from(ms[1].1)), Some(std::format!("{instance}.y").as_str()));
    release(&sh);
}

/// A default-block uniform whose name fills the field links: the pool
/// holds its whole name, and the GL core reads `glGetActiveUniform`'s
/// and `glGetUniformLocation`'s names from the pool
/// (`shaderc::uniform_row_name`), not from the field.
///
/// Revert check: keep no whole name for a row whose field it fills
/// (`keep_uniform_names`) and `pooled` is None.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_cut_default_block_uniform_keeps_its_whole_name_and_links() {
    let _serial = test_lock();
    cache_clear();
    let name = "u".repeat(63);
    let src = std::format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
             uniform vec4 {name};\nvoid main() {{ o = {name}; }}"
    );
    let sh = compile_out(SHC_STAGE_FRAGMENT, &src);
    let k = sh
        .uniform_table()
        .iter()
        .position(|u| crate::util::name_bytes(&u.name) == name.as_bytes())
        .expect("the row, whole at 63 of 64");
    assert_eq!(pooled(&sh, k), Some(name.as_str()), "the pool says it is whole");
    assert!(crate::shaderc::uniform_blocks(&sh).members.is_empty(), "no block member fills it");
    let vs = "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }";
    let (rc, text, fs) = link(vs, sh);
    assert_eq!(rc, 0, "the link accepts the cut default-block row: {text}");
    /* the linked stage (on the V3D, the program record) keeps the name */
    let k = fs
        .uniform_table()
        .iter()
        .position(|u| crate::util::name_bytes(&u.name) == name.as_bytes())
        .expect("the linked row");
    assert_eq!(crate::shaderc::uniform_row_name(&fs, k), name.as_bytes());
    release(&fs);
}

/// On the V3D the link replaces the program's fragment shader with the
/// program record, and the GL core reads a program's uniform blocks
/// from its two shaders, so the program record carries the fragment
/// stage's block table, rows resolved against its own uniform table,
/// and gives it back with the record.
///
/// Revert check: publish `ShcBlocks::EMPTY` in `link_program` and the
/// accessor finds no block on the linked shader.
#[cfg(feature = "gpu-v3d")]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn a_v3d_program_carries_the_fragment_block_table() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let vs = "#version 300 es\nlayout(location = 0) in vec4 p;\nvoid main() { gl_Position = p; }";
    let fs_src = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\n\
                      layout(std140) uniform Light { vec4 colour; float f; } light;\n\
                      void main() { o = light.colour * light.f; }";
    let fs = compile_out(SHC_STAGE_FRAGMENT, fs_src);
    let (rc, text, prog) = link(vs, fs);
    assert_eq!(rc, 0, "link: {text}");
    assert_ne!(prog.usc_dw, 0, "the link built the program");
    let t = crate::shaderc::uniform_blocks(&prog);
    assert_eq!(t.blocks.len(), 1, "the program has the fragment stage's block");
    assert_eq!((t.blocks[0].name, t.blocks[0].data_size), ("Light", 32));
    let names: std::vec::Vec<(&str, u32)> = t.members_of(&t.blocks[0]).iter().map(|m| (m.name, m.offset)).collect();
    assert_eq!(names, [("Light.colour", 0), ("Light.f", 16)]);
    for m in t.members {
        let row = prog.uniform_table()[usize::from(m.row)];
        let want = m.name.replacen("Light", "light", 1);
        assert_eq!(crate::util::name_bytes(&row.name), want.as_bytes(), "{} fills its own row", m.name);
    }
    release(&prog);
    assert_eq!(store::keep_in_use(), before, "the table went with the program record");
}

/// `LodKey::ret32` on the V3D (a depth texture: R32F, whose TMU return is
/// 32 bits a channel). A linked program record is sensitive at every
/// fragment binding a look-up reads; its variant for a key is the fragment
/// stage compiled with the key, which the link builds into a program of
/// its own whose look-up asks for the 32-bit output (P1 bit 0) and four
/// words (P0 0xf for a vec4). The base program keeps 0x3 / 0x4. A key with
/// any other bit is refused on the V3D, and a vertex shader with no look-up
/// is sensitive to nothing. Revert checks: without the key in link_program's compile the
/// variant's P1 is 0x4; without it in the cache key the variant is the
/// base program's record.
#[cfg(feature = "gpu-v3d")]
#[test]
fn a_v3d_program_has_a_ret32_variant() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let vs = "attribute vec4 p;\nvarying vec2 v;\nvoid main() { v = p.xy; gl_Position = p; }";
    let fs_src = "precision mediump float;\nvarying vec2 v;\nuniform sampler2D s;\n\
                      void main() { gl_FragColor = texture2D(s, v); }";
    let cfg = |sh: &ShcShader| -> Vec<(u32, u32)> {
        sh.v3d
            .fs
            .uniform_stream()
            .iter()
            .filter(|u| u.contents == 40 || u.contents == 41)
            .map(|u| (u.contents, u.data))
            .collect()
    };
    let (rc, text, prog) = link(vs, compile_out(SHC_STAGE_FRAGMENT, fs_src));
    assert_eq!(rc, 0, "link: {text}");
    assert_eq!(cfg(&prog), [(40, 0x3), (41, 0x4)], "the base program: f16 words, 16-bit output");
    // SAFETY: a linked program record.
    let sense = LodKey::from_bits(unsafe { online_lod_sensitivity(&prog) });
    assert_eq!(sense, LodKey { ret32: 1, ..LodKey::NONE }, "binding 0, the one look-up");
    let vsh = compile_out(SHC_STAGE_VERTEX, vs);
    // SAFETY: a vertex shader record.
    assert_eq!(
        unsafe { online_lod_sensitivity(&vsh) },
        0,
        "a vertex shader with no look-up is sensitive to nothing on the V3D"
    );
    release(&vsh);
    let key = LodKey { ret32: 1, ..LodKey::NONE };
    let mut var = ShcShader::ZERO;
    let (built, refused) = v3d_sampler_variants();
    // SAFETY: the program record and a real output.
    assert_eq!(
        unsafe { online_sampler_variant(&prog, key.bits(), key.compare_func, &mut var, core::ptr::null_mut(), 0) },
        0
    );
    assert_eq!(v3d_sampler_variants(), (built + 1, refused), "the variant is counted built");
    let (rc, text, keyed) = link(vs, var);
    assert_eq!(rc, 0, "link of the variant: {text}");
    assert_eq!(cfg(&keyed), [(40, 0xf), (41, 0x5)], "the variant: a word per channel, Output Type 32-bit");
    assert_ne!(keyed.priv_, prog.priv_, "a program record of its own");
    let mut bad = ShcShader::ZERO;
    /* `mip_free` has no bits of its own in a V3D build: they are
     * `fixed_depth`'s (LodKey::bits), a key the V3D takes */
    for other in [LodKey { mag_switch: 1, ..key }, LodKey { sample_kill: true, ..key }] {
        // SAFETY: as above.
        assert_eq!(
            unsafe {
                online_sampler_variant(&prog, other.bits(), other.compare_func, &mut bad, core::ptr::null_mut(), 0)
            },
            -EINVAL,
            "{other:?}"
        );
    }
    assert_eq!(v3d_sampler_variants(), (built + 1, refused + 2), "each refused key is counted refused");
    release(&keyed);
    release(&prog);
    assert_eq!(store::keep_in_use(), before, "the records went with their holders");
}

/// `LodKey::ret32` of the VERTEX stage on the V3D (docs/notes/v3d-vs-ret32.md):
/// a vertex record is sensitive at every binding below 16 its look-ups
/// read, and its variant for a key, linked with the base fragment stage
/// (the fragment "variant" of key 0, the program record itself), builds
/// a program of its own whose vertex AND coordinate shaders ask for the
/// 32-bit output (P1 bit 0) and a word per channel (P0 0xf); the base
/// program keeps 0x3 / 0x4 in both. A key bit at a binding the vertex
/// shader does not read changes no word. Revert checks: without the
/// vertex key in compile_program_keyed both streams keep 0x4; with
/// `fragment &&` back in v3d_sensitivity the vertex record is NONE.
#[cfg(feature = "gpu-v3d")]
#[test]
fn a_v3d_vertex_record_has_a_ret32_variant() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let vs = "attribute vec4 p;\nuniform sampler2D t;\nvarying vec4 v;\n\
                  void main() { v = texture2DLod(t, p.xy, 0.0); gl_Position = p + v; }";
    let fs_src = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }";
    let cfg = |s: &[crate::shaderc::ShcV3dUniform]| -> Vec<(u32, u32)> {
        s.iter().filter(|u| u.contents == 40 || u.contents == 41).map(|u| (u.contents, u.data)).collect()
    };
    let (rc, text, prog) = link(vs, compile_out(SHC_STAGE_FRAGMENT, fs_src));
    assert_eq!(rc, 0, "link: {text}");
    assert_eq!(cfg(prog.v3d.vs.uniform_stream()), [(40, 0x3), (41, 0x4)], "the base vertex shader");
    assert_eq!(cfg(prog.v3d.cs.uniform_stream()), [(40, 0x3), (41, 0x4)], "the base coordinate shader");
    let vsh = compile_out(SHC_STAGE_VERTEX, vs);
    // SAFETY: a vertex shader record.
    let sense = LodKey::from_bits(unsafe { online_lod_sensitivity(&vsh) });
    assert_eq!(sense, LodKey { ret32: 1, ..LodKey::NONE }, "binding 0, the vertex look-up");
    for (vkey, want) in [(1u32, [(40, 0xf), (41, 0x5)]), (4, [(40, 0x3), (41, 0x4)])] {
        let mut vvar = ShcShader::ZERO;
        let key = LodKey { ret32: vkey, ..LodKey::NONE };
        // SAFETY: a vertex record and a real output.
        assert_eq!(
            unsafe { online_sampler_variant(&vsh, key.bits(), key.compare_func, &mut vvar, core::ptr::null_mut(), 0) },
            0
        );
        let mut base = ShcShader::ZERO;
        // SAFETY: the program record and a real output.
        assert_eq!(unsafe { online_sampler_variant(&prog, 0, 0, &mut base, core::ptr::null_mut(), 0) }, 0);
        let mut log = [0 as c_char; 512];
        // SAFETY: two distinct valid shaders and a log of the announced size.
        let rc = unsafe { online_link(&vvar, &mut base, log.as_mut_ptr(), log.len()) };
        // SAFETY: the writer NUL-terminated the log.
        let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
        assert_eq!(rc, 0, "{key:?}: {text}");
        assert_eq!(cfg(base.v3d.vs.uniform_stream()), want, "{key:?}: the vertex shader");
        assert_eq!(cfg(base.v3d.cs.uniform_stream()), want, "{key:?}: the coordinate shader");
        release(&base);
        release(&vvar);
    }
    release(&vsh);
    release(&prog);
    assert_eq!(store::keep_in_use(), before, "the records went with their holders");
}

/// `LodKey::cube_noseam` on the V3D (docs/v3d-noseamless-cube.md): in a
/// build that reports ES 2.0 a cube binding is a sensitivity of both stages
/// (the vertex stage's explicit-level cube look-up also of `mag_switch`),
/// a 2D sampler of neither; in any other build nothing is, so the GL core
/// never keys one and the program stays the hardware's seamless cube.
/// The variant of either stage links into a program of its own: its
/// look-up retires by TMUS / TMUSLOD with the face in TMUI instead of
/// TMUSCM, and the program is cached under the vertex key too.
#[cfg(feature = "gpu-v3d")]
#[test]
fn a_v3d_cube_program_has_a_non_seamless_variant() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let vs = "attribute vec4 p;\nuniform samplerCube c;\nuniform float l;\nvarying vec4 v;\n\
                  void main() { v = textureCubeLod(c, p.xyz, l); gl_Position = p; }";
    let fs_src = "precision mediump float;\nvarying vec4 v;\nuniform samplerCube s;\n\
                      void main() { gl_FragColor = v + textureCube(s, v.xyz); }";
    let vs2d = "attribute vec4 p;\nuniform sampler2D c;\nuniform float l;\nvarying vec4 v;\n\
                    void main() { v = texture2DLod(c, p.xy, l); gl_Position = p; }";
    let es2 = crate::REPORT_ES2;
    let sense = |src: &str, stage| {
        let sh = compile_out(stage, src);
        // SAFETY: a compiled record.
        let k = LodKey::from_bits(unsafe { online_lod_sensitivity(&sh) });
        release(&sh);
        k
    };
    assert_eq!(
        sense(vs, SHC_STAGE_VERTEX),
        LodKey { ret32: 1, cube_noseam: u32::from(es2), mag_switch: u32::from(es2), ..LodKey::NONE },
        "the vertex stage, binding 0"
    );
    assert_eq!(
        sense(vs2d, SHC_STAGE_VERTEX),
        LodKey { ret32: 1, ..LodKey::NONE },
        "a 2D vertex sampler is keyed by its format only, never for the cube rule"
    );
    let (rc, text, prog) = link(vs, compile_out(SHC_STAGE_FRAGMENT, fs_src));
    assert_eq!(rc, 0, "link: {text}");
    // SAFETY: a linked program record.
    let fsense = LodKey::from_bits(unsafe { online_lod_sensitivity(&prog) });
    assert_eq!(fsense, LodKey { ret32: 1, cube_noseam: u32::from(es2), ..LodKey::NONE });
    let uses = |sh: &ShcShader, w: &str| {
        /* the program's code: fragment, vertex and coordinate programs */
        sh.usc_words()
            .chunks(2)
            .filter_map(|w| crate::shaderc::online::v3d::decode::decode(w[0] as u64 | (w[1] as u64) << 32).ok())
            .any(|i| {
                let mut s = String::new();
                crate::shaderc::online::v3d::listing::write_instr(&mut s, &i).unwrap();
                s.contains(w)
            })
    };
    assert!(uses(&prog, "tmuscm") && !uses(&prog, "tmui"), "the base program: the hardware's cube look-up");
    let key = LodKey { cube_noseam: 1, ..LodKey::NONE };
    /* the fragment key */
    let mut fvar = ShcShader::ZERO;
    // SAFETY: the program record and a real output.
    assert_eq!(
        unsafe { online_sampler_variant(&prog, key.bits(), key.compare_func, &mut fvar, core::ptr::null_mut(), 0) },
        0
    );
    let vsh = compile_out(SHC_STAGE_VERTEX, vs);
    let mut vvar = ShcShader::ZERO;
    // SAFETY: a vertex record and a real output.
    let vkey = LodKey { cube_noseam: 1, mag_switch: 1, ..LodKey::NONE };
    assert_eq!(
        unsafe { online_sampler_variant(&vsh, vkey.bits(), vkey.compare_func, &mut vvar, core::ptr::null_mut(), 0) },
        0
    );
    let mut linked = fvar;
    let mut log = [0 as c_char; 512];
    // SAFETY: two distinct valid shaders and a log of the announced size.
    let rc = unsafe { online_link(&vvar, &mut linked, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "link of the variants");
    assert_ne!(linked.priv_, prog.priv_, "a program record of its own");
    assert!(uses(&linked, "tmui"), "the keyed program looks the face up as a layer");
    for sh in [&linked, &vvar, &vsh, &prog] {
        release(sh);
    }
    assert_eq!(store::keep_in_use(), before, "the records went with their holders");
}

/// The draw of the 18 `texture.vertex.cube` cases keys the VERTEX stage
/// only: the GL core (`lod_variant_for`, key [k, 0]) asks for the vertex
/// variant and for the fragment "variant" of key 0, which is the base
/// program record itself (retained), and links the two. That relinks a
/// program record with a keyed vertex record. The result is a program of
/// its own, whose look-up is the TMUI one; the base program is untouched
/// and the records balance. The mag_switch bit rides along as it does for
/// `textureCubeLod` (the remap is IR to IR).
#[cfg(feature = "gpu-v3d")]
#[test]
fn a_vertex_key_alone_relinks_the_base_program() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let vs = "attribute vec4 p;\nuniform samplerCube c;\nuniform float l;\nvarying vec4 v;\n\
                  void main() { v = textureCubeLod(c, p.xyz, l); gl_Position = p; }";
    let fs_src = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }";
    let uses = |sh: &ShcShader, w: &str| {
        sh.usc_words()
            .chunks(2)
            .filter_map(|c| crate::shaderc::online::v3d::decode::decode(c[0] as u64 | (c[1] as u64) << 32).ok())
            .any(|i| {
                let mut s = String::new();
                crate::shaderc::online::v3d::listing::write_instr(&mut s, &i).unwrap();
                s.contains(w)
            })
    };
    let (rc, text, prog) = link(vs, compile_out(SHC_STAGE_FRAGMENT, fs_src));
    assert_eq!(rc, 0, "link: {text}");
    assert!(uses(&prog, "tmuscm") && !uses(&prog, "tmui"));
    let vsh = compile_out(SHC_STAGE_VERTEX, vs);
    for vkey in [LodKey { cube_noseam: 1, ..LodKey::NONE }, LodKey { cube_noseam: 1, mag_switch: 1, ..LodKey::NONE }] {
        let mut vvar = ShcShader::ZERO;
        // SAFETY: a vertex record and a real output.
        assert_eq!(
            unsafe {
                online_sampler_variant(&vsh, vkey.bits(), vkey.compare_func, &mut vvar, core::ptr::null_mut(), 0)
            },
            0
        );
        /* the fragment key 0: the base program record, retained */
        let mut base = ShcShader::ZERO;
        // SAFETY: the program record and a real output.
        assert_eq!(unsafe { online_sampler_variant(&prog, 0, 0, &mut base, core::ptr::null_mut(), 0) }, 0);
        let mut log = [0 as c_char; 512];
        // SAFETY: two distinct valid shaders and a log of the announced size.
        let rc = unsafe { online_link(&vvar, &mut base, log.as_mut_ptr(), log.len()) };
        // SAFETY: the writer NUL-terminated the log.
        let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
        assert_eq!(rc, 0, "{vkey:?}: {text}");
        assert_ne!(base.priv_, prog.priv_, "{vkey:?}: a program record of its own");
        assert!(uses(&base, "tmui") && !uses(&base, "tmuscm"), "{vkey:?}: the face goes to TMUI");
        assert!(uses(&prog, "tmuscm") && !uses(&prog, "tmui"), "the base program is untouched");
        release(&base);
        release(&vvar);
    }
    release(&vsh);
    release(&prog);
    assert_eq!(store::keep_in_use(), before, "the records went with their holders");
}

/// A shader of the offline table has no record here, and the accessor
/// answers empty for it rather than failing. (A build without the
/// table, the V3D's, has no such shader to ask about.)
#[cfg(not(feature = "no-shader-table"))]
#[test]
fn a_table_shader_has_no_blocks() {
    let row = &crate::shaderc::mesa_reference::SHC_BLOB_TABLE[0];
    let mut sh = row.shader;
    sh.priv_ = row as *const _ as *const core::ffi::c_void;
    let t = crate::shaderc::uniform_blocks(&sh);
    assert!(t.blocks.is_empty() && t.members.is_empty());
    assert!(crate::shaderc::uniform_blocks(&ShcShader::ZERO).blocks.is_empty());
}

/// The holders are counted, not guessed: a cache hit and a blend variant
/// of key 0 are copies like any other, and the shader outlives every
/// release but the last.
#[test]
fn every_copy_is_a_holder_and_only_the_last_release_frees() {
    let _serial = test_lock();
    cache_clear();
    let before = store::keep_in_use();
    let text = distinct_vs(1_000_000);
    let a = compile_out(SHC_STAGE_VERTEX, &text);
    let b = compile_out(SHC_STAGE_VERTEX, &text);
    assert_eq!(a.priv_, b.priv_, "the second compile is the cache's answer");
    assert_eq!(holders(&a), Some(2));
    let mut c = ShcShader::ZERO;
    // SAFETY: two valid distinct shaders.
    assert_eq!(unsafe { online_blend_variant(&a, 0, &mut c, core::ptr::null_mut(), 0) }, 0);
    assert_eq!(holders(&a), Some(3), "key 0 hands out a copy, and counts it");
    retain(&a);
    assert_eq!(holders(&a), Some(4));
    for (n, left) in [(&a, 3), (&b, 2), (&c, 1)] {
        release(n);
        assert_eq!(holders(&a), Some(left));
        /* The record is live, so what the shader points into is too: its
         * code, or on the V3D -- where a stage has no code, the linked
         * program has it -- its attribute rows' names. */
        #[cfg(not(feature = "gpu-v3d"))]
        // SAFETY: the record is live, so its code is too.
        assert!(!a.usc.is_null() && unsafe { *a.usc } == unsafe { *b.usc });
        #[cfg(feature = "gpu-v3d")]
        assert!(a.usc_dw == 0 && a.num_attribs > 0 && a.attribs[0].name == b.attribs[0].name);
    }
    release(&a);
    assert_eq!(holders(&a), None, "the last holder freed it");
    assert_eq!(store::keep_in_use(), before);
    /* A shader no back end here made, and a zeroed one, are nothing to
     * release -- the GL core calls this on every shader it holds. */
    release(&ShcShader::ZERO);
    let mut foreign = ShcShader::ZERO;
    foreign.priv_ = &before as *const usize as *const c_void;
    release(&foreign);
    retain(&foreign);
    assert_eq!(store::keep_in_use(), before);
}

/* ---- section 4.3.5 and the uniform rules at link ---- */

/// A fragment shader record as a code generator would have made it for
/// `src`: its source, and one input per name in `inputs` -- on the GC7000
/// in `viv.in_` (the `by_register` pairing), on the PowerVR in
/// `varyings` (`by_name`). Hand-made, because the PowerVR code generator
/// does not build a fragment shader that reads a varying yet, and the
/// link rules must be pinned on both arms regardless.
fn fs_record(src: &str, inputs: &[&str]) -> ShcShader {
    let txn = store::begin_keep().expect("no compile is open");
    let mut sh = ShcShader::ZERO;
    for (i, n) in inputs.iter().enumerate() {
        #[cfg(feature = "gpu-vivante")]
        {
            crate::util::set_name(&mut sh.viv.in_[i].name, n.as_bytes());
            sh.viv.in_[i].components = 4;
            sh.viv.num_in = inputs.len() as u8;
        }
        #[cfg(not(feature = "gpu-vivante"))]
        {
            crate::util::set_name(&mut sh.varyings[i].name, n.as_bytes());
            sh.varyings[i].components = 4;
            sh.num_varyings = inputs.len() as u8;
        }
    }
    publish(txn, sha256(src.as_bytes()), SHC_STAGE_FRAGMENT, 0, src.as_bytes(), None, sh, Kept::EMPTY)
        .expect("room")
        .shader
}

/// `online_link` on a compiled vertex shader and a fragment record; the
/// code, the log, and the fragment shader the program would now hold.
fn link(vs_src: &str, fs: ShcShader) -> (i32, String, ShcShader) {
    let vs = compile_out(SHC_STAGE_VERTEX, vs_src);
    let mut fs = fs;
    let mut log = [0 as c_char; 512];
    // SAFETY: two distinct valid shaders and a log of the announced size.
    let rc = unsafe { online_link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    // SAFETY: the writer NUL-terminated the log.
    let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
    release(&vs);
    (rc, text, fs)
}

fn fs_inputs(sh: &ShcShader) -> usize {
    #[cfg(feature = "gpu-vivante")]
    return sh.viv.num_in as usize;
    #[cfg(not(feature = "gpu-vivante"))]
    return sh.num_varyings as usize;
}

const FS_READS_V: &str =
    "precision mediump float; varying vec4 v; void main(){ gl_FragColor = v + vec4(0.25, 0.5, 0.75, 1.0); }";

/// GLSL ES 1.00 section 4.3.5: a varying the vertex shader DECLARES and
/// never writes is legal. The program's fragment shader becomes the same
/// source recompiled with `v` read as 0 -- no input left for either
/// back end to wire -- and the caller's reference moves to it. dEQP
/// `linkage.varying_4` was refused as "not written" until 2026-09-23.
///
/// Checked: with `link_online` returning 0 before the substitution the
/// table rules refuse this ("is not written by the vertex shader").
#[test]
fn a_varying_declared_and_never_written_reads_as_zero() {
    let _serial = test_lock();
    let before = store::keep_in_use();
    let fs = fs_record(FS_READS_V, &["v"]);
    let old = fs.priv_;
    let (rc, log, linked) = link("attribute vec4 p; varying vec4 v; void main(){ gl_Position = p; }", fs);
    assert_eq!(rc, 0, "{log}");
    assert_ne!(linked.priv_, old, "the program holds the substituted shader");
    assert_eq!(fs_inputs(&linked), 0, "and it reads no varying");
    assert_eq!(holders(&linked), Some(1));
    let mut gone = ShcShader::ZERO;
    gone.priv_ = old;
    assert_eq!(holders(&gone), None, "the unsubstituted one was the caller's to give back");
    release(&linked);
    assert_eq!(store::keep_in_use(), before);
}

/* ---- a constant W: the fragment shader keeps the TPU's level ---- */

/// `ir::Module::constant_position_w` is strict: a constant written on
/// every path, through the locals a `vec4(...)` lowers to; anything
/// that may vary is `None`.
#[test]
fn constant_w_is_a_literal_written_on_every_path() {
    let cases: &[(&str, Option<f32>)] = &[
            ("attribute vec2 p; void main(){ gl_Position = vec4(p, 0.0, 1.0); }", Some(1.0)),
            ("attribute vec2 p; void main(){ gl_Position = vec4(p * 2.0 - 1.0, 0.5, 2.0); }", Some(2.0)),
            ("attribute vec4 p; void main(){ gl_Position = p; gl_Position.w = 1.0; }", Some(1.0)),
            ("attribute vec2 p; void main(){ vec4 q = vec4(p, 0.0, 1.0); gl_Position = q; }", Some(1.0)),
            ("attribute vec4 p; void main(){ gl_Position = p; }", None),
            ("attribute vec4 p; uniform mat4 m; void main(){ gl_Position = m * p; }", None),
            ("attribute vec2 p; uniform float w; void main(){ gl_Position = vec4(p, 0.0, w); }", None),
            (
                "attribute vec2 p; uniform float s; void main(){ gl_Position = vec4(p, 0.0, 1.0); \
                 if (s > 2.0) gl_Position.w = 2.0; }",
                None,
            ),
            (
                "attribute vec2 p; uniform float s; void main(){ vec4 q = vec4(p, 0.0, 1.0); \
                 if (s > 2.0) q.w = 2.0; gl_Position = q; }",
                None,
            ),
            (
                "attribute vec2 p; uniform float s; void main(){ if (s > 2.0) { gl_Position = vec4(p, 0.0, 1.0); return; } \
                 gl_Position = vec4(p, 0.0, 1.0); }",
                None,
            ),
        ];
    for (src, want) in cases {
        let got = store::with_scratch(|a| {
            let text = a.alloc_str(src).unwrap();
            let l = super::super::lower::compile_to_ir(a, super::super::sema::Stage::Vertex, text).expect("lowers");
            l.module.constant_position_w()
        })
        .unwrap();
        assert_eq!(got.map(f32::from_bits), *want, "{src}");
    }
}

#[cfg(feature = "gpu-powervr")]
const FS_SAMPLES_UV: &str =
    "precision mediump float; uniform sampler2D s; varying vec2 uv; void main(){ gl_FragColor = texture2D(s, uv); }";

#[cfg(feature = "gpu-powervr")]
fn code_of(sh: &ShcShader) -> Vec<u32> {
    // SAFETY: a compiled shader's code, `usc_dw` dwords in keep.
    unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec()
}

/// A program whose vertex shader writes a constant W links to the
/// fragment program `pvr_proj_lod = 0` compiles, dword for dword, and its
/// blend variants likewise; a vertex shader whose W varies keeps the
/// gradients (`shaderc::pvr_proj_lod`, `link_online`).
#[cfg(feature = "gpu-powervr")]
#[test]
fn a_constant_w_program_samples_as_the_switch_off_does() {
    let _serial = test_lock();
    let key = crate::shaderc::SHC_BLEND_KEY_REPLACE | crate::shaderc::shc_blend_key_mask_off(8);
    let variant = |fs: &ShcShader| {
        let mut v = ShcShader::ZERO;
        // SAFETY: a compiled shader and a real output.
        assert_eq!(unsafe { online_blend_variant(fs, key, &mut v, core::ptr::null_mut(), 0) }, 0);
        v
    };
    /* the switch-off programs, released so the cache (keyed by the text)
     * does not hand them back below */
    crate::shaderc::pvr_set_proj_lod(0);
    let off = compile_out(SHC_STAGE_FRAGMENT, FS_SAMPLES_UV);
    let off_var = variant(&off);
    let (off_code, off_var_code) = (code_of(&off), code_of(&off_var));
    release(&off_var);
    release(&off);
    crate::shaderc::pvr_set_proj_lod(crate::shaderc::PVR_PROJ_LOD_DEFAULT);

    let fs = compile_out(SHC_STAGE_FRAGMENT, FS_SAMPLES_UV);
    let grad_code = code_of(&fs);
    assert_ne!(grad_code, off_code, "the default samples with gradients");
    /* what the link-time compile costs, printed (--nocapture): the
     * second record's keep extent and the link's host time */
    let t0 = std::time::Instant::now();
    let (rc, log, linked) =
        link("attribute vec2 p; varying vec2 uv; void main(){ uv = p; gl_Position = vec4(p, 0.0, 1.0); }", fs);
    // SAFETY: a live record.
    let bytes = record_of(&linked).map_or(0, |r| unsafe { (*r).extent.bytes() });
    std::println!("  constant-W link: a record of {bytes} keep bytes, {:?} (host)", t0.elapsed());
    assert_eq!(rc, 0, "{log}");
    assert_eq!(code_of(&linked), off_code, "constant W: the switch-off program");
    let var = variant(&linked);
    assert_eq!(code_of(&var), off_var_code, "and the switch-off blend variant");
    release(&var);
    release(&linked);

    for vs in [
        "attribute vec4 p; varying vec2 uv; void main(){ uv = p.xy; gl_Position = p; }",
        "attribute vec2 p; uniform float w; varying vec2 uv; void main(){ uv = p; gl_Position = vec4(p, 0.0, w); }",
    ] {
        let fs = compile_out(SHC_STAGE_FRAGMENT, FS_SAMPLES_UV);
        let (rc, log, linked) = link(vs, fs);
        assert_eq!(rc, 0, "{log}");
        assert_eq!(code_of(&linked), grad_code, "W varies: the gradients stay\n{vs}");
        let var = variant(&linked);
        assert_ne!(code_of(&var), off_var_code, "and in the blend variant\n{vs}");
        release(&var);
        release(&linked);
    }
}

/* ---- sampler-state variants (shaderc::LodKey) ---- */

/// The C ABI's `uint64_t` of a [`LodKey`]: `mip_free` bits 0..15 (in a
/// V3D build `fixed_depth`, and `mip_free` is not carried),
/// `shadow_linear` 16..31 (in a V3D build `ret32`, and `shadow_linear` is
/// not carried), `mag_switch` 32..47, `cube_noseam` 48..62, `sample_kill`
/// 63. Bindings 16 and up of the first two pairs are not carried: the GL core keys
/// bindings below CAP_SAMPLERS, 16, which this test also pins (a larger
/// CAP_SAMPLERS needs another layout).
/// The second word is `compare_func`, four bits a binding, and in its bit
/// 63 `no_kill`.
#[test]
fn the_lod_key_layout_is_pinned() {
    let n = LodKey::NONE;
    let v3d = cfg!(feature = "gpu-v3d");
    assert_eq!(LodKey { mip_free: 1, ..n }.bits(), u64::from(!v3d));
    assert_eq!(LodKey { fixed_depth: 1, ..n }.bits(), u64::from(v3d));
    assert_eq!(LodKey { fixed_depth: 0x8000, ..n }.bits(), if v3d { 1 << 15 } else { 0 });
    assert!(!LodKey { fixed_depth: 1, ..n }.is_none());
    assert_eq!(LodKey { ret32: 1, ..n }.bits(), if v3d { 1 << 16 } else { 0 });
    assert_eq!(LodKey { ret32: 0x8000, ..n }.bits(), if v3d { 1 << 31 } else { 0 });
    assert_eq!(LodKey { shadow_linear: 1, ..n }.bits(), if v3d { 0 } else { 1 << 16 });
    assert_eq!(LodKey { shadow_linear: 0x8000, ..n }.bits(), if v3d { 0 } else { 1 << 31 });
    assert!(!LodKey { shadow_linear: 1, ..n }.is_none());
    assert_eq!(LodKey { mag_switch: 1, ..n }.bits(), 1 << 32);
    assert_eq!(LodKey { mag_switch: 0x8000, ..n }.bits(), 1 << 47);
    assert_eq!(LodKey { cube_noseam: 1, ..n }.bits(), 1 << 48);
    assert_eq!(LodKey { cube_noseam: 0x4000, ..n }.bits(), 1 << 62);
    assert_eq!(LodKey { cube_noseam: 0x8000, ..n }.bits(), 0, "binding 15 is not keyed for the cube rule");
    assert_eq!(LodKey { sample_kill: true, ..n }.bits(), 1 << 63);
    let low = 0x8001;
    let k = LodKey {
        mip_free: if v3d { 0 } else { low },
        shadow_linear: if v3d { 0 } else { 0x4002 },
        ret32: if v3d { 0x4002 } else { 0 },
        mag_switch: 0x8003,
        sample_kill: true,
        cube_noseam: 0x4005,
        fixed_depth: if v3d { low } else { 0 },
        compare_func: 0,
    };
    assert_eq!(LodKey::from_bits(k.bits()), k);
    /* the second word: four bits a binding, 1 + (func - GL_NEVER) for
     * LESS .. GEQUAL */
    use crate::gl::consts::{GL_ALWAYS, GL_GEQUAL, GL_GREATER, GL_LEQUAL, GL_LESS, GL_NEVER};
    let c = LodKey::compare_func_of(0, GL_LEQUAL) | LodKey::compare_func_of(15, GL_GEQUAL);
    assert_eq!(c, 0x7000_0000_0000_0004);
    assert_eq!(LodKey::compare_func_of(3, GL_LESS), 2 << 12);
    assert_eq!(LodKey::compare_func_of(3, GL_NEVER), 0, "NEVER is read when the shader runs");
    assert_eq!(LodKey::compare_func_of(3, GL_ALWAYS), 0, "ALWAYS is read when the shader runs");
    assert_eq!(LodKey::compare_func_of(16, GL_LEQUAL), 0, "bindings 16 and up are not keyed");
    assert_eq!(LodKey::compare_func_of(0, GL_LEQUAL + 8), 0, "not a compare function");
    let kc = LodKey { compare_func: c, ..k };
    assert_eq!(kc.bits(), k.bits(), "not in the first word");
    assert_eq!(LodKey::from_words(kc.bits(), kc.compare_func), kc);
    assert_eq!(kc.compare_func_at(0), Some((GL_LEQUAL - GL_NEVER) as u8));
    assert_eq!(kc.compare_func_at(15), Some(6));
    assert_eq!(kc.compare_func_at(1), None, "read when the shader runs");
    assert_eq!(LodKey { compare_func: LodKey::compare_func_of(2, GL_GREATER), ..n }.compare_func_at(2), Some(4));
    for raw in [1, 8, 0xf] {
        assert_eq!(LodKey { compare_func: raw, ..n }.compare_func_at(0), None, "{raw}: not one of the six");
    }
    assert!(!LodKey { compare_func: 1, ..n }.is_none());
    /* bit 63 of the second word is no binding's: the shader without its
     * discards (`LodKey::no_kill`). A function's code never sets it, and it
     * leaves binding 15's function as it was */
    assert_eq!(n.with_no_kill().compare_func, 1 << 63);
    assert_eq!(n.with_no_kill().bits(), 0, "not in the first word");
    assert!(n.with_no_kill().no_kill() && !n.with_no_kill().is_none() && !n.no_kill() && !kc.no_kill());
    assert_eq!(kc.with_no_kill().compare_func_at(15), Some(6));
    assert_eq!(kc.with_no_kill().compare_func_at(0), kc.compare_func_at(0));
    assert_eq!(n.with_no_kill().compare_func_at(15), None);
    assert_eq!(LodKey::from_words(kc.bits(), kc.with_no_kill().compare_func), kc.with_no_kill());
    assert_eq!(
        LodKey { mip_free: 1 << 16, shadow_linear: 1 << 16, ret32: 1 << 16, fixed_depth: 1 << 16, ..n }.bits(),
        0,
        "bindings 16 and up are not keyed"
    );
    assert!(!LodKey { ret32: 1, ..n }.is_none() && n.is_none());
    assert_eq!(crate::gl::context::CAP_SAMPLERS, 16, "the bindings the key carries");
}

#[cfg(not(feature = "gpu-v3d"))]
fn sensitivity(sh: &ShcShader) -> LodKey {
    // SAFETY: a valid shader.
    LodKey::from_bits(unsafe { online_lod_sensitivity(sh) })
}

#[cfg(not(feature = "gpu-v3d"))]
fn sampler_variant(sh: &ShcShader, key: LodKey) -> ShcShader {
    let mut v = ShcShader::ZERO;
    // SAFETY: a compiled shader and a real output.
    assert_eq!(
        unsafe { online_sampler_variant(sh, key.bits(), key.compare_func, &mut v, core::ptr::null_mut(), 0) },
        0,
        "{key:?}"
    );
    v
}

#[cfg(not(feature = "gpu-v3d"))]
const VS_CUBE_LOD: &str = "attribute vec4 a; uniform highp float u_lod; uniform samplerCube s; varying vec4 v; \
                               void main(){ v = textureCubeLod(s, a.xyz, u_lod); gl_Position = a; }";

/// Which bindings each shader's code depends on: a fragment look-up
/// with exact gradients (PowerVR) is `mip_free`, an explicit level
/// `mag_switch`; a shader without either, or with the switches off,
/// has none; a foreign shader has none.
/* the V3D compiles programs whole at link: no variants (sensitivity_of) */
#[cfg(not(feature = "gpu-v3d"))]
#[test]
fn the_sensitivity_names_the_look_ups_the_key_can_change() {
    let _serial = test_lock();
    let vs = compile_out(SHC_STAGE_VERTEX, VS_CUBE_LOD);
    /* the remap is for an ES 2.0 report only (`sensitivity_of`) */
    let es2 = u32::from(crate::REPORT_ES2);
    assert_eq!(
        sensitivity(&vs),
        LodKey {
            mip_free: 0,
            shadow_linear: 0,
            mag_switch: es2,
            sample_kill: false,
            ret32: 0,
            cube_noseam: 0,
            fixed_depth: 0,
            compare_func: 0
        }
    );
    let plain = compile_out(SHC_STAGE_FRAGMENT, FS_READS_V);
    /* the PowerVR's fragment shaders are all sensitive to the sample
     * state (`LodKey::sample_kill`) */
    let kill = SAMPLE_KILL_VARIANTS;
    assert_eq!(sensitivity(&plain), LodKey { sample_kill: kill, ..LodKey::NONE });
    #[cfg(feature = "gpu-powervr")]
    {
        let fs = compile_out(SHC_STAGE_FRAGMENT, FS_SAMPLES_UV);
        assert_eq!(
            sensitivity(&fs),
            LodKey {
                mip_free: 1,
                shadow_linear: 0,
                mag_switch: 0,
                sample_kill: true,
                ret32: 0,
                cube_noseam: 0,
                fixed_depth: 0,
                compare_func: 0
            }
        );
        crate::shaderc::shc_set_lod_variants(0, -1);
        assert_eq!(sensitivity(&fs), LodKey { sample_kill: true, ..LodKey::NONE }, "switch (a) off");
        crate::shaderc::shc_set_lod_variants(1, -1);
        release(&fs);
    }
    crate::shaderc::shc_set_lod_variants(-1, 0);
    assert_eq!(sensitivity(&vs), LodKey::NONE, "switch (b) off");
    crate::shaderc::shc_set_lod_variants(-1, 1);
    assert_eq!(sensitivity(&ShcShader::ZERO), LodKey::NONE, "not this back end's");
    release(&plain);
    release(&vs);
}

/// The sample-kill variant (`LodKey::sample_kill`) of a fragment shader
/// with no `discard` carries the epilogue a discarding shader has: the
/// record says it discards and where its control word goes, and its
/// blend variant keeps it. A shader that discards is not sensitive: it
/// has the epilogue already.
#[cfg(feature = "gpu-powervr")]
#[test]
fn a_sample_kill_variant_carries_the_discard_epilogue() {
    let _serial = test_lock();
    let fs = compile_out(SHC_STAGE_FRAGMENT, FS_READS_V);
    assert_eq!((fs.uses_discard, fs.meta_off), (0, crate::shaderc::SHC_NO_META));
    let kill = LodKey { sample_kill: true, ..LodKey::NONE };
    let v = sampler_variant(&fs, kill);
    assert_eq!(v.uses_discard, 1, "the epilogue's kill");
    assert_ne!(v.meta_off, crate::shaderc::SHC_NO_META, "and its control word");
    assert_ne!(code_of(&v), code_of(&fs));
    assert_eq!(v.num_varyings, fs.num_varyings);
    let key = crate::shaderc::shc_blend_key(
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BF_ONE,
        crate::shaderc::SHC_BLEND_ADD,
        crate::shaderc::SHC_BLEND_ADD,
    );
    let mut vb = ShcShader::ZERO;
    // SAFETY: a compiled shader and a real output.
    assert_eq!(unsafe { online_blend_variant(&v, key, &mut vb, core::ptr::null_mut(), 0) }, 0);
    assert_eq!(vb.uses_discard, 1, "the blend variant inherits the key");
    release(&vb);
    release(&v);
    release(&fs);

    let d = compile_out(
        SHC_STAGE_FRAGMENT,
        "precision mediump float; varying vec4 v; void main(){ if (v.x < 0.5) discard; gl_FragColor = v; }",
    );
    assert_eq!(d.uses_discard, 1);
    assert!(!sensitivity(&d).sample_kill, "a discarding shader has the epilogue");
    release(&d);
}

/// What a `sampler2DShadow` look-up costs, in instruction groups and
/// `smp`s, with one and with five look-ups (a PCF shadow, as three.js
/// writes it), in the base program and in the two variants for a sampler
/// with one level to read and one filter (`LodKey::mip_free`, and
/// `LodKey::shadow_linear` for LINEAR), each with the compare function read
/// when the shader runs and with LEQUAL in the key (`LodKey::compare_func`,
/// what three.js binds). A compare read when the shader runs is `alphatst`,
/// its `wdf` and a `psel`; a keyed one is one `scmp` group, and the look-up
/// no longer masks dword 12 with 7 (`powervr::select` `shadow_compare`).
/// The NEAREST
/// variant is the plain sample and its one compare; the LINEAR variant is
/// one gathered footprint at the base level and its four compares, with no
/// plain sample, no level of detail and no select on sampler meta dword
/// 13 or on the compare mode (`shadow_filter`). The first look-up's
/// coordinate is a varying, which the exact gradients already made
/// sensitive; a look-up at a computed coordinate is sensitive for its
/// shadow compare alone (`pcf_reads_levels`).
///
/// Before (main at bab76aaa8e: 15 ALU groups a compare, and the variant
/// only dropped the depth sample's gradients): 334 and 1374 groups in the
/// base, 308 and 1348 in the variant, and no sensitivity for the look-up
/// at a computed coordinate. Before `shadow_linear` (both filters read when
/// the shader runs, the plain sample beside the gather): 118 groups and 2
/// samples, and 434 groups and 10 samples, for either filter. Before the
/// pure machine operations were shared (`prepare::share_common`; each
/// look-up recomputed its `textureSize`): 269 and 1057 groups in the base,
/// and 92 and 327 in the LINEAR program. Before the function was keyed,
/// the variants' figures were those with it read when the shader runs:
/// NEAREST 46 and 117, LINEAR 92 and 259. Before each sample's data block
/// held only its words, in registers the allocator places (issue #29205:
/// no zero fill, no moves in a fixed block and out of it): 255 and 907
/// groups in the base; NEAREST 46 and 117, LINEAR 92 and 259, keyed
/// NEAREST 43 and 106, keyed LINEAR 83 and 218. Before a colour output
/// read a constant alpha where it is (`powervr::select` `forward_copies`),
/// the variants took one more for one look-up: 28, 75, 25 and 66.
/// Before a colour's components were placed in the registers they are
/// packed from (issue #1199), every program took one more. Before a
/// sample read an iterated coordinate in place (`powervr::prepare`
/// `read_samples_in_place`), the NEAREST variants took two more.
/// ES 3.00 shaders: a build that reports ES 2.0 refuses them.
#[cfg(all(feature = "gpu-powervr", not(feature = "report-es2")))]
#[test]
fn a_shadow_look_up_costs_its_compares_and_the_levels_it_reads() {
    let _serial = test_lock();
    /* (groups, samples) */
    let cost = |sh: &ShcShader| {
        let bytes: Vec<u8> = code_of(sh).iter().flat_map(|w| w.to_le_bytes()).collect();
        let (mut n, mut smp, mut off) = (0usize, 0usize, 0usize);
        while off < bytes.len() {
            let g = crate::shaderc::online::powervr::decode::decode_group(&bytes, off).expect("decodes");
            let ops = |(_, phase, r)| crate::shaderc::online::powervr::isa::ops_for(r, phase).any(|o| o.name == "smp");
            smp += usize::from(g.instrs().any(ops));
            off += g.total;
            n += 1;
        }
        (n, smp)
    };
    let head = "#version 300 es\nprecision highp float;\nuniform highp sampler2DShadow s;\nin vec4 v;\n\
                out vec4 o;\nvoid main() {\n";
    let one = "o = vec4(texture(s, v.xyz));\n";
    let five = "float r = texture(s, v.xyz);\n\
                r += texture(s, v.xyz + vec3(0.001, 0.0, 0.0));\nr += texture(s, v.xyz - vec3(0.001, 0.0, 0.0));\n\
                r += texture(s, v.xyz + vec3(0.0, 0.001, 0.0));\nr += texture(s, v.xyz - vec3(0.0, 0.001, 0.0));\n\
                o = vec4(r * 0.2);\n";
    let nearest = LodKey { mip_free: 1, ..LodKey::NONE };
    let linear = LodKey { mip_free: 1, shadow_linear: 1, ..LodKey::NONE };
    /* the function three.js sets: the GL core keys the one bound */
    let lequal = LodKey::compare_func_of(0, crate::gl::consts::GL_LEQUAL);
    let mut got = Vec::new();
    for body in [one, five] {
        let fs = compile_out(SHC_STAGE_FRAGMENT, &std::format!("{head}{body}}}\n"));
        let sense = sensitivity(&fs);
        assert_eq!((sense.mip_free, sense.shadow_linear), (1, 1), "a shadow look-up is sensitive to its sampler");
        assert_eq!(sense.compare_func, 0, "the sensitivity is one word: shadow_linear's bindings");
        let mut costs = Vec::new();
        for key in
            [nearest, linear, LodKey { compare_func: lequal, ..nearest }, LodKey { compare_func: lequal, ..linear }]
        {
            let v = sampler_variant(&fs, key);
            costs.push(cost(&v));
            release(&v);
        }
        got.push((cost(&fs), costs));
        release(&fs);
    }
    assert_eq!(
        got,
        [((225, 3), vec![(24, 1), (73, 1), (21, 1), (64, 1)]), ((825, 15), vec![(72, 5), (225, 5), (61, 5), (184, 5)])],
        "(groups, samples) of the base program, then the NEAREST and LINEAR programs with the function read when \
         the shader runs and with LEQUAL keyed, for one and five look-ups"
    );
    let fs = compile_out(SHC_STAGE_FRAGMENT, &std::format!("{head}o = vec4(texture(s, v.xyz * 0.5));\n}}\n"));
    assert_eq!(sensitivity(&fs).mip_free, 1, "a look-up at a computed coordinate");
    release(&fs);
}

/// The compare function is in a variant's record key (`record_key_of`
/// chains `LodKey::compare_func` apart from the first word): two keys that
/// differ in it alone are two records, held at once, and a key asked again
/// is its record. A key whose second word is 0 keeps the record key it had
/// before the word existed (the first word chained alone), so no record or
/// table row of such a key moves.
/// Revert check: without the chain the LESS variant is the LEQUAL record.
#[cfg(all(feature = "gpu-powervr", not(feature = "report-es2")))]
#[test]
fn a_variant_keyed_by_another_compare_function_is_another_record() {
    use crate::gl::consts::{GL_LEQUAL, GL_LESS};
    use crate::shaderc::sha256::sha256;
    let _serial = test_lock();
    let fs = compile_out(
        SHC_STAGE_FRAGMENT,
        "#version 300 es\nprecision highp float;\nuniform highp sampler2DShadow s;\nin vec4 v;\nout vec4 o;\n\
         void main() { o = vec4(texture(s, v.xyz)); }\n",
    );
    let key =
        |f: u32| LodKey { mip_free: 1, shadow_linear: 1, compare_func: LodKey::compare_func_of(0, f), ..LodKey::NONE };
    let lequal = sampler_variant(&fs, key(GL_LEQUAL));
    let less = sampler_variant(&fs, key(GL_LESS));
    let again = sampler_variant(&fs, key(GL_LEQUAL));
    assert_ne!(code_of(&lequal), code_of(&less), "LEQUAL and LESS: two programs");
    assert_ne!(lequal.usc, less.usc, "two records");
    assert_eq!(again.usc, lequal.usc, "the same key: the same record");
    for v in [again, less, lequal] {
        release(&v);
    }
    release(&fs);

    let src = sha256(b"source");
    let plain = LodKey { mip_free: 1, ..LodKey::NONE };
    let of = |k: LodKey| {
        crate::shaderc::record_key::record_key_of(src, None, None, false, k, IfLowering::Default, None, None)
    };
    let mut lod = *b"lod-key:        ";
    lod[8..].copy_from_slice(&plain.bits().to_le_bytes());
    let mut both = [0u8; 64];
    both[..32].copy_from_slice(&src);
    both[32..].copy_from_slice(&sha256(&lod));
    assert_eq!(of(plain), sha256(&both), "the first word alone, chained as before");
    assert_ne!(of(LodKey { compare_func: LodKey::compare_func_of(0, GL_LEQUAL), ..plain }), of(plain));
}

/// Switch (a): the variant of a fragment shader for a sampler with no
/// mipmap filter is the program `pvr_proj_lod = 0` compiles, dword for
/// dword, and so are its blend variant and its link; key 0 is the input
/// itself. The variant keeps its interface (varyings, uniforms).
#[cfg(feature = "gpu-powervr")]
#[test]
fn a_mip_free_variant_is_the_program_without_gradients() {
    let _serial = test_lock();
    let key = crate::shaderc::SHC_BLEND_KEY_REPLACE | crate::shaderc::shc_blend_key_mask_off(8);
    let blend = |fs: &ShcShader| {
        let mut v = ShcShader::ZERO;
        // SAFETY: a compiled shader and a real output.
        assert_eq!(unsafe { online_blend_variant(fs, key, &mut v, core::ptr::null_mut(), 0) }, 0);
        v
    };
    crate::shaderc::pvr_set_proj_lod(0);
    let off = compile_out(SHC_STAGE_FRAGMENT, FS_SAMPLES_UV);
    let off_blend = blend(&off);
    let (off_code, off_blend_code) = (code_of(&off), code_of(&off_blend));
    release(&off_blend);
    release(&off);
    crate::shaderc::pvr_set_proj_lod(crate::shaderc::PVR_PROJ_LOD_DEFAULT);

    let fs = compile_out(SHC_STAGE_FRAGMENT, FS_SAMPLES_UV);
    assert_ne!(code_of(&fs), off_code, "the base samples with gradients");
    let same = sampler_variant(&fs, LodKey::NONE);
    assert_eq!(same.usc, fs.usc, "key 0: the input");
    release(&same);
    let v = sampler_variant(&fs, LodKey { mip_free: 1, ..LodKey::NONE });
    assert_eq!(code_of(&v), off_code, "mip-free: the switch-off program");
    assert_eq!(v.num_varyings, fs.num_varyings);
    assert_eq!(v.uniform_dwords, fs.uniform_dwords);
    assert_eq!(v.num_uniforms, fs.num_uniforms);
    let vb = blend(&v);
    assert_eq!(code_of(&vb), off_blend_code, "and its blend variant");
    release(&vb);
    /* linked to a vertex shader whose W varies: still no gradients */
    let (rc, log, linked) = link("attribute vec4 p; varying vec2 uv; void main(){ uv = p.xy; gl_Position = p; }", v);
    assert_eq!(rc, 0, "{log}");
    assert_eq!(code_of(&linked), off_code, "the link keeps the key");
    release(&linked);
    /* a key for a binding the shader does not read: the gradients stay */
    let other = sampler_variant(&fs, LodKey { mip_free: 2, ..LodKey::NONE });
    assert_eq!(code_of(&other), code_of(&fs));
    release(&other);
    release(&fs);
}

/// Switch (b): the variant of a vertex shader with an explicit-level
/// look-up has the level remapped (three more IR instructions: the
/// code grows), keeps its interface, and keeps the attribute map of a
/// shader compiled at link.
/* the V3D compiles programs whole at link: no variants (sensitivity_of) */
#[cfg(not(feature = "gpu-v3d"))]
#[test]
fn a_mag_switch_variant_remaps_the_level_and_keeps_the_layout() {
    let _serial = test_lock();
    let vs = compile_out(SHC_STAGE_VERTEX, VS_CUBE_LOD);
    let v = sampler_variant(&vs, LodKey { mag_switch: 1, ..LodKey::NONE });
    assert_ne!(v.usc_words(), vs.usc_words(), "the remap is code");
    /* what it costs this GPU (--nocapture) */
    std::println!("  mag-switch remap: code dwords {} -> {}, temps {} -> {}", vs.usc_dw, v.usc_dw, vs.temps, v.temps);
    assert_eq!(v.num_uniforms, vs.num_uniforms);
    assert_eq!(v.uniform_dwords, vs.uniform_dwords);
    assert_eq!(v.num_attribs, vs.num_attribs);
    /* the same key twice: the cached record */
    let again = sampler_variant(&vs, LodKey { mag_switch: 1, ..LodKey::NONE });
    assert_eq!(again.usc, v.usc);
    release(&again);
    release(&v);

    /* a vertex shader compiled with the link's layout: the variant keeps it */
    let mut map = crate::shaderc::ShcAttribMap::ZERO;
    map.count = 1;
    map.b[0].name[0] = b'a' as _;
    map.b[0].location = 3;
    map.b[0].columns = 1;
    map.b[0].gl_type = 0x8B52; /* vec4 */
    map.b[0].active = 1;
    let src = std::format!("{VS_CUBE_LOD}\0");
    let mut linked = ShcShader::ZERO;
    let mut log = [0 as c_char; 256];
    // SAFETY: a NUL-terminated source, a map, a real output and a log.
    let rc = unsafe {
        online_compile_vs_linked(
            src.as_ptr() as *const c_char,
            &map,
            core::ptr::null(),
            &mut linked,
            log.as_mut_ptr(),
            log.len(),
        )
    };
    assert_eq!(rc, 0);
    let lv = sampler_variant(
        &linked,
        LodKey {
            mip_free: 0,
            shadow_linear: 0,
            mag_switch: 1,
            sample_kill: false,
            ret32: 0,
            cube_noseam: 0,
            fixed_depth: 0,
            compare_func: 0,
        },
    );
    let loc = |s: &ShcShader| s.attribs[..s.num_attribs as usize].iter().map(|a| a.location).collect::<Vec<_>>();
    assert_eq!(loc(&lv), loc(&linked), "the map's locations");
    assert!(loc(&linked).contains(&3));
    release(&lv);
    release(&linked);
    release(&vs);
}

/* ---- the varying budget (GLSL ES 1.00 Appendix A 7; reflect::varying_budget) ---- */

/// A pair sharing `decls` (`(type, name, array length or 0)`): the
/// vertex shader writes every one, the fragment shader reads those in
/// `read` (and `extra`, a built-in's use, into the colour).
fn varying_pair(decls: &[(&str, String, u32)], read: impl Fn(&str) -> bool, extra: &str) -> (String, String) {
    let decl = |(ty, name, n): &(&str, String, u32)| {
        if *n == 0 {
            std::format!("varying {ty} {name};")
        } else {
            std::format!("varying {ty} {name}[{n}];")
        }
    };
    /* from the attribute, so each write is one consecutive register run
     * (the PowerVR vertex epilogue has room for 32 write groups, and a
     * constant per component can take one each) */
    let one = |ty: &str| match ty {
        "float" => "p.x",
        "vec2" => "p.xy",
        "vec3" => "p.xyz",
        "mat2" => "mat2(p)",
        "mat3" => "mat3(p.xyz, p.xyz, p.xyz)",
        "mat4" => "mat4(p, p, p, p)",
        _ => "p",
    };
    let first = |ty: &str, x: &str| match ty {
        "float" => x.to_string(),
        t if t.starts_with("mat") => std::format!("{x}[0][0]"),
        _ => std::format!("{x}.x"),
    };
    let mut vs = String::from("attribute vec4 p;\n");
    let mut fs = String::from("precision mediump float;\n");
    let (mut writes, mut reads) = (String::new(), String::from("float acc = 0.0;"));
    for d in decls {
        vs.push_str(&(decl(d) + "\n"));
        fs.push_str(&(decl(d) + "\n"));
        let (ty, name, n) = d;
        let elems: Vec<String> =
            if *n == 0 { std::vec![name.clone()] } else { (0..*n).map(|k| std::format!("{name}[{k}]")).collect() };
        for e in &elems {
            writes.push_str(&std::format!(" {e} = {};", one(ty)));
        }
        if read(name) {
            reads.push_str(&std::format!(" acc += {};", first(ty, &elems[0])));
        }
    }
    vs.push_str(&std::format!("void main(){{ gl_Position = p;{writes} }}\n"));
    fs.push_str(&std::format!("void main(){{ {reads} gl_FragColor = vec4(acc){extra}; }}\n"));
    (vs, fs)
}

fn vec4s(n: usize) -> Vec<(&'static str, String, u32)> {
    (0..n).map(|i| ("vec4", std::format!("v{i}"), 0)).collect()
}

/// `online_link` on the two sources, both compiled by this back end.
fn link_sources(vs: &str, fs: &str) -> (i32, String) {
    let fs = compile_out(SHC_STAGE_FRAGMENT, fs);
    let (rc, log, fs) = link(vs, fs);
    release(&fs);
    (rc, log)
}

/// A vertex shader whose constant file is `uniforms` vec4 uniform
/// registers plus about `literals` registers of literals: each literal
/// is a vec4 of four values no other literal has.
#[cfg(feature = "gpu-vivante")]
fn constant_heavy_vs(uniforms: usize, literals: usize) -> String {
    let mut s = std::format!("attribute vec4 p;\nuniform vec4 u[{uniforms}];\nvoid main(){{ vec4 r = p;");
    for k in 0..uniforms {
        s.push_str(&std::format!(" r += u[{k}];"));
    }
    for k in 0..literals {
        let b = 4 * k + 2;
        s.push_str(&std::format!(" r *= vec4({}.25, {}.25, {}.25, {}.25);", b, b + 1, b + 2, b + 3));
    }
    s.push_str(" gl_Position = r; }\n");
    s
}

/// dEQP uniform_api.random.3's shape, without its thirteen vertex
/// samplers: 174 registers of uniforms and 101 of literals, 275 of the
/// GC7000's 320. The program links, and its vertex constant file really
/// is past register 255 (the draw writes all of it:
/// `a_vertex_constant_file_past_256_registers_is_written_whole`).
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_vertex_shader_with_more_than_256_constant_registers_links() {
    let _serial = test_lock();
    let vs = constant_heavy_vs(174, 100);
    let compiled = compile_out(SHC_STAGE_VERTEX, &vs);
    let regs = crate::vivante::shader::constant_registers(&compiled);
    release(&compiled);
    assert!((257..=crate::vivante::regs::GC_NUM_CONSTANTS).contains(&regs), "{regs} registers");
    let (rc, log) = link_sources(&vs, "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n");
    assert_eq!(rc, 0, "{log}");
}

/// Past the 320 registers the two stages share, the link refuses and says
/// why, rather than a draw dropping the registers that do not fit. The
/// literals alone are past it here: a default block that does not fit
/// is read from memory instead (select.rs `select_from`,
/// tests/gc_default_uniform_overflow.rs), literals stay in the file.
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_program_whose_constant_files_exceed_the_gc7000_file_is_refused_at_link() {
    let _serial = test_lock();
    let vs = constant_heavy_vs(8, 330);
    let (rc, log) = link_sources(&vs, "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n");
    assert_eq!(rc, -EINVAL);
    assert!(log.contains("exceed the 320 this GPU has"), "{log}");
}

fn varying_budget_message() -> String {
    std::format!(
        "online shaderc: link error: the program's varyings do not fit MAX_VARYING_VECTORS = {} (Appendix A packing)",
        crate::gl::context::MAX_VARYING_VECTORS
    )
}

const ROWS: usize = crate::gl::context::MAX_VARYING_VECTORS;

#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: the link wants the vertex shader built for the fragment record (glLinkProgram builds it); this test links two shaders compiled apart (link.rs MALI_NO_VERTEX_SLOT)"
)]
fn varyings_that_fill_max_varying_vectors_link() {
    let _serial = test_lock();
    let (vs, fs) = varying_pair(&vec4s(ROWS), |_| true, "");
    let (rc, log) = link_sources(&vs, &fs);
    assert_eq!(rc, 0, "{log}");
}

#[test]
fn one_varying_over_max_varying_vectors_fails_the_link() {
    let _serial = test_lock();
    let (vs, fs) = varying_pair(&vec4s(ROWS + 1), |_| true, "");
    assert_eq!(link_sources(&vs, &fs), (-EINVAL, varying_budget_message()));
}

/// Appendix A: "mat2 occupies 2 complete rows". ROWS / 2 mat2 fill the
/// grid (all of it when ROWS is even, all but one row when it is odd),
/// so a float array of ROWS % 2 + 1 rows more fails -- where ROWS / 2
/// vec2[2], the same components, would leave half of every row. (16
/// outputs again: PowerVR/V3D only, see the GC7000 pin below.)
#[test]
fn mat2_varyings_take_full_rows() {
    let _serial = test_lock();
    let mut decls: Vec<(&str, String, u32)> = (0..ROWS / 2).map(|i| ("mat2", std::format!("m{i}"), 0)).collect();
    decls.push(("float", "f".into(), ROWS as u32 % 2 + 1));
    let (vs, fs) = varying_pair(&decls, |_| true, "");
    assert_eq!(link_sources(&vs, &fs), (-EINVAL, varying_budget_message()));
}

/// Appendix A: "Elements of an array must be in different rows": a
/// float[ROWS + 1] fits no column, although its ROWS + 1 components are
/// far fewer than the grid's 4 * ROWS.
#[test]
fn a_float_array_longer_than_the_grid_fails() {
    let _serial = test_lock();
    let (vs, fs) = varying_pair(&[("float", "f".into(), ROWS as u32 + 1)], |_| true, "");
    assert_eq!(link_sources(&vs, &fs), (-EINVAL, varying_budget_message()));
}

/// "If referenced in the fragment shader [...] the built-in special
/// variables (gl_FragCoord, gl_FrontFacing and gl_PointCoord) are
/// included": a full grid plus gl_FragCoord does not fit.
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali refuses a built-in fragment input such as gl_FragCoord (not lowered yet)"
)]
fn a_referenced_fragment_builtin_counts_as_a_varying() {
    let _serial = test_lock();
    let (vs, fs) = varying_pair(&vec4s(ROWS), |_| true, " + gl_FragCoord");
    assert_eq!(link_sources(&vs, &fs), (-EINVAL, varying_budget_message()));
}

/// "Only varyings statically used in both shaders are counted": one
/// varying past the grid that the fragment shader declares and never
/// reads is not.
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: the link wants the vertex shader built for the fragment record (glLinkProgram builds it); this test links two shaders compiled apart (link.rs MALI_NO_VERTEX_SLOT)"
)]
fn a_varying_the_fragment_shader_never_uses_is_not_counted() {
    let _serial = test_lock();
    let (vs, fs) = varying_pair(&vec4s(ROWS + 1), |name| name != "v0", "");
    let (rc, log) = link_sources(&vs, &fs);
    assert_eq!(rc, 0, "{log}");
}

/// The GC7000 code generator takes 16 vertex outputs (abi.rs
/// `vs_load_balancing`, bands 10..16, docs/notes/gc-vs-load-balancing.md):
/// ROWS + 1 = 16 vec4 outputs compile, and the Appendix A check at the
/// link is what refuses them (`one_varying_over_max_varying_vectors_fails_the_link`).
/// They were refused at compile as `Abi(LoadBalancingTempsUnmeasured)`.
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_vertex_shader_with_sixteen_outputs_compiles_on_the_gc7000_code_generator() {
    let _serial = test_lock();
    let (vs, _fs) = varying_pair(&vec4s(ROWS + 1), |_| true, "");
    let sh = compile_out(SHC_STAGE_VERTEX, &vs);
    assert!(sh.viv.num_out as usize > ROWS, "{} outputs", sh.viv.num_out);
    release(&sh);
}

/// gl_test 149's vertex shader (vsunits) with 9..16 samplers, as the
/// GC7000's code generator builds it: one texldl per sampler, TEX_ID the
/// sampler's own stage-relative binding 0..n-1 (the backend adds
/// VS_SAMPLER_BASE; Mesa etnaviv_compiler_nir_emit.c:210-214, unified
/// samplers), and one sampler binding per u_s<k>. The compiler does not
/// read the sixteen-unit switch; the link does.
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_gc7000_vertex_shader_with_up_to_sixteen_samplers_names_each_in_tex_id() {
    use crate::shaderc::online::vivante::decode::for_each_instr;
    let _serial = test_lock();
    for n in 9..=16usize {
        let mut vs = std::string::String::from("attribute vec4 a_pos;\nuniform vec4 u_w[4];\nvarying vec4 v_c;\n");
        for k in 0..n {
            vs += &std::format!("uniform sampler2D u_s{k};\n");
        }
        vs += "void main() {\n    vec2 c = vec2(0.5);\n    vec4 r = vec4(0.0);\n";
        for k in 0..n {
            vs += &std::format!(
                "    r += u_w[{}].{} * texture2DLod(u_s{k}, c, 0.0);\n",
                k / 4,
                ['x', 'y', 'z', 'w'][k % 4]
            );
        }
        vs += "    v_c = r;\n    gl_Position = a_pos;\n}\n";
        let sh = compile_out(SHC_STAGE_VERTEX, &vs);
        // SAFETY: the record's code, `usc_dw` dwords, alive until the release below.
        let code = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
        let mut ids = std::vec::Vec::new();
        for_each_instr(code, |_, i| {
            if i.op().meta == "tex" {
                ids.push(i.get("TEX_ID").expect("a tex op has TEX_ID"));
            }
            Ok(())
        })
        .expect("decodes");
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids, (0..n as u32).collect::<std::vec::Vec<_>>(), "{n} samplers: TEX_ID 0..{}", n - 1);
        let mut bindings: std::vec::Vec<u8> = sh.sampler_bindings().map(|(b, _)| b).collect();
        bindings.sort_unstable();
        assert_eq!(bindings, (0..n as u8).collect::<std::vec::Vec<_>>(), "{n} samplers: bindings");
        release(&sh);
    }
}

/// dEQP tmp_array.{vec2,vec3}_const_write_static_loop_read_vertex, as
/// dEQP generates it: 40 elements, 36 of them literals written through
/// `arr[i++]`, four read in a loop. Refused as
/// `LoadBalancingTempsUnmeasured { temps: 45, temps_max: 21 }` while a
/// masked literal seed stayed in a register
/// (select.rs `a_vec2_or_vec3_literal_element_read_in_a_loop_folds_like_a_vec4_one`).
#[cfg(feature = "gpu-vivante")]
#[test]
fn deqp_tmp_array_vec2_and_vec3_static_loop_reads_compile_on_the_vertex_stage() {
    let _serial = test_lock();
    for ty in ["vec2", "vec3"] {
        let k = if ty == "vec2" { "vec2(0.125, 0.25)" } else { "vec3(0.125, 0.25, 0.5)" };
        let out = if ty == "vec2" { "vec4(res, 0.0, 1.0)" } else { "vec4(res, 1.0)" };
        let mut vs = std::format!(
            "attribute highp vec4 a_position;\nattribute highp vec4 a_coords;\nvarying mediump vec4 v_color;\n\
                 void main()\n{{\n    gl_Position = a_position;\n    mediump {ty} arr[40];\n    arr[0] = {k};\n\
                 arr[1] = {k} * 0.5;\n    arr[2] = {k} * 0.25;\n    arr[3] = {k} * 0.125;\n    int i = 4;\n"
        );
        for n in 4..40 {
            vs += &std::format!("    arr[i++] = {ty}({n}.0);\n");
        }
        vs += &std::format!(
            "    mediump {ty} res = {ty}(0.0);\n    for (int i = 0; i < 4; i++)\n        res += arr[i];\n\
                 v_color = {out};\n}}\n\0"
        );
        let mut log = [0 as c_char; 256];
        let mut out = ShcShader::ZERO;
        // SAFETY: a NUL-terminated source, a real output, and a log of the
        // announced size.
        let rc = unsafe {
            online_compile(SHC_STAGE_VERTEX, vs.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len())
        };
        // SAFETY: the writer NUL-terminated the log.
        let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
        assert_eq!(rc, 0, "{ty}: {text}");
        release(&out);
    }
}

/// Never declared is the link error, and says so by that name.
#[test]
fn a_varying_the_vertex_shader_never_declares_is_not_declared() {
    let _serial = test_lock();
    let fs = fs_record(FS_READS_V, &["v"]);
    let (rc, log, fs) = link("attribute vec4 p; void main(){ gl_Position = p; }", fs);
    assert_eq!(rc, -EINVAL);
    assert!(log.contains("'v' is not declared") && log.contains("4.3.5"), "{log}");
    release(&fs);
}

/// Declared with another type is an error whether or not it is written:
/// dEQP `linkage.varying_type_mismatch_1` reads it only under
/// `if (false)`.
#[test]
fn a_varying_of_another_type_is_refused_even_unwritten() {
    let _serial = test_lock();
    let fs = fs_record(FS_READS_V, &["v"]);
    let (rc, log, fs) = link("attribute vec4 p; varying vec2 v; void main(){ gl_Position = p; }", fs);
    assert_eq!(rc, -EINVAL);
    assert!(log.contains("another type") && log.contains("4.3.5"), "{log}");
    release(&fs);
}

/// The same with the fragment shader compiled by this back end: its
/// record lists the varying although no code reads it. dEQP
/// `linkage.varying_type_mismatch_1`'s pair linked on the NanoPC-T6 on
/// 2026-11-17 (the Mali record listed the varyings its code reads).
#[test]
fn a_varying_of_another_type_is_refused_when_no_code_reads_it() {
    let _serial = test_lock();
    let (rc, log) = link_sources(
        "attribute vec4 p; varying mediump float var; void main(){ var = 2.0; gl_Position = p; }",
        "varying mediump vec2 var; \
             void main(){ if (false) { gl_FragColor = vec4(var.y); } else { gl_FragColor = vec4(1.0); } }",
    );
    assert_eq!(rc, -EINVAL, "{log}");
    assert!(log.contains("'var'") && log.contains("another type") && log.contains("4.3.5"), "{log}");
}

/// Sections 4.3.4 and 4.5.3 for a struct uniform: its type is the whole
/// declaration, so a member only one stage has, or a member precision
/// that differs, refuses the link although no row the GL core sees
/// differs. dEQP `linkage.uniform_struct_type_conflict_1` and
/// `uniform_struct_precision_conflict_1..4` linked until 2026-09-23.
/// The defaults count: the fragment side's `float` below is `mediump`
/// by its `precision` statement.
///
/// Checked: removing the `vu.ty != fu.ty` test makes every case link.
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: the link pairs the stages' own Mali records; this test links a fragment record with no code (fs_record)"
)]
fn a_struct_uniform_must_agree_member_for_member() {
    let _serial = test_lock();
    const VS: &str = "attribute vec4 p; struct S { lowp float a; }; uniform S s; \
                          void main(){ gl_Position = p * s.a; }";
    for (fs_struct, why) in [
        ("struct S { float a; };", "the default mediump against lowp"),
        ("struct S { highp float a; };", "highp against lowp"),
        ("struct S { lowp float a; lowp float b; };", "a member the vertex side lacks"),
        ("struct S { lowp int a; };", "int against float"),
    ] {
        let src = std::format!(
            "precision mediump float; {fs_struct} uniform S s; void main(){{ gl_FragColor = vec4(1.0); }}"
        );
        let (rc, log, fs) = link(VS, fs_record(&src, &[]));
        assert_eq!(rc, -EINVAL, "{why}: {log}");
        assert!(log.contains("'s'") && log.contains("4.5.3"), "{why}: {log}");
        release(&fs);
    }
    /* Written out, or left to agreeing defaults, it links. */
    for fs_struct in ["struct S { lowp float a; };", "precision lowp float; struct S { float a; };"] {
        let src = std::format!(
            "precision mediump float; {fs_struct} uniform S s; void main(){{ gl_FragColor = vec4(s.a); }}"
        );
        let (rc, log, fs) = link(VS, fs_record(&src, &[]));
        assert_eq!(rc, 0, "{log}");
        release(&fs);
    }
}

/// A plain uniform's precision is compared when both stages use it (the
/// rule Mesa applies to ES 1.00): a vertex shader's default `highp`
/// against a fragment `mediump` for a uniform one side ignores links.
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: the link pairs the stages' own Mali records; this test links a fragment record with no code (fs_record)"
)]
fn a_plain_uniform_precision_is_compared_when_both_stages_use_it() {
    let _serial = test_lock();
    let vs = "attribute vec4 p; uniform float k; void main(){ gl_Position = p * k; }";
    let used = "precision mediump float; uniform float k; void main(){ gl_FragColor = vec4(k); }";
    let (rc, log, fs) = link(vs, fs_record(used, &[]));
    assert_eq!(rc, -EINVAL, "{log}");
    assert!(log.contains("'k'") && log.contains("precision"), "{log}");
    release(&fs);
    let idle = "precision mediump float; uniform float k; void main(){ gl_FragColor = vec4(1.0); }";
    let (rc, log, fs) = link(vs, fs_record(idle, &[]));
    assert_eq!(rc, 0, "{log}");
    release(&fs);
    let agreed = "precision mediump float; uniform highp float k; void main(){ gl_FragColor = vec4(k); }";
    let (rc, log, fs) = link(vs, fs_record(agreed, &[]));
    assert_eq!(rc, 0, "{log}");
    release(&fs);
}

/// A sampler's default precision is what the last `precision` statement of
/// its type set, not the language's `lowp` for good: a vertex `highp
/// sampler2D` agrees with a fragment sampler that `precision highp
/// sampler2D;` made highp, and not with one left at the default.
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali: the link pairs the stages' own Mali records; this test links a fragment record with no code (fs_record)"
)]
fn a_sampler_s_default_precision_follows_its_precision_statement() {
    let _serial = test_lock();
    let vs = "attribute vec4 p; uniform highp sampler2D s; void main(){ gl_Position = p + texture2D(s, p.xy); }";
    for (stmt, want) in [("precision highp sampler2D;", 0), ("precision highp samplerCube;", -EINVAL), ("", -EINVAL)] {
        let src = std::format!(
            "precision mediump float; {stmt} uniform sampler2D s; void main(){{ gl_FragColor = texture2D(s, vec2(0.5)); }}"
        );
        let (rc, log, fs) = link(vs, fs_record(&src, &[]));
        assert_eq!(rc, want, "{stmt:?}: {log}");
        release(&fs);
    }
}

/* ---- the test lock covers every compile and every release ---------- */

/// A compile's keep transaction is serialised with every other compile,
/// whoever started it: a compile on another thread that holds its
/// transaction open (the V3D backend's rig builds its clear program in
/// v3d_init, and took no lock) makes this compile WAIT, not fail with
/// "a compile was started inside a compile". The four v3d_abi tests
/// failed together 4 runs in 20 for exactly this (2026-09-24).
///
/// Revert check: without the lock in `begin_keep`, this compile finds
/// the other thread's transaction open and fails at once.
#[test]
fn a_compile_waits_for_a_transaction_open_on_another_thread() {
    let (tx, rx) = std::sync::mpsc::channel();
    let other = std::thread::spawn(move || {
        /* no test_lock taken here, as the rig took none */
        let txn = store::begin_keep().expect("nothing else is open");
        tx.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        drop(txn);
    });
    rx.recv().unwrap();
    /* a source no other test compiles: a cache hit would not open keep */
    let sh = compile_out(SHC_STAGE_VERTEX, "attribute vec4 p; void main(){ gl_Position = p * 1234.5; }");
    other.join().unwrap();
    /* given back: a record left in the keep region splits it for a later
     * test (store's femtovg replay needs one long free run) */
    release(&sh);
}

/// A release is serialised the same way: a test that holds the lock sees
/// the keep region unchanged for as long as it holds it, whatever other
/// threads release (the rig's v3d_shutdown releases its clear program).
///
/// Revert check: without the lock in `release`, the region shrinks
/// inside the other thread's window.
#[test]
fn a_release_waits_for_a_test_that_holds_the_lock() {
    let sh = compile_out(SHC_STAGE_VERTEX, "attribute vec4 p; void main(){ gl_Position = p * 4321.5; }");
    let (tx, rx) = std::sync::mpsc::channel();
    let holder = std::thread::spawn(move || {
        let _s = test_lock();
        let before = store::keep_in_use();
        tx.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        (before, store::keep_in_use())
    });
    rx.recv().unwrap();
    release(&sh);
    let (before, after) = holder.join().unwrap();
    assert_eq!(before, after, "the region changed under a test that held the lock");
}

/// dEQP-GLES2 attribute_location.bind_aliasing.max_cond_float's vertex
/// shader: 32 float attributes, `a_k` and `a_(k+16)` read under opposite
/// conditions.
fn aliasing_vs() -> String {
    let mut s = String::from("varying mediump vec4 v_color;\n");
    for k in 0..16 {
        s += &format!("attribute mediump float a_{k};\nattribute mediump float a_{};\n", k + 16);
    }
    s += "uniform mediump float u_A;\nvoid main (void)\n{\n\tmediump vec4 color = vec4(0.0);\n";
    for k in 0..16 {
        s += &format!("\tif (u_A != 0.0) color += vec4(a_{k});\n\tif (u_A == 0.0) color += vec4(a_{});\n", k + 16);
    }
    s += "\tv_color = color;\n\tgl_Position = color;\n}\n";
    s
}

/// Attributes that do not fit one location's registers each are left to
/// the link: the compile succeeds with no code, `layout_at_link` and
/// every declared attribute (no location yet), and `compile_vs_linked`
/// with a map binding `a_k` and `a_(k+16)` to location k gives one row
/// per location, 16, each with its own registers. With a map that binds
/// all 32 apart, the relink is a refusal with the reason (it does not
/// fit), not a second deferral. Every GPU: on the GC7000 a location is
/// one vertex element and one input register; on the V3D one attribute
/// record, and the stage record has no code (the program is built at
/// link, from the source and the map the record keeps), so there the
/// relinked record is linked with a fragment shader too: 16 records, one
/// per location, each aliased pair fetched through its location's one.
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "https://github.com/signal-slot/yakogl/issues/11388: more than 16 attributes fail an invariant at encode (MaliError::Defect(Encode))"
)]
fn attributes_that_alias_only_at_link_compile_there() {
    use crate::shaderc::{ShcAttribBinding, ShcAttribMap, SHC_ATTRIB_NO_LOCATION};
    let src = aliasing_vs();
    let vs = compile_out(SHC_STAGE_VERTEX, &src);
    assert_eq!(vs.layout_at_link, 1, "deferred to the link");
    assert_eq!((vs.usc_dw, vs.num_attribs), (0, 0), "no code and no rows before the link");
    // SAFETY: the record's list of num_declared entries.
    let declared = unsafe { core::slice::from_raw_parts(vs.declared, vs.num_declared as usize) };
    let name =
        |b: &ShcAttribBinding| -> String { b.name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect() };
    let names: Vec<String> = declared.iter().map(name).collect();
    let want: Vec<String> = (0..16).flat_map(|k| [format!("a_{k}"), format!("a_{}", k + 16)]).collect();
    assert_eq!(names, want, "every declared attribute, in declaration order");
    assert!(declared.iter().all(|d| d.location == SHC_ATTRIB_NO_LOCATION && d.columns == 1));
    assert!(declared.iter().all(|d| d.gl_type == 0x1406 && d.active == 1), "GL_FLOAT, and every one read");
    /* one never read: declared, inactive */
    let unread = src.replace("\tif (u_A == 0.0) color += vec4(a_31);\n", "");
    assert_ne!(unread, src, "the source changed");
    let vs2 = compile_out(SHC_STAGE_VERTEX, &unread);
    // SAFETY: the record's list of num_declared entries.
    let d2 = unsafe { core::slice::from_raw_parts(vs2.declared, vs2.num_declared as usize) };
    let inactive: Vec<String> = d2.iter().filter(|d| d.active == 0).map(name).collect();
    assert_eq!(inactive, ["a_31"], "exactly the attribute nothing loads");
    release(&vs2);

    let relink = |loc: &dyn Fn(usize) -> u8| -> (i32, ShcShader, String) {
        let mut map = ShcAttribMap::ZERO;
        map.count = declared.len() as u8;
        for (i, d) in declared.iter().enumerate() {
            let k: usize = name(d)[2..].parse().unwrap();
            map.b[i] = ShcAttribBinding { location: loc(k), ..*d };
        }
        let mut text = Vec::from(src.as_bytes());
        text.push(0);
        let mut log = [0 as c_char; 256];
        let mut out = ShcShader::ZERO;
        let entry = SHC_ONLINE.compile_vs_linked.expect("registered on every GPU");
        // SAFETY: a NUL-terminated source, a map, an output and a log of the announced size.
        let rc = unsafe {
            entry(text.as_ptr() as *const c_char, &map, core::ptr::null(), &mut out, log.as_mut_ptr(), log.len())
        };
        // SAFETY: the writer NUL-terminated the log.
        (rc, out, String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned())
    };
    let (rc, out, log) = relink(&|k| (k % 16) as u8);
    assert_eq!(rc, 0, "{log}");
    assert_eq!(out.layout_at_link, 0);
    /* the V3D's stage record is reflection alone; its code is the program's */
    assert_eq!(out.usc_dw > 0, !cfg!(feature = "gpu-v3d"), "code at the link");
    let rows = &out.attribs[..out.num_attribs as usize];
    let mut locs: Vec<u8> = rows.iter().map(|r| r.location).collect();
    locs.sort_unstable();
    assert_eq!(locs, (0..16).collect::<Vec<u8>>(), "one row per location");
    let mut regs: Vec<u8> = rows.iter().map(|r| r.vi_reg).collect();
    regs.sort_unstable();
    regs.dedup();
    assert_eq!(regs.len(), 16, "each location its own registers: {regs:?}");
    #[cfg(feature = "gpu-v3d")]
    {
        use crate::shaderc::SHC_V3D_NO_RECORD;
        let mut fs = compile_out(
            SHC_STAGE_FRAGMENT,
            "varying mediump vec4 v_color;\nvoid main (void) { gl_FragColor = v_color; }",
        );
        let mut log = [0 as c_char; 512];
        // SAFETY: two distinct valid shaders and a log of the announced size.
        let rc = unsafe { online_link(&out, &mut fs, log.as_mut_ptr(), log.len()) };
        // SAFETY: the writer NUL-terminated the log.
        let text = String::from_utf8_lossy(unsafe { cstr_bytes(log.as_ptr()) }).into_owned();
        assert_eq!(rc, 0, "link: {text}");
        assert_ne!(fs.usc_dw, 0, "the link built the program");
        assert_eq!(fs.v3d.num_records, 16, "one record per location");
        let mut recs = fs.v3d.record_of_location.to_vec();
        assert!(!recs.contains(&SHC_V3D_NO_RECORD), "every location is read: {recs:?}");
        recs.sort_unstable();
        assert_eq!(recs, (0..16).collect::<Vec<u8>>(), "each location its own record");
        /* a float read: one VPM row per record */
        assert_eq!(fs.v3d.vs.vattr_sizes, [1; 16], "the aliased pair reads one row, the same");
        release(&fs);
    }
    release(&out);

    let (rc, _, log) = relink(&|k| k as u8);
    assert_ne!(rc, 0, "32 locations do not fit");
    /* the PowerVR record's 16 rows (32 floats fit its register file, packed);
     * the GC7000's 16 rows; the V3D's 16 attribute locations */
    let why = if cfg!(feature = "gpu-vivante") {
        "TooManyIo"
    } else if cfg!(feature = "gpu-v3d") {
        "AttribLocation { location: 16 }"
    } else {
        "TooManyAttribs"
    };
    assert!(log.contains(why), "{log}");
    release(&vs);
}

/* ---- the Mali's link: the vertex shader's constant lanes ---------------- */

/// The Mali's link tests, in a module named `mali` so that the gate's
/// Mali row (`tools/check.sh`, filter `mali::`) runs them. The row
/// expects them as `backend.rs#mali` in MALI_TEST_SOURCES
/// (tools/mali/gate.env).
#[cfg(feature = "gpu-mali")]
mod mali {
    use super::*;

    /// A program through the entry points in the GL core's order: the
    /// tests' one linked route (`mali::tests_ref::link_records`): the
    /// program's two stages, the fragment shader as the link left it, and
    /// the shader object's fragment record the link started from (released
    /// by the caller with the rest).
    fn link_through_the_entry_points(vs: &str, fs: &str) -> (ShcShader, ShcShader, ShcShader) {
        match crate::shaderc::online::mali::tests_ref::link_records(vs, fs) {
            Ok([v, f, object]) => (v, f, object),
            Err(r) => panic!("the program does not link through the entry points: {r:?}"),
        }
    }

    /// Whether the shader NIR path (feature `mali-shader-nir`,
    /// snir/product.rs) compiled the program of the linked records `v` and
    /// `f`: both carry its key (`MaliShader::program`). Such a program is
    /// Mesa's words as a whole; the old path's link (a constant lane folded
    /// into a fragment record compiled again, the shader object's record
    /// kept) does not take part, so a test of that link checks its words
    /// alone.
    fn by_shader_nir(v: &ShcShader, f: &ShcShader) -> bool {
        let program = |sh| crate::shaderc::online::mali::MaliShader::of(sh).map_or(0, |r| r.program);
        cfg!(mali_snir) && program(v) != 0 && program(v) == program(f)
    }

    /// A program's words without the zero padding: `[from, to)` of its
    /// 64-bit instructions.
    fn mali_words(sh: &ShcShader, from: usize, to: Option<usize>) -> Vec<u64> {
        let w: Vec<u64> = sh.usc_words().chunks(2).map(|c| c[0] as u64 | (c[1] as u64) << 32).collect();
        let mut w = w[from..to.unwrap_or(w.len())].to_vec();
        while w.last() == Some(&0) {
            w.pop();
        }
        w
    }

    /// The words of `region` in a drm-shim expect.json
    /// (tools/mali/testdata/*.expect.json, `"words": ["<hex>", ...]`).
    fn mali_ref_words(json: &str, region: &str) -> Vec<u64> {
        let at = json.find(&std::format!("\"{region}\"")).unwrap_or_else(|| panic!("{region} in the reference"));
        let rest = &json[at..];
        let open = rest.find("\"words\"").and_then(|w| rest[w..].find('[').map(|o| w + o)).expect("its words");
        let close = open + rest[open..].find(']').expect("the words' end");
        rest[open + 1..close]
            .split(',')
            .map(|t| t.trim().trim_matches('"'))
            .filter(|t| !t.is_empty())
            .map(|t| u64::from_str_radix(t, 16).expect("a hex word"))
            .collect()
    }

    /// The program's three programs against the drm-shim reference: the
    /// fragment program, and the vertex shader's position and varying
    /// programs.
    fn assert_mali_program(v: &ShcShader, f: &ShcShader, json: &str) {
        assert_eq!(mali_words(f, 0, None), mali_ref_words(json, "fs.fragment"), "fs.fragment");
        let sec = crate::shaderc::online::mali::MaliShader::of(v).and_then(|r| r.secondary).expect("a varying program");
        let at = sec.offset as usize / 8;
        assert_eq!(mali_words(v, 0, Some(at)), mali_ref_words(json, "vs.position"), "vs.position");
        assert_eq!(mali_words(v, at, None), mali_ref_words(json, "vs.varying"), "vs.varying");
    }

    /// Case 114's fragment stage (cubelod, prog[1]: tools/mali/testdata/
    /// case114_f.*, `v_dir = vec3(1.0, a_pos.y * 0.95, a_pos.x * 0.95)`)
    /// through the online back end: the vertex shader alone, refused for its
    /// constant lane by the code generator, compiles without it; at link the
    /// lane is folded into the fragment shader (`fs_constants`,
    /// `compile_fs_for_vs`) and the program's vertex shader is built for the
    /// two lanes left (`compile_vs_for_reads`). Every program is Mesa
    /// 26.2.1's on drm-shim to the byte (case114_f.expect.json), as is the
    /// mediump pair sel_v_const's (two constant lanes of a vec4).
    #[test]
    fn a_vertex_shaders_constant_lane_is_folded_into_the_fragment_shader_at_link() {
        let _serial = test_lock();
        for (vs, fs, json) in [
            /* GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope) */
            #[cfg(not(feature = "report-es2"))]
            (
                include_str!("../../../tools/mali/testdata/case114_f.vert"),
                include_str!("../../../tools/mali/testdata/case114_f.frag"),
                include_str!("../../../tools/mali/testdata/case114_f.expect.json"),
            ),
            (
                include_str!("../../../tools/mali/testdata/sel_v_const.vert"),
                include_str!("../../../tools/mali/testdata/sel_v_const.frag"),
                include_str!("../../../tools/mali/testdata/sel_v_const.expect.json"),
            ),
        ] {
            let (v, f, object) = link_through_the_entry_points(vs, fs);
            if !by_shader_nir(&v, &f) {
                assert!(!core::ptr::eq(f.priv_, object.priv_), "the link replaced the fragment shader");
                assert!(!base_of(&f).expect("a record").consts.is_none(), "compiled with the lanes");
            }
            assert_mali_program(&v, &f, json);
            for sh in [&v, &f, &object] {
                release(sh);
            }
        }
    }

    /// A pair whose vertex shader stores no constant lane (tri_varying) links
    /// as before: the fragment shader is the shader object's own record, and
    /// its words are Mesa's (tri_varying.expect.json).
    #[test]
    fn a_pair_without_constant_lanes_links_unchanged() {
        let _serial = test_lock();
        let (v, f, object) = link_through_the_entry_points(
            include_str!("../../../tools/mali/testdata/tri_varying.vert"),
            include_str!("../../../tools/mali/testdata/tri_varying.frag"),
        );
        if !by_shader_nir(&v, &f) {
            assert!(core::ptr::eq(f.priv_, object.priv_), "the link kept the fragment shader");
            assert!(base_of(&f).expect("a record").consts.is_none());
        }
        let json = include_str!("../../../tools/mali/testdata/tri_varying.expect.json");
        assert_eq!(mali_words(&f, 0, None), mali_ref_words(json, "fs.fragment"), "fs.fragment");
        for sh in [&v, &f, &object] {
            release(sh);
        }
    }

    /// Two vertex shaders whose constant lanes differ (sel_v_const's `0.0,
    /// 1.0` and `0.0, 0.5`) never share the fragment record their link
    /// compiles: the lanes are in its key, and each fragment shader holds its
    /// own constant. The same pair linked again finds its own record.
    #[test]
    fn vertex_shaders_with_other_constants_do_not_share_a_fragment_record() {
        let _serial = test_lock();
        let vs = include_str!("../../../tools/mali/testdata/sel_v_const.vert");
        let other = vs.replace("vec4(a_t, 0.0, 1.0)", "vec4(a_t, 0.0, 0.5)");
        assert_ne!(vs, other);
        let fs = include_str!("../../../tools/mali/testdata/sel_v_const.frag");
        let (va, fa, oa) = link_through_the_entry_points(vs, fs);
        let (vb, fb, ob) = link_through_the_entry_points(&other, fs);
        let (ra, rb) = (base_of(&fa).expect("a record"), base_of(&fb).expect("a record"));
        assert_ne!(ra.sha, rb.sha, "the record keys differ");
        /* the shader NIR path holds the constant in the program's words,
         * not as lanes of the record */
        if !by_shader_nir(&va, &fa) || !by_shader_nir(&vb, &fb) {
            assert_ne!(ra.consts, rb.consts);
        }
        assert!(!core::ptr::eq(fa.priv_, fb.priv_), "two records");
        assert_ne!(mali_words(&fa, 0, None), mali_words(&fb, 0, None), "each holds its own constant");
        let (vc, fc, oc) = link_through_the_entry_points(vs, fs);
        assert!(core::ptr::eq(fa.priv_, fc.priv_), "the first pair again: its record, from the cache");
        for sh in [&va, &fa, &oa, &vb, &fb, &ob, &vc, &fc, &oc] {
            release(sh);
        }
    }

    /// The pairs of issue #4510 (tools/mali/testdata/varyconst_names_*):
    /// its vertex shader, fragment shader and Mesa 26.2.1's programs on
    /// drm-shim.
    macro_rules! names_pair {
        ($name:literal) => {
            (
                $name,
                include_str!(concat!("../../../tools/mali/testdata/varyconst_names_", $name, ".vert")),
                include_str!(concat!("../../../tools/mali/testdata/varyconst_names_", $name, ".frag")),
                include_str!(concat!("../../../tools/mali/testdata/varyconst_names_", $name, ".expect.json")),
            )
        };
    }

    /// Issue #4510: each stage numbers its varyings in its own
    /// declaration order, so the vertex shader's constant lane belongs
    /// to the fragment varying of the same name, not to the one at the
    /// same location. `swap` declares `a, b` in the vertex shader and
    /// `b, a` in the fragment shader, which reads `a`: the constant `b`
    /// is the fragment shader's location 0, and `a` is still loaded.
    /// Before the fix the fragment shader took `a` for the constant.
    #[test]
    fn a_constant_lane_is_folded_into_the_fragment_varying_of_its_name() {
        let _serial = test_lock();
        let (name, vs, fs, json) = names_pair!("swap");
        let (v, f, object) = link_through_the_entry_points(vs, fs);
        if !by_shader_nir(&v, &f) {
            assert!(!core::ptr::eq(f.priv_, object.priv_), "{name}: the link replaced the fragment shader");
            assert!(!base_of(&f).expect("a record").consts.is_none(), "{name}: compiled with the lanes");
        }
        assert_mali_program(&v, &f, json);
        for sh in [&v, &f, &object] {
            release(sh);
        }
    }

    /// A fragment shader that declares none of the varyings the vertex
    /// shader stores constants in takes no lane: the link keeps the
    /// shader object's record, and the program's vertex shader stores
    /// only what the fragment shader reads, as Mesa's link removes the
    /// other varyings. `subset` and `undeclared` store one constant
    /// varying the fragment shader does not declare; in
    /// `undeclared_mixed` that varying holds an attribute lane as well.
    #[test]
    fn constant_lanes_of_a_varying_the_fragment_shader_does_not_declare_reach_no_lane() {
        let _serial = test_lock();
        for (name, vs, fs, json) in [names_pair!("subset"), names_pair!("undeclared"), names_pair!("undeclared_mixed")]
        {
            let (v, f, object) = link_through_the_entry_points(vs, fs);
            if !by_shader_nir(&v, &f) {
                assert!(core::ptr::eq(f.priv_, object.priv_), "{name}: the link kept the fragment shader");
                assert!(base_of(&f).expect("a record").consts.is_none(), "{name}: no lane");
            }
            assert_mali_program(&v, &f, json);
            for sh in [&v, &f, &object] {
                release(sh);
            }
        }
    }

    /// `swap_const` is `swap` with a fragment shader that reads the
    /// constant `b`: every read is folded, the fragment shader loads no
    /// varying, and the program's vertex shader has no varying program,
    /// as Mesa's has none (`secondary_offset` null in the reference).
    #[test]
    fn a_program_whose_every_read_is_a_constant_has_no_varying_program() {
        let _serial = test_lock();
        let (name, vs, fs, json) = names_pair!("swap_const");
        assert!(!json.contains("\"vs.varying\""), "{name}: the reference has no varying program");
        let (v, f, object) = link_through_the_entry_points(vs, fs);
        assert!(!core::ptr::eq(f.priv_, object.priv_), "{name}: the link replaced the fragment shader");
        assert_eq!(mali_words(&f, 0, None), mali_ref_words(json, "fs.fragment"), "{name}: fs.fragment");
        let record = crate::shaderc::online::mali::MaliShader::of(&v).expect("a vertex record");
        assert!(record.secondary.is_none(), "{name}: no varying program");
        assert_eq!(mali_words(&v, 0, None), mali_ref_words(json, "vs.position"), "{name}: vs.position");
        for sh in [&v, &f, &object] {
            release(sh);
        }
    }
}

/// Issue #29125: a record keeps what the preprocessor makes of its source
/// (`pp::compact`), not the source. A three.js fragment shader is 82,471
/// bytes, most of it code its `#ifdef`s leave out, and a page of ten
/// programs filled the keep region with that text. Here a source of about
/// 48 KB, nearly all in a dead group, keeps its live text and one newline
/// per line (`pp::compact` keeps each token's line number).
///
/// The key of a record compiled again from it (a blend variant) is still
/// the application's source's (`Compiled::source_sha`): the key a compile
/// of the source itself, or the precompiled table, gives.
///
/// Revert checks: keep `source.text` as it came in `publish_as` and the
/// size assertion fails; key the variant by the kept text's hash and the
/// variant's source_sha assertion fails.
#[test]
fn a_record_keeps_the_preprocessed_text_and_the_sources_key() {
    /* held across the compiles: another test's cache_clear between them
     * would make the second a miss */
    let _serial = test_lock();
    let dead = "float unused_twice(float x) { return x * 2.0; }\n".repeat(1000);
    let src = std::format!(
        "precision mediump float;\n// the uniform\nuniform vec4 u;\nuniform sampler2D s;\n\
         #ifdef NOT_DEFINED\n{dead}#endif\nvoid main() {{ gl_FragColor = texture2D(s, vec2(0.5)) * u; }}\n"
    );
    let sh = compile_out(SHC_STAGE_FRAGMENT, &src);
    let b = base_of(&sh).expect("our record");
    let small = src.lines().count() + 200;
    assert!(b.source.len() < small, "kept {} of {} bytes", b.source.len(), src.len());
    assert_eq!(b.source_sha, Some(sha256(src.as_bytes())), "the application's source's hash");
    let again = compile_out(SHC_STAGE_FRAGMENT, &src);
    assert_eq!(again.priv_, sh.priv_, "the source itself still finds the record");
    /* The V3D blends in its TLB and makes no blend variant: its program
     * record (the link) and that program's sampler-state variant are the
     * records it compiles again from the kept text. */
    #[cfg(feature = "gpu-v3d")]
    {
        let vs = "attribute vec4 p;\nvoid main() { gl_Position = p; }";
        retain(&sh);
        let (rc, text, prog) = link(vs, sh);
        assert_eq!(rc, 0, "link: {text}");
        let mut var = ShcShader::ZERO;
        let key = LodKey { ret32: 1, ..LodKey::NONE };
        // SAFETY: a linked program record and a real output.
        assert_eq!(
            unsafe { online_sampler_variant(&prog, key.bits(), key.compare_func, &mut var, core::ptr::null_mut(), 0) },
            0
        );
        for (what, r) in [("the program", &prog), ("its sampler variant", &var)] {
            let r = base_of(r).expect("a record");
            assert!(r.source.len() < small, "{what} keeps {} bytes", r.source.len());
            assert_eq!(r.source_sha, Some(sha256(src.as_bytes())), "{what} is keyed by the application's source");
        }
        for x in [&var, &prog, &again, &sh] {
            release(x);
        }
    }
    /* The Mali blends in its blend shader and makes no blend variant of a
     * fragment shader (online_blend_variant answers ENOTSUP); the record is
     * what this build checks. */
    #[cfg(feature = "gpu-mali")]
    for x in [&again, &sh] {
        release(x);
    }
    #[cfg(not(any(feature = "gpu-v3d", feature = "gpu-mali")))]
    {
        /* a blend state's variant; on the GC7000, whose pixel engine blends,
         * the one variant a fragment shader has (codegen.rs compile_vivante) */
        let key = if cfg!(feature = "gpu-vivante") {
            crate::shaderc::SHC_VIV_KEY_FRONT_FLIPPED
        } else {
            crate::shaderc::shc_blend_key(
                crate::shaderc::SHC_BF_ONE,
                crate::shaderc::SHC_BF_INV_SRC_ALPHA,
                crate::shaderc::SHC_BF_ONE,
                crate::shaderc::SHC_BF_INV_SRC_ALPHA,
                crate::shaderc::SHC_BLEND_ADD,
                crate::shaderc::SHC_BLEND_ADD,
            )
        };
        let mut bv = ShcShader::ZERO;
        // SAFETY: a shader this back end compiled, a real output, no log.
        assert_eq!(unsafe { online_blend_variant(&sh, key, &mut bv, core::ptr::null_mut(), 0) }, 0);
        let v = base_of(&bv).expect("the variant's record");
        assert!(v.source.len() < small, "the variant keeps the short text too: {}", v.source.len());
        /* the hash its key was made from (record_key) */
        assert_eq!(v.source_sha, Some(sha256(src.as_bytes())), "the variant is keyed by the application's source");
        for s in [&bv, &again, &sh] {
            release(s);
        }
    }
}
