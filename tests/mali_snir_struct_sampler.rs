// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Unread samplers in a structure uniform on the Mali's shader NIR path
//! (feature `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md):
//! gles2-triage group O4 (C-STRUCT-SAMPLER) of plan #494's OK3572-C slices
//! at 02d37ba7 (issue #27010).
//!
//! `uniform_api.info_query.unused_uniforms.sampler2D_samplerCube_*`,
//! `uniform_api.random.82`, and `.24` and `.41` (structures of samplers and
//! values) read some of a structure's samplers and leave
//! the others (`u_var.m1`, `u_var.m2[*]`, `u_var.m3[0]`, `u_var3.m0[0..1]`).
//! They stopped in the translation at "a structure some of whose samplers
//! no look-up of the stage reads (Mesa numbers them all)" (from_ir/tex.rs
//! `struct_read_whole`), `.24` and `.41` in the product at "a descriptor
//! index no look-up reads below one that is read".
//!
//! Mesa's variable is the whole structure until
//! `gl_nir_lower_samplers_as_deref` splits the read members out after the
//! link. At the link the structure is live while any member is read, and
//! `get_next_index` (gl_nir_link_uniforms.c:797-829) numbers every sampler
//! in it field by field, read or not: `u_var.m0` 0, `m1` 1, `m2` 2-4, `m3`
//! 5-7, so `textureCube(u_var.m3[1])` reads index 6. `update_array_sizes`
//! does not resize a member (it resizes a 1D array variable, :203-206).
//! The translation makes every member's split variable `lower@<path>`
//! together (tex.rs `struct_samplers`); the dead-variable pass removes the
//! unread ones. Now:
//!
//! - lower_samplers.rs `opaque_indices` (`reserves_indices`) gives a
//!   removed split variable its indices while a split variable of the same
//!   structure is still read, with no binding of its own;
//! - link_uniforms.rs `update_array_sizes` leaves a split variable's size;
//! - snir/product.rs `Samplers::of` takes an unread index inside a split
//!   sampler array as it takes a structure's unread index (the draw binds
//!   the next read index's texture there; Mesa binds none).
//!
//! An array of structures some of whose samplers are not read stays
//! refused by name (Mesa resizes the array, `update_array_sizes`).
//!
//! The references are Mesa 26.2.1's words on the G610 drm-shim, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim --zero-uniforms`:
//! the `deqp_snir_smpstruct_*` ones of tests/mali_snir_sampler_struct.rs
//! and `deqp_snir_suni_*` of tests/mali_snir_struct_uniform.rs (the same
//! programs), `deqp_snir_ssamp_*` this file's (the program
//! `info_query.unused_uniforms.sampler2D_samplerCube_vertex`, from the
//! program set of tools/cts/deqp-es2-programs.sh).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_struct_sampler
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The O4 programs with unread samplers in a structure: Mesa's words in
/// both stages on the path and in the product.
const UNUSED: &[&str] = &[
    "deqp_snir_smpstruct_iq_unused_frag",
    "deqp_snir_smpstruct_iq_unused_both",
    "deqp_snir_smpstruct_rnd82",
    "deqp_snir_ssamp_iq_unused_vert",
];

/// Structures of samplers and values, a sampler of each unread below a
/// read one (tests/mali_snir_struct_uniform.rs's references): Mesa's words
/// on the path; the product no longer stops at [`UNREAD_INDEX`] (its stop,
/// if any, is printed).
const PATH_ONLY: &[&str] = &["deqp_snir_suni_rnd24", "deqp_snir_suni_rnd41"];

/// The product's refusal `.24` and `.41` stopped at.
const UNREAD_INDEX: &str = "a descriptor index no look-up reads below one that is read";

/// The fragment record of each program that looks up in the fragment
/// shader: the bindings by descriptor index (Mesa's index i holds the
/// reflection's binding of that member's element; an unread index the next
/// read one's) and the cube bits.
const RECORDS: &[(&str, &[u8], u64)] = &[
    /* u_var.m0 at 0, u_var.m3[1] at 6 (binding 6) */
    ("deqp_snir_smpstruct_iq_unused_frag", &[0, 6, 6, 6, 6, 6, 6], 1 << 6),
    ("deqp_snir_smpstruct_iq_unused_both", &[0, 6, 6, 6, 6, 6, 6], 1 << 6),
    /* u_var3.m0[2] at 2 (binding 2) */
    ("deqp_snir_smpstruct_rnd82", &[2, 2, 2], 1 << 2),
];

