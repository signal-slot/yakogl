// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Samplers in structures on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md): snir-map-s1's group A of the OK3572-C
//! S1 not-pass programs (plan #494, issue #27010).
//!
//! At 02d37ba7 and at main's tip before this test the translation refused
//! a look-up of a sampler that is a structure's member ("a sampler in a
//! structure", from_ir/tex.rs `sampler_of`), before any word. Mesa's
//! variable is the whole structure until `gl_nir_lower_samplers_as_deref`
//! splits each sampler member out into a variable `lower@<path>` of its
//! own, an array over the arrays of structures around it, whose binding
//! is the opaque index `gl_nir_link_uniforms` gave the member: a
//! structure's samplers take their indices together, field by field
//! (`get_next_index`). The translation now makes those variables directly
//! (from_ir/tex.rs `struct_samplers`, lower_samplers.rs `SPLIT_PREFIX`),
//! all of a structure's at its first look-up, and the product maps each
//! descriptor index of a split variable to the front end's binding of
//! that member (product.rs `Samplers::of`,
//! lower_samplers.rs `member_binding`): the reflection numbers an array of
//! structures element by element, Mesa field by field.
//!
//! Refused by name: a structure some of whose samplers the stage does not
//! read (Mesa numbers them all; the dead-variable pass would drop the
//! unread split variable here), a structure that also holds a value of the
//! uniform block, and a sampler inside two arrays (an array of arrays).
//!
//! The shapes `deqp_snir_smpstruct_shape_{basic,sia,nest}` (a structure,
//! an array of structures read out of field order, a nested structure with
//! a sampler array after a plain sampler) are Mesa's words in both stages
//! on the path and in the product, with Mesa's descriptor order
//! ([`the_shapes_publish_mesa_s_descriptor_order`]).
//!
//! The dEQP programs of group A (`tools/mali/snir_deqp.py` on the S1
//! slices at 02d37ba7, the old path refusing them and the shader NIR path
//! stopping at "a sampler in a structure") all pass that site now; none
//! gives a word yet. Their next stop at this commit:
//!
//! | reference `deqp_snir_smpstruct_*` | dEQP-GLES2.functional. | next stop |
//! |---|---|---|
//! | iq_{bs,ais,nsa,sia,unused}_{both,frag}, init_{bs,ais,nsa,sia}_{both,frag} | uniform_api.info_query.*, uniform_api.value.initial.get_uniform.* (`sampler2D_samplerCube`) | glsl_to_nir: a built-in's call inside an if's condition (`compare_float`'s `abs(a - b) < 0.05 ? 1.0 : 0.0`; snir-s1-bcd's site D) |
//! | rnd37, rnd82 | uniform_api.random.37, .82 | glsl_to_nir: a look-up and a uniform of the block (snir-s1-bcd's site B) |
//! | rnd51, struct_sampler_frag, struct_sampler_array_frag | uniform_api.random.51, shaders.struct.uniform.sampler{,_array}_fragment | glsl_to_nir: a structure holding a sampler and a value of the uniform block |
//!
//! The `_both`/`_fragment` programs stand for every case of the slices
//! that reads the same pair (`value.assigned.*` with `info_query.*`).
//! With snir-s1-bcd's sites lifted as well (measured on a local merge of
//! its result), `iq_bs_frag` and `init_bs_frag` are Mesa's words on the
//! path and in the product ([`AFTER_SITE_D`]); the others stop later, before
//! any word: nir_lower_const_arrays_to_uniforms "more than 256 variables"
//! (ais, nsa, sia), bi_emit_instr "a texture look-up in a vertex shader"
//! (bs_both), nir_opt_varyings "a code motion through a uniform array or
//! structure element" (rnd37), the unread-sampler refusal above (unused,
//! rnd82).
//!
//! The references (tools/mali/testdata/, Mesa 26.2.1's G610 drm-shim) were
//! drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_smpstruct_<name> --instrument shim --zero-uniforms`
//! (gl_ref.py sets no sampler member), the dEQP ones from the sources of
//! the program set of tools/cts/deqp-es2-programs.sh, the shapes from
//! their own files.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sampler_struct
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::ir::UniformDecl;
use yakogl::shaderc::online::mali::snir::{lower_samplers, product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_UNIFORM_NO_BLOCK};

/// The shapes: Mesa's words, and Mesa's descriptor order in the record
/// (each stage's bindings by descriptor index, its first, its cube bits).
const SHAPES: &[(&str, &[u8], u64)] = &[
    /* u.a, u.b */
    ("deqp_snir_smpstruct_shape_basic", &[0, 1], 0b10),
    /* u[2] of {a, b}: Mesa's indices a[0], a[1], b[0], b[1]; the
     * reflection's bindings u[0].a 0, u[0].b 1, u[1].a 2, u[1].b 3 */
    ("deqp_snir_smpstruct_shape_sia", &[0, 2, 1, 3], 0b1100),
    /* s0, then u {a; t {c; d[2]}} */
    ("deqp_snir_smpstruct_shape_nest", &[0, 1, 2, 3, 4], 0b10),
];

