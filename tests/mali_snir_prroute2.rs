// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Contract C-PR2 of product-route-find (plan #494, gles2-triage O15,
//! C-PRODUCT-ROUTE): the programs the shader NIR measure
//! (tools/mali/snir_deqp.py) lowered fully while the Mali product
//! (feature `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md)
//! declined them, because the scratch arena ran out in the fragment shader
//! before the link and the refusal hid that. `snir::pipeline::vertex`
//! (pipeline/vs.rs) threw away the fragment shader's refusal at
//! `fragment_at_link`; the vertex shader then linked alone
//! (`opt_varyings_alone`) and was refused as "the fragment shader is not
//! known", and the product reported the old walk's fragment refusal. The
//! arena no longer runs out there (6e9f54e22 packs the shader after each
//! pass), and a vertex shader with a generic varying now passes the
//! fragment shader's own refusal on.
//!
//! [`PRR2`] holds the 4 programs of the 14
//! `uniform_api.*.{array_in_struct,nested_structs_arrays}.sampler2D_samplerCube_fragment`
//! cases, each with its reference `tools/mali/testdata/deqp_snir_prr2_<name>`:
//! the dEQP program (its key, the first 16 hex digits of sha256 of vs\0fs,
//! beside it; the sources of the program set of
//! tools/cts/deqp-es2-programs.sh) and Mesa 26.2.1's words for it, drawn by
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim
//! --zero-uniforms` (gl_ref.py sets no sampler member). For each program:
//!
//! - the classifier keeps both stages alone (`product::owns_alone`, in the
//!   product's 4 MiB of scratch);
//! - the path (`product::compile_program`, in the product's 4 MiB) gives
//!   Mesa's words in every region but the FAU words (the record's, made
//!   after the path);
//! - the GL core's compile and link take both records from the shader NIR
//!   path (one program, nothing awaiting it), and are byte-equal to the
//!   reference in every region, the FAU words included
//!   (`mali_ref::outcome`).
//!
//! And [`a_fragment_refusal_before_the_link_is_the_program_s`]: a program
//! whose fragment shader is refused before the link while its vertex
//! shader stores a generic varying is refused with the fragment shader's
//! refusal ([`FS_REFUSED`]). And
//! [`a_hand_fragment_refusal_before_the_link_is_the_program_s`]: the same
//! branch on hand shaders at the `ssa` point, run through
//! `snir::pipeline::vertex` (as pipeline/link_tests.rs), so it keeps a case
//! when no committed program is refused there: a fragment shader that
//! `nir_opt_algebraic` refuses in the link's first `gl_nir_opts`
//! (`fragment_at_link`), beside a vertex shader that stores the varying it
//! reads.
//!
//! And [`the_programs_once_refused_before_the_link_are_mesa_s_words`]: the
//! programs this file once pinned for that refusal ([`FS_ONCE_REFUSED`])
//! now give Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_prroute2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::snir::io_link::VaryingLink;
use yakogl::shaderc::online::mali::snir::link_varyings::{Final, Place, VARYING_SLOT_VAR0};
use yakogl::shaderc::online::mali::snir::pipeline::{vertex, Options, Variant};
use yakogl::shaderc::online::mali::snir::{parse, product, PassError, Stage};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// One program of C-PR2: the dEQP cases it stands for
/// (dEQP-GLES2.functional.uniform_api.<case>) and the reference's name
/// after `deqp_snir_prr2_`.
struct Prr2 {
    cases: &'static str,
    name: &'static str,
}

/// The programs of C-PR2; the program key in the comment.
const PRR2: &[Prr2] = &[
    /* 42610a6bb23887db */
    Prr2 { cases: "value.initial.get_uniform.array_in_struct.sampler2D_samplerCube_fragment", name: "ais_init" },
    /* 3536639f72326d20 */
    Prr2 { cases: "{info_query,value.assigned.*}.array_in_struct.sampler2D_samplerCube_fragment", name: "ais" },
    /* 910f128a49f2c0db */
    Prr2 { cases: "value.initial.get_uniform.nested_structs_arrays.sampler2D_samplerCube_fragment", name: "nsa_init" },
    /* 68f190e76e602526 */
    Prr2 { cases: "{info_query,value.assigned.*}.nested_structs_arrays.sampler2D_samplerCube_fragment", name: "nsa" },
];

/// A program whose fragment shader is refused before the link (its call to
/// `refract` with a constant argument) and whose vertex shader stores
/// generic varyings. The programs this was before compile now
/// ([`FS_ONCE_REFUSED`]).
const FS_REFUSED: &str = "gm2_refrtex_1";

/// The refusal of [`FS_REFUSED`]'s fragment shader, its start.
const FS_REFUSAL: &str = "glsl_to_nir: a call to distance, faceforward or refract with a constant argument";

