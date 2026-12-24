// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 `uniform_api.info_query` programs with samplers in structures
//! on the Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md): the six cases the T6 slice
//! `tools/cts/log/2026-12-24-t6-gles2-f8e9ebbd-snir` refused,
//! `{basic_struct,array_in_struct,struct_in_array,nested_structs_arrays}
//! .sampler2D_samplerCube_both` and
//! `unused_uniforms.sampler2D_samplerCube_{both,fragment}`.
//!
//! The slice's refusal text is the old walk's (FRAGCOLOR_LANE). The shader
//! NIR path's own stops, found with `tools/mali/deqp-host-measure.sh` on
//! the library built as the board's (`report-es2`, `mali-shader-nir`):
//!
//! - the four `_both` programs: the product's "a vertex shader's cube
//!   look-up in a build that reports ES 2.0 (read as six layers)". Their
//!   vertex shaders read a `samplerCube` member. A build that reports ES 2.0
//!   reads a vertex shader's cube as the 2D array of its six faces (the old
//!   path's `cube_noseam` read, docs/notes/mali-cube-noseam.md), and the
//!   shader NIR path refused it. A build without `report-es2` gave Mesa's
//!   words already, so the host test route never saw the stop.
//! - the two `unused_uniforms` programs: "a structure some of whose
//!   samplers no look-up of the stage reads (Mesa numbers them all)"
//!   (from_ir/tex.rs `struct_read_whole`). Item snir-struct-sampler (plan
//!   #494) lowers that stop and pins it in tests/mali_snir_struct_sampler.rs.
//!   This file accepts that refusal or the program's words. Behind it,
//!   `_both`'s vertex shader reads `u_var.m3[1]` as a cube.
//!
//! The layered read on the shader NIR path is pan_lower_tex.rs
//! `cube_as_layers` (a vertex shader in a build that reports ES 2.0). The
//! face's S and T come from Mesa's `build_cube_coord2_face`. The layer is
//! `u2f32(face >> 29)`, staged with the array bit while the look-up stays a
//! cube, which the selection takes as `.2d.array_enable`. The record names
//! the look-ups in `cube_layers`.
//!
//! No Mesa trace of that read can exist (Mesa's cube look-up is the cube's,
//! the note's "Not Mesa's: our read"). Its reference is the old path's
//! words, which the note pins against Mesa's parts and pan_shc. Here:
//!
//! - without `report-es2`: both stages and their records are Mesa 26.2.1's
//!   words on the G610 drm-shim (`<name>.expect.json`, drawn with
//!   `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim
//!   --zero-uniforms`), on the path and in the product, FAU words included.
//! - with `report-es2` (the board's build): the fragment stage is Mesa's
//!   words. The vertex stage's words, FAU words and descriptor list are the
//!   old path's glCompileShader of the vertex shader alone. Each program's
//!   fragment shader reads `v_vtxOut` whole, so the link removes nothing
//!   and that is the program's vertex shader. The layered form is checked
//!   by name too: no `MUX` of the face above S, a `RSHIFT_OR` and
//!   `U32_TO_F32` for the layer, and `TEX_SINGLE ... .2d.array_enable` for
//!   each cube look-up.
//!
//! The pairs are the DEQP_ES2_PROGRAMS harvest's programs
//! (tools/cts/deqp-es2-programs.sh): b82acf9dbe2295d5 (basic_struct),
//! b9ea3be38ad88e98 (array_in_struct), 18cdacfb7c96f9b9 (struct_in_array),
//! 3df6a4663298c566 (nested_structs_arrays), 019131c2f5df3e04
//! (unused_uniforms both) and fab9d679dcc9c6ed (unused_uniforms fragment).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_uapi_infoquery
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir,report-es2 --test mali_snir_uapi_infoquery
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir,report-es2
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The four `_both` programs: their vertex shaders read a cube in a
/// structure, and the path and the product compile them.
const BOTH: &[&str] = &[
    "uapi_iq_basic_struct_both",
    "uapi_iq_array_in_struct_both",
    "uapi_iq_struct_in_array_both",
    "uapi_iq_nested_structs_arrays_both",
];

/// The `unused_uniforms` programs: [`UNREAD`] on the path until
/// snir-struct-sampler lands, the words of [`BOTH`]'s rule after it.
const UNUSED: &[&str] = &["uapi_iq_unused_both", "uapi_iq_unused_fragment"];