/// The refusal this work lifts for a structure (an array of structures
/// keeps it, unless its unread elements trail the read ones).
const LIFTED: &str = "a structure some of whose samplers no look-up of the stage reads";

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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The path's differences from the reference `r` (its FAU words are the
/// product's, compared there).
fn path_differences(r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    mali_ref::differences(r, pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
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
fn unread_samplers_in_a_structure_are_mesa_s_words_on_the_path() {
    let _one = serial();
    for name in UNUSED.iter().chain(PATH_ONLY) {
        let r = mali_ref::Reference::load(name);
        let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
        let d = path_differences(&r, &pair);
        assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
    }
}

#[test]
fn unread_samplers_in_a_structure_are_mesa_s_words_in_the_product() {
    let _one = serial();
    for name in UNUSED {
        match mali_ref::outcome(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the product refuses: {e}"),
        }
    }
}

/// The fragment record holds, at each descriptor index Mesa's look-ups
/// read, the binding of the member element read there.
#[test]
fn the_records_publish_mesa_s_descriptor_order() {
    let _one = serial();
    for (name, want, cube) in RECORDS {
        let r = mali_ref::Reference::load(name);
        let vs = compile(SHC_STAGE_VERTEX, &r.vs);
        let fs = compile(SHC_STAGE_FRAGMENT, &r.fs);
        let (v, f) = link(&r.vs, vs, fs);
        let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
        assert_ne!(fr.program, 0, "{name}: the shader NIR path's program");
        assert_eq!(vr.program, fr.program, "{name}: one program");
        let got = (fr.samplers.to_vec(), fr.sampler, fr.cube_samplers);
        assert_eq!(got, (want.to_vec(), want.first().copied(), *cube), "{name}: the fragment record");
        release(&v);
        release(&f);
    }
}

/// A structure of samplers one of which is read compiles, and so does an
/// array of structures of one sampler member whose unread elements come
/// after the last one read (from_ir/tex.rs `unread_trail`); an array of
/// structures whose unread samplers would move a read one's index is
/// still refused by name.
#[test]
fn the_shapes_of_unread_structure_samplers() {
    let _one = serial();
    let vs = "attribute highp vec4 a_position;\nvarying mediump vec4 v_coords;\n\
              void main() { gl_Position = a_position; v_coords = a_position; }\n";
    /* u.b unread: Mesa gives it index 1 all the same */
    let one = "precision mediump float;\nstruct S { sampler2D a; samplerCube b; };\nuniform S u;\n\
               varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u.a, v_coords.xy); }\n";
    if let Err(e) = program(vs, one) {
        panic!("{one}: refused: {e}");
    }
    /* u[1] unread: update_array_sizes resizes Mesa's array past u[0],
     * whose index stays 0 (dEQP's arrfnarg, tests/mali_snir_snsst.rs) */
    let arr = "precision mediump float;\nstruct S { sampler2D a; };\nuniform S u[2];\n\
               varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u[0].a, v_coords.xy); }\n";
    if let Err(e) = program(vs, arr) {
        panic!("{arr}: refused: {e}");
    }
    let refused = [
        /* u[1] unread with two sampler members: Mesa's u[0].b moves with
         * the size update_array_sizes leaves */
        "precision mediump float;\nstruct S { sampler2D a; sampler2D b; };\nuniform S u[2];\n\
         varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u[0].a, v_coords.xy) \
         + texture2D(u[0].b, v_coords.xy); }\n",
        /* u[1] unread and a sampler declared after it read: t's index
         * moves with the size */
        "precision mediump float;\nstruct S { sampler2D a; };\nuniform S u[2];\nuniform sampler2D t;\n\
         varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u[0].a, v_coords.xy) \
         + texture2D(t, v_coords.xy); }\n",
        /* u[0] unread below the read u[1] */
        "precision mediump float;\nstruct S { sampler2D a; };\nuniform S u[2];\n\
         varying mediump vec4 v_coords;\nvoid main() { gl_FragColor = texture2D(u[1].a, v_coords.xy); }\n",
    ];
    for fs in refused {
        match program(vs, fs) {
            Err(e) => assert!(e.contains(LIFTED), "{fs}: refused, but not as `{LIFTED}`: {e}"),
            Ok(_) => panic!("{fs}: compiled, want the refusal `{LIFTED}`"),
        }
    }
}

#[test]
fn the_product_takes_an_unread_structure_index_below_a_read_one() {
    let _one = serial();
    for name in PATH_ONLY {
        match mali_ref::outcome(name) {
            Ok(d) => println!("{name}: the product: {}", d.first().map_or("Mesa's words", |s| s.as_str())),
            Err(e) => {
                assert!(!e.contains(UNREAD_INDEX), "{name}: the product still stops at {UNREAD_INDEX:?}");
                println!("{name}: the product stops later: {e}");
            }
        }
    }
}