/// The vertex shader `v = a_pos; gl_Position = a_pos;` at the `ssa`
/// point: it stores the generic varying `v` (VAR0).
const VS_VARYING: &str = "decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &v (shader_out highp vec4)
               @store_deref (%3, %2) (wrmask=xyzw, access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";

/// A fragment shader that reads `v` and is refused before the link: its
/// `bit_count` is outside REACHABLE, which `nir_opt_algebraic` refuses
/// in the first `gl_nir_opts` of `fragment_at_link`.
const FS_HAND_REFUSED: &str = "decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32x4  %3 = bit_count %2
               @store_deref (%0, %3) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";

/// The refusal of [`FS_HAND_REFUSED`], which the program must give.
const FS_HAND_REFUSAL: PassError = PassError::Refused {
    pass: "nir_opt_algebraic",
    shape: "an operation outside REACHABLE (its transforms are not in the tables)",
};

/// The refusal of a vertex shader that links alone with a generic varying,
/// which the fragment shader's refusal replaces.
const NOT_KNOWN: &str = "the fragment shader is not known";

/// The programs whose fragment shader the path once refused before the
/// link and whose vertex shader stores a generic varying, which stood at
/// [`FS_REFUSED`] one after the other.
const FS_ONCE_REFUSED: &[&str] = &[
    /* an input load at a run-time offset, which the fragment stage keeps
     * through the link since 69b037b91 (tests/mali_snir_cfold5.rs) */
    "deqp_cfold5_idx_varying_vec4_dloop_dyn",
    /* gl_test's `texbranch`: nir_opt_copy_prop_vars keeps the enclosing
     * control flow on its recursion's stack, as Mesa does */
    "alu_texbranch",
];

/// As [`FS_ONCE_REFUSED`], with loops the product keeps: a uniform load
/// whose address is a phi, which nir_opt_load_store_vectorize takes since
/// 98fedc9443. The fragment program has the loops' counters, a deliberate
/// deviation from Mesa (snir/loop_cap.rs); without them its words are
/// Mesa's (snir/deqp_measure_tests.rs `KEPT_LOOPS`), so here every region
/// but that one is.
const FS_ONCE_REFUSED_KEPT_LOOPS: &str = "deqp_snir_sdyn_dlnsa_fs";

/// The product's scratch for one stage's compile
/// (`store::SCRATCH_BYTES`).
const PRODUCT_SCRATCH: usize = 4 << 20;

fn reference(p: &Prr2) -> String {
    format!("deqp_snir_prr2_{}", p.name)
}

/// The path's program of `vs` and `fs` in the product's scratch, or its
/// refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; PRODUCT_SCRATCH];
    let a = Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the uniform rows are the record's, like the FAU words: none here */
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

/// The classifier's verdict on stage `stage` of `src`, as the product
/// asks it.
fn owns_alone(stage: u32, src: &str) -> bool {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; PRODUCT_SCRATCH];
    let a = Arena::new(&mut buf);
    product::owns_alone(stage, src.as_bytes(), &a)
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
fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(format!("stage {stage}: {}", text(&log)));
    }
    Ok(sh)
}

/// glLinkProgram's two steps (tests/mali_shader_nir.rs): the program's
/// vertex and fragment records, which the caller releases.
fn link(vs_src: &str, vs: ShcShader, fs: ShcShader) -> Result<(ShcShader, ShcShader), String> {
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
        _ => {
            release(&vs);
            release(&fs);
            return Err(format!("the vertex shader for the fragment shader: {}", text(&log)));
        }
    };
    let mut fs = fs;
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        release(&vs);
        release(&fs);
        return Err(format!("the link: {}", text(&log)));
    }
    Ok((vs, fs))
}