/// The group-A programs that are Mesa's words once the path builds a
/// built-in's call inside an if's condition ([`SITE_D`]).
const AFTER_SITE_D: &[&str] = &["deqp_snir_smpstruct_iq_bs_frag", "deqp_snir_smpstruct_init_bs_frag"];

/// snir-s1-bcd's site D, where [`AFTER_SITE_D`] stop at this commit.
const SITE_D: &str = "a built-in's call inside an if's condition";

/// Every group-A program (this file's head).
const GROUP_A: &[&str] = &[
    "deqp_snir_smpstruct_init_ais_both",
    "deqp_snir_smpstruct_init_ais_frag",
    "deqp_snir_smpstruct_init_bs_both",
    "deqp_snir_smpstruct_init_bs_frag",
    "deqp_snir_smpstruct_init_nsa_both",
    "deqp_snir_smpstruct_init_nsa_frag",
    "deqp_snir_smpstruct_init_sia_both",
    "deqp_snir_smpstruct_init_sia_frag",
    "deqp_snir_smpstruct_iq_ais_both",
    "deqp_snir_smpstruct_iq_ais_frag",
    "deqp_snir_smpstruct_iq_bs_both",
    "deqp_snir_smpstruct_iq_bs_frag",
    "deqp_snir_smpstruct_iq_nsa_both",
    "deqp_snir_smpstruct_iq_nsa_frag",
    "deqp_snir_smpstruct_iq_sia_both",
    "deqp_snir_smpstruct_iq_sia_frag",
    "deqp_snir_smpstruct_iq_unused_both",
    "deqp_snir_smpstruct_iq_unused_frag",
    "deqp_snir_smpstruct_rnd37",
    "deqp_snir_smpstruct_rnd51",
    "deqp_snir_smpstruct_rnd82",
    "deqp_snir_smpstruct_struct_sampler_array_frag",
    "deqp_snir_smpstruct_struct_sampler_frag",
];

/// The refusal this work lifts.
const SITE_A: &str = "a sampler in a structure";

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

