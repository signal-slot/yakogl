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
//! refusal.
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
use yakogl::shaderc::online::mali::snir::{product, PassError};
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

/// A program whose fragment shader is refused before the link and whose
/// vertex shader stores a generic varying the fragment shader reads: the
/// fragment shader's `if`s on a uniform, nested [`FS_REFUSED_DEPTH`] deep, stop
/// `nir_opt_copy_prop_vars` in `gl_nir_opts` of its link head
/// (pipeline/fs.rs `fs_link_head`). Without the fragment shader's refusal
/// passed on, the program is refused with [`NOT_KNOWN`]. Written here, not
/// a reference: the reference this test used first
/// (`deqp_cfold5_idx_varying_vec4_dloop_dyn`, an input load at a run-time
/// offset) compiles since that offset is kept through the link.
const FS_REFUSED_VS: &str = "attribute vec4 a_position;
varying vec4 v;
void main() {
    v = a_position * 0.5;
    gl_Position = a_position;
}
";

/// How deep [`fs_refused`]'s `if`s nest: past the 15 levels
/// `nir_opt_copy_prop_vars` takes (nir/opt_copy_prop_vars.rs).
const FS_REFUSED_DEPTH: usize = 17;

/// The pass that refuses [`fs_refused`]'s fragment shader.
const FS_REFUSED_PASS: &str = "nir_opt_copy_prop_vars";

/// The fragment shader of [`FS_REFUSED_VS`]'s program: `v` read inside
/// [`FS_REFUSED_DEPTH`] nested `if`s on `u.x`.
fn fs_refused() -> String {
    let mut s =
        String::from("precision mediump float;\nuniform vec4 u;\nvarying vec4 v;\nvoid main() {\n    vec4 c = v;\n");
    for i in 0..FS_REFUSED_DEPTH {
        s += &format!(
            "{}if (u.x > {i}.5) {{\n{}c.y += {}.0 * v.z;\n",
            "    ".repeat(i + 1),
            "    ".repeat(i + 2),
            i + 1
        );
    }
    for i in (0..FS_REFUSED_DEPTH).rev() {
        s += &format!("{}}}\n", "    ".repeat(i + 1));
    }
    s + "    gl_FragColor = c;\n}\n"
}

/// The refusal of a vertex shader that links alone with a generic varying,
/// which the fragment shader's refusal replaces.
const NOT_KNOWN: &str = "the fragment shader is not known";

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

/// The fragment shader of [`fs_refused`] is refused before the link and
/// its vertex shader stores a generic varying: the program is refused with
/// the fragment shader's refusal, not with [`NOT_KNOWN`].
#[test]
fn a_fragment_refusal_before_the_link_is_the_program_s() {
    let _one = serial();
    match program(FS_REFUSED_VS, &fs_refused()) {
        Ok(_) => panic!("the path compiles the program; pick another fragment shader refused before the link"),
        Err(e) => {
            assert!(!e.contains(NOT_KNOWN), "the fragment shader's refusal is hidden: {e}");
            assert!(
                e.starts_with(FS_REFUSED_PASS),
                "refused elsewhere than the fragment shader's {FS_REFUSED_PASS}: {e}"
            );
        }
    }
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