#[test]
fn the_classifier_keeps_both_stages() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR2 {
        let r = mali_ref::Reference::load(&reference(p));
        for (stage, src, which) in [(SHC_STAGE_VERTEX, &r.vs, "vertex"), (SHC_STAGE_FRAGMENT, &r.fs, "fragment")] {
            if !owns_alone(stage, src) {
                bad.push(format!("{} ({}): the classifier declines the {which} shader", p.cases, p.name));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_prr2_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR2 {
        let name = reference(p);
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path) */
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{} ({name}): the path differs:\n  {}", p.cases, d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{} ({name}): the path refuses: {e}", p.cases)),
        }
        match mali_ref::outcome(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{} ({name}): the product differs:\n  {}", p.cases, d.join("\n  "))),
            Err(e) => bad.push(format!("{} ({name}): the product refuses: {e}", p.cases)),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The GL core's records of each program are the shader NIR path's: one
/// program in both stages, none left awaiting it.
#[test]
fn the_product_takes_both_records_from_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR2 {
        let name = reference(p);
        let r = mali_ref::Reference::load(&name);
        let pair = compile(SHC_STAGE_VERTEX, &r.vs)
            .and_then(|vs| match compile(SHC_STAGE_FRAGMENT, &r.fs) {
                Ok(fs) => Ok((vs, fs)),
                Err(e) => {
                    release(&vs);
                    Err(e)
                }
            })
            .and_then(|(vs, fs)| link(&r.vs, vs, fs));
        let (v, f) = match pair {
            Ok(vf) => vf,
            Err(e) => {
                bad.push(format!("{} ({name}): {e}", p.cases));
                continue;
            }
        };
        match (MaliShader::of(&v), MaliShader::of(&f)) {
            (Some(vr), Some(fr)) if fr.program != 0 && vr.program == fr.program => {}
            (Some(vr), Some(fr)) => bad.push(format!(
                "{} ({name}): the records' programs are vertex {} and fragment {}, not one of the path's",
                p.cases, vr.program, fr.program
            )),
            _ => bad.push(format!("{} ({name}): a stage has no Mali record", p.cases)),
        }
        release(&v);
        release(&f);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The fragment shader of [`FS_REFUSED`] is refused before the link and
/// its vertex shader stores a generic varying: the program is refused with
/// the fragment shader's refusal, not with [`NOT_KNOWN`].
#[test]
fn a_fragment_refusal_before_the_link_is_the_program_s() {
    let _one = serial();
    let r = mali_ref::Reference::load(FS_REFUSED);
    match program(&r.vs, &r.fs) {
        Ok(_) => panic!("{FS_REFUSED}: the path compiles it; pick another program refused before the link"),
        Err(e) => {
            assert!(!e.contains(NOT_KNOWN), "{FS_REFUSED}: the fragment shader's refusal is hidden: {e}");
            assert!(
                e.starts_with(FS_REFUSAL),
                "{FS_REFUSED}: refused elsewhere than the fragment shader's {FS_REFUSAL:?}: {e}"
            );
        }
    }
}

/// [`FS_HAND_REFUSED`] is refused before the link and [`VS_VARYING`]
/// stores a generic varying: the vertex shader's run is refused with the
/// fragment shader's refusal, not with [`NOT_KNOWN`], which it gives with
/// no fragment shader.
#[test]
fn a_hand_fragment_refusal_before_the_link_is_the_program_s() {
    let places = [Place {
        temp: VARYING_SLOT_VAR0,
        fin: Final { location: VARYING_SLOT_VAR0, frac: 0, comps: 4, packed: false },
    }];
    /* v: VAR0, component 0, highp in both stages */
    let vs_precision = [(VARYING_SLOT_VAR0 as u8, 0, 1)];
    let fs_precision = [(VARYING_SLOT_VAR0 as u8, 1)];
    let opts = Options {
        arch: 10,
        link: VaryingLink {
            fs_precision: Some(&fs_precision),
            vs_precision: Some(&vs_precision),
            places: Some(&places),
        },
    };
    let run = |fs: Option<&'static str>| {
        let mut buf = vec![0u8; PRODUCT_SCRATCH];
        let arena = Arena::new(&mut buf);
        let mut vs = parse::shader(&arena, Stage::Vertex, VS_VARYING);
        let mut fbuf = vec![0u8; PRODUCT_SCRATCH];
        let farena = Arena::new(&mut fbuf);
        let mut fsh = fs.map(|t| parse::shader(&farena, Stage::Fragment, t));
        vertex(&mut vs, fsh.as_mut(), Variant::Position, &opts, None)
    };
    assert_eq!(run(Some(FS_HAND_REFUSED)), Err(FS_HAND_REFUSAL), "the fragment shader's refusal is not the program's");
    assert_eq!(
        run(None),
        Err(PassError::Refused { pass: "nir_opt_varyings", shape: NOT_KNOWN }),
        "the vertex shader alone is no longer refused as {NOT_KNOWN:?}: the case above tests nothing"
    );
}

/// No program of [`FS_ONCE_REFUSED`] is refused, as "the fragment shader
/// is not known" or by its fragment shader: the path gives Mesa's words in
/// every region but the FAU words (the record's) and, of
/// [`FS_ONCE_REFUSED_KEPT_LOOPS`], the fragment program.
#[test]
fn the_programs_once_refused_before_the_link_are_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in FS_ONCE_REFUSED.iter().chain(&[FS_ONCE_REFUSED_KEPT_LOOPS]) {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let known = |d: &str| {
                    d.contains(": FAU words ours")
                        || (name == FS_ONCE_REFUSED_KEPT_LOOPS && d.trim_start().starts_with("fs.fragment: "))
                };
                let d: Vec<String> = mali_ref::differences(&r, &pair).into_iter().filter(|d| !known(d)).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The table names every `deqp_snir_prr2_*` reference on disk, once.
#[test]
fn the_table_names_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snir_prr2_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = PRR2.iter().map(reference).collect();
    named.sort();
    assert_eq!(named, on_disk, "PRR2 names each deqp_snir_prr2_* reference once");
}