/// The path's differences from the reference `r` (its FAU words are the
/// product's, compared there).
fn path_differences(r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    mali_ref::differences(r, pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile` (tests/mali_shader_nir.rs).
fn compile(stage: u32, src: &str) -> ShcShader {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "stage {stage}: {}", text(&log));
    sh
}

/// glLinkProgram's two steps (tests/mali_shader_nir.rs): the program's
/// vertex and fragment records, which the caller releases.
fn link(vs_src: &str, vs: ShcShader, fs: ShcShader) -> (ShcShader, ShcShader) {
    let z = format!("{vs_src}\0");
    let mut log = [0 as c_char; 1024];
    let mut out = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, no map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len()) };
    let vs = match rc {
        0 => {
            release(&vs);
            out
        }
        1 => vs,
        _ => panic!("the vertex shader for the fragment shader: {}", text(&log)),
    };
    let mut fs = fs;
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the link: {}", text(&log));
    (vs, fs)
}

#[test]
fn the_shapes_are_mesa_s_words_on_the_path() {
    let _one = serial();
    for (name, _, _) in SHAPES {
        let r = mali_ref::Reference::load(name);
        let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
        let d = path_differences(&r, &pair);
        assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
    }
}

#[test]
fn the_shapes_are_mesa_s_words_in_the_product() {
    let _one = serial();
    for (name, _, _) in SHAPES {
        match mali_ref::outcome(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the product refuses: {e}"),
        }
    }
}

/// The record of each shape names, at each descriptor index Mesa's look-up
/// reads, the binding the GL core binds that member's unit to: an array of
/// structures' element k of a member is the reflection's row `u[k].m`.
#[test]
fn the_shapes_publish_mesa_s_descriptor_order() {
    let _one = serial();
    for (name, want, cube) in SHAPES {
        let r = mali_ref::Reference::load(name);
        let vs = compile(SHC_STAGE_VERTEX, &r.vs);
        let fs = compile(SHC_STAGE_FRAGMENT, &r.fs);
        let (v, f) = link(&r.vs, vs, fs);
        let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
        assert_ne!(fr.program, 0, "{name}: the shader NIR path's program");
        assert_eq!(vr.program, fr.program, "{name}: one program");
        let got = (fr.samplers.to_vec(), fr.sampler, fr.cube_samplers);
        assert_eq!(got, (want.to_vec(), want.first().copied(), *cube), "{name}: the fragment record");
        assert!(vr.samplers.is_empty(), "{name}: no vertex look-up");
        release(&v);
        release(&f);
    }
}

/// [`AFTER_SITE_D`] are Mesa's words wherever the path compiles them; until
/// it builds a built-in's call inside an if's condition, they stop there
/// (a stop past it is printed, not a failure).
#[test]
fn the_basic_struct_fragment_programs_wait_only_for_site_d() {
    let _one = serial();
    for name in AFTER_SITE_D {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = path_differences(&r, &pair);
                assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
                match mali_ref::outcome(name) {
                    Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
                    Err(e) => panic!("{name}: the path compiles it, the product refuses: {e}"),
                }
            }
            Err(e) if e.contains(SITE_D) => {}
            /* past site D to a later stop: printed, not a failure; the
             * product still refuses it as a gap or compiles it */
            Err(e) => {
                println!("{name}: the path stops elsewhere than site D now: {e}");
                if let Some(m) = mali_ref::refusal_change(name, SITE_D) {
                    panic!("{m}");
                }
            }
        }
    }
}

/// No group-A program stops at a sampler in a structure any more; each
/// one's next stop, or its first differing word, is printed.
#[test]
fn group_a_passes_the_struct_sampler_site() {
    let _one = serial();
    for name in GROUP_A {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Err(e) => {
                assert!(!e.contains(SITE_A), "{name}: the path still stops at a sampler in a structure: {e}");
                println!("{name}: refused later: {e}");
            }
            Ok(pair) => {
                let d = path_differences(&r, &pair);
                println!("{name}: {}", d.first().map_or("Mesa's words", |s| s.as_str()));
            }
        }
    }
}

/// The shapes the split does not number as Mesa does are refused by name.
#[test]
fn the_other_structure_shapes_are_refused_by_name() {
    let _one = serial();
    let vs = "attribute highp vec4 a_position;\nvarying mediump vec4 v_coords;\n\
              void main() { gl_Position = a_position; v_coords = a_position; }\n";
    let cases: &[(&str, &str)] = &[
        /* u.b unread: Mesa gives it index 1 all the same */
        (
            "precision mediump float;\nstruct S { sampler2D a; samplerCube b; };\nuniform S u;\n\
             varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u.a, v_coords.xy); }\n",
            "a structure some of whose samplers no look-up of the stage reads",
        ),
        /* u[1] unread: update_array_sizes would not shrink Mesa's */
        (
            "precision mediump float;\nstruct S { sampler2D a; };\nuniform S u[2];\n\
             varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u[0].a, v_coords.xy); }\n",
            "a structure some of whose samplers no look-up of the stage reads",
        ),
        /* a sampler array in an array of structures: sampler2D[2][2] */
        (
            "precision mediump float;\nstruct S { sampler2D a[2]; };\nuniform S u[2];\n\
             varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u[0].a[0], v_coords.xy) \
             + texture2D(u[0].a[1], v_coords.xy) + texture2D(u[1].a[0], v_coords.xy) \
             + texture2D(u[1].a[1], v_coords.xy); }\n",
            "a sampler array in an array of structures",
        ),
    ];
    for (fs, want) in cases {
        match program(vs, fs) {
            Err(e) => assert!(e.contains(want), "{fs}: refused, but not as `{want}`: {e}"),
            Ok(_) => panic!("{fs}: compiled, want the refusal `{want}`"),
        }
    }
}

/// The split variable's element k is the k-th element of the front end's
/// rows of its path, in their order: an array of structures' rows
/// `u[k].m`, a member array's row `u.m` element by element.
#[test]
fn a_split_variable_s_elements_are_its_rows_in_order() {
    let row = |name: &'static str, binding: u8, array_len: u16| UniformDecl {
        name,
        dword_off: SHC_UNIFORM_NO_BLOCK,
        dwords: array_len,
        gl_type: 0x8B5E,
        array_len,
        binding,
        inner: 1,
        statically_used: true,
    };
    let rows = [
        row("u[0].a", 0, 1),
        row("u[0].b", 1, 1),
        row("u[1].a", 2, 1),
        row("u[1].b", 3, 1),
        row("w.t.d", 4, 2),
        row("w.e", 6, 1),
    ];
    let at = |path: &str, e: usize| lower_samplers::member_binding(&rows, path, e);
    assert_eq!((at("u.a", 0), at("u.a", 1), at("u.b", 0), at("u.b", 1)), (Some(0), Some(2), Some(1), Some(3)));
    assert_eq!((at("w.t.d", 0), at("w.t.d", 1), at("w.e", 0)), (Some(4), Some(5), Some(6)));
    assert_eq!((at("u.a", 2), at("u.c", 0)), (None, None));
    assert!(lower_samplers::same_member("u[0].a", "u[1].a") && !lower_samplers::same_member("u[0].a", "u[0].b"));
    assert!(lower_samplers::member_path_eq("s.t[1].m", "s.t.m"));
}