/// The translation's refusal of the unread structure samplers
/// (from_ir/tex.rs `struct_read_whole`), lowered by snir-struct-sampler.
const UNREAD: &str = "a structure some of whose samplers no look-up of the stage reads";

/// The product's refusal this file's change lifts.
const LIFTED: &str = "read as six layers";

/// Whether the build reads a vertex cube as six layers (mod.rs
/// `vertex_cubes_as_layers`: a build that reports ES 2.0).
const LAYERS: bool = cfg!(feature = "report-es2");

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_uapi_infoquery").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn reference(name: &str) -> mali_ref::Reference {
    mali_ref::Reference {
        name: name.to_string(),
        vs: testdata(&format!("{name}.vert")),
        fs: testdata(&format!("{name}.frag")),
        json: testdata(&format!("{name}.expect.json")),
        /* drawn with --zero-uniforms: every uniform word is 0 */
        uniform_values: false,
    }
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The path's program of `vs` and `fs` (`product::compile_program`, in a
/// scratch of its own), or its refusal's text. The FAU words and the
/// uniform rows are the record's, made after the path.
fn path(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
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

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile` (glCompileShader).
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

/// glLinkProgram's two steps (tests/mali_snir_sampler_instruct.rs): the
/// program's vertex and fragment records, which the caller releases.
fn link(vs_src: &str, fs_src: &str) -> (ShcShader, ShcShader) {
    let vs = compile(SHC_STAGE_VERTEX, vs_src);
    let fs = compile(SHC_STAGE_FRAGMENT, fs_src);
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

/// What the descriptor list of a record says: the bindings by index, the
/// cube maps and the cubes read as six layers.
fn descriptors(sh: &ShcShader) -> (Vec<u8>, u64, u64) {
    let r = MaliShader::of(sh).expect("a Mali record");
    (r.samplers.to_vec(), r.cube_samplers, r.cube_layers)
}

fn trim(w: &[u64]) -> Vec<u64> {
    let mut v = w.to_vec();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

/// The instructions of `code` as text (the crate's disassembly).
fn instructions(code: &[u64]) -> Vec<String> {
    trim(code)
        .iter()
        .map(|&w| {
            let mut s = String::new();
            yakogl::shaderc::online::mali::isa::describe_word(w, &mut s).expect("a word");
            s
        })
        .collect()
}

/// The differences of `pair`, the program of reference `r`, from what this
/// build must give (this file's head): Mesa's words in both stages; with
/// [`LAYERS`], Mesa's fragment stage and the old path's vertex stage
/// (`old_vs`, glCompileShader of the vertex shader alone).
fn differences(r: &mali_ref::Reference, pair: &mali_ref::Pair, old_vs: &mali_ref::Stage, fau: bool) -> Vec<String> {
    let all = mali_ref::differences_members(r, pair, false);
    let all = all.into_iter().filter(|d| fau || !d.contains(": FAU words ours"));
    if !LAYERS {
        return all.collect();
    }
    let mut d: Vec<String> = all.filter(|d| d.starts_with("fs")).collect();
    let v = &pair.vs;
    if trim(&v.code) != trim(&old_vs.code) {
        d.push(format!("{}: the vertex words are not the old path's", r.name));
    }
    if (v.work_reg_count, v.preload, v.secondary, v.no_psiz)
        != (old_vs.work_reg_count, old_vs.preload, old_vs.secondary, old_vs.no_psiz)
    {
        d.push(format!("{}: the vertex facts are not the old path's", r.name));
    }
    if fau && v.fau != old_vs.fau {
        d.push(format!("{}: the vertex FAU words are not the old path's", r.name));
    }
    d
}

/// The old path's vertex shader alone (glCompileShader) and its
/// descriptor list.
fn old_vertex(vs: &str) -> (mali_ref::Stage, (Vec<u8>, u64, u64)) {
    let sh = compile(SHC_STAGE_VERTEX, vs);
    let out = (mali_ref::stage_of(&sh), descriptors(&sh));
    release(&sh);
    out
}

/// Each `_both` program compiles on the path and in the product to the
/// words this build must give (this file's head), and its records list the
/// old path's descriptors (the layered cubes named in `cube_layers` with
/// [`LAYERS`]).
#[test]
fn the_struct_sampler_programs_give_their_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in BOTH {
        let r = reference(name);
        let (old_vs, old_desc) = old_vertex(&r.vs);
        match path(&r.vs, &r.fs) {
            Ok(p) => bad.extend(differences(&r, &p, &old_vs, false).into_iter().map(|d| format!("path: {d}"))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        let (v, f) = link(&r.vs, &r.fs);
        let pair = mali_ref::Pair { vs: mali_ref::stage_of(&v), fs: mali_ref::stage_of(&f) };
        bad.extend(differences(&r, &pair, &old_vs, true).into_iter().map(|d| format!("product: {d}")));
        let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
        if vr.program == 0 || vr.program != fr.program {
            bad.push(format!("{name}: not one shader NIR program ({:x}, {:x})", vr.program, fr.program));
        }
        let vd = descriptors(&v);
        if vd != old_desc {
            bad.push(format!("{name}: vertex descriptors {vd:?}, the old path's {old_desc:?}"));
        }
        let want_layers = if LAYERS { vd.1 } else { 0 };
        if vd.1 == 0 || vd.2 != want_layers {
            bad.push(format!("{name}: vertex cube_samplers {:x}, cube_layers {:x}", vd.1, vd.2));
        }
        if descriptors(&f).2 != 0 {
            bad.push(format!("{name}: a fragment cube read as layers"));
        }
        release(&v);
        release(&f);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The vertex cube look-ups' form: Mesa's cube descriptor without
/// `report-es2`; with it, the layered read of docs/notes/mali-cube-noseam.md
/// in place of each (no `MUX` of the face above S, the layer by
/// `RSHIFT_OR` and `U32_TO_F32`, a 2D-array look-up).
#[test]
fn a_vertex_cube_look_up_has_the_build_s_form() {
    let _one = serial();
    for &name in BOTH {
        let r = reference(name);
        let p = path(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: {e}"));
        let code = instructions(&p.vs.code);
        let count = |what: &str| code.iter().filter(|t| t.contains(what)).count();
        let tex = |what: &str| code.iter().filter(|t| t.starts_with("TEX_SINGLE") && t.contains(what)).count();
        /* one look-up per textureCube (each of its own sampler); the
         * constant direction's face sequence is shared (nir_opt_cse) */
        let cubes = r.vs.matches("textureCube(").count();
        let faces = count("CUBEFACE2_V9");
        assert!(cubes > 0 && faces > 0, "{name}: no cube look-up:\n{code:#?}");
        if LAYERS {
            assert_eq!(count("MUX"), 0, "{name}: the face is still packed above S:\n{code:#?}");
            assert_eq!(count("RSHIFT_OR"), faces, "{name}:\n{code:#?}");
            assert_eq!(count("U32_TO_F32"), faces, "{name}:\n{code:#?}");
            assert_eq!(tex(".2d.array_enable"), cubes, "{name}:\n{code:#?}");
            assert_eq!(tex(".cube"), 0, "{name}:\n{code:#?}");
        } else {
            assert_eq!(tex(".cube"), cubes, "{name}:\n{code:#?}");
            assert_eq!(tex(".array_enable"), 0, "{name}:\n{code:#?}");
        }
    }
}

/// The `unused_uniforms` programs stop only at [`UNREAD`] on the path, or
/// give the words of this build's rule; never at [`LIFTED`].
#[test]
fn the_unused_uniforms_programs_stop_only_at_the_unread_samplers() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in UNUSED {
        let r = reference(name);
        let (old_vs, _) = old_vertex(&r.vs);
        match path(&r.vs, &r.fs) {
            Ok(p) => bad.extend(differences(&r, &p, &old_vs, false)),
            Err(e) if e.contains(UNREAD) => println!("{name}: the path refuses: {e}"),
            Err(e) => bad.push(format!("{name}: a stop other than the unread samplers: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The refusal is gone from every program of this file.
#[test]
fn no_program_is_refused_as_a_layered_vertex_cube() {
    let _one = serial();
    for &name in BOTH.iter().chain(UNUSED) {
        let r = reference(name);
        if let Err(e) = path(&r.vs, &r.fs) {
            assert!(!e.contains(LIFTED), "{name}: {e}");
        }
    }
}
