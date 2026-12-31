// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Contract C-PR3 of product-route-find (plan #494, gles2-triage O15,
//! C-PRODUCT-ROUTE): the programs the shader NIR measure
//! (tools/mali/snir_deqp.py) lowered fully while the Mali product
//! (feature `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md)
//! declined them, because the scratch arena ran out inside
//! `snir::product::compile_program`. The measure gives each stage 32 MiB
//! (deqp_measure_tests.rs); the product's runs share what the product's
//! 4 MiB (`store::SCRATCH_BYTES`) leaves after the code buffers and the
//! record's room.
//!
//! uniform_api.random.20's fragment shader (about 4400 NIR instructions
//! once its compare calls are inlined) ran out at three places:
//!
//! - the translation (`from_ir::shader_of`): the shader's instruction
//!   table grew by doubling while the walk allocated after it, so each
//!   doubling moved it and left the old buffer behind. It now lives at
//!   the arena's far end (`AVec::to_far_end`, `Shader::instrs_to_far_end`)
//!   and grows in place there. The product's `at_ssa_owned` leaves it
//!   there: the vertex shader gives the far end back after its passes ahead
//!   of the link (`ahead_of_link`), and the fragment shader's run drops the
//!   table before its back end;
//! - `nir_lower_vars_to_ssa`: the phi builder keeps a slot per value per
//!   block (regs.rs `PhiBuilder::slots`). The table now has four-byte
//!   slots, reserved once for the values the pass adds, instead of
//!   doubling;
//! - the back end, which dac060bce (arena-fix-a) runs without the
//!   selection's leftovers.
//!
//! The six `struct_in_array.sampler2D_samplerCube_fragment` cases (two
//! programs) declined the same way at 019294258 and compile since
//! 6e9f54e22; they are pinned with it.
//!
//! [`PRR3`] holds the 3 programs, each with its reference
//! `tools/mali/testdata/deqp_snir_prr3_<name>`: the dEQP program (its key,
//! the first 16 hex digits of sha256 of vs\0fs, beside it; the sources of
//! the program set of tools/cts/deqp-es2-programs.sh) and Mesa 26.2.1's
//! words for it, drawn by `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim` (`--zero-uniforms` for the two struct_in_array
//! programs: gl_ref.py sets no sampler member). For each program:
//!
//! - the path (`product::compile_program`, in the product's scratch)
//!   gives Mesa's words in every region but the FAU words (the record's,
//!   made after the path);
//! - the GL core's compile and link take both records from the shader NIR
//!   path (one program in both stages), and are byte-equal to the
//!   reference in every region, the FAU words included
//!   (`mali_ref::compile_pair`, `mali_ref::differences_members_but_cap`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_prroute3
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::store::SCRATCH_BYTES;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// One program of C-PR3: the dEQP cases it stands for
/// (dEQP-GLES2.functional.uniform_api.<case>), the reference's name after
/// `deqp_snir_prr3_`, and whether the draw set its struct members
/// (`mali_ref::differences_members`: gl_ref.py's `--uniform-values` sets
/// them by their dEQP names; `--zero-uniforms` sets none).
struct Prr3 {
    cases: &'static str,
    name: &'static str,
    members_set: bool,
}

/// The programs of C-PR3; the program key in the comment.
const PRR3: &[Prr3] = &[
    /* f799d66de40aaab7 */
    Prr3 { cases: "random.20", name: "uapi_random_20", members_set: true },
    /* 40a8400405c6973f */
    Prr3 {
        cases: "value.initial.get_uniform.struct_in_array.sampler2D_samplerCube_fragment",
        name: "sia_init",
        members_set: false,
    },
    /* 02af4d35b4a8bbe8 */
    Prr3 {
        cases: "{info_query,value.assigned.*}.struct_in_array.sampler2D_samplerCube_fragment",
        name: "sia",
        members_set: false,
    },
];

fn reference(p: &Prr3) -> String {
    format!("deqp_snir_prr3_{}", p.name)
}

/// The path's program of `vs` and `fs` in the product's scratch, or its
/// refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; SCRATCH_BYTES];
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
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
fn each_prr3_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR3 {
        let name = reference(p);
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path) */
                let d: Vec<String> = mali_ref::differences_members(&r, &pair, p.members_set)
                    .into_iter()
                    .filter(|d| !d.contains(": FAU words ours"))
                    .collect();
                if !d.is_empty() {
                    bad.push(format!("{} ({name}): the path differs:\n  {}", p.cases, d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{} ({name}): the path refuses in the product's scratch: {e}", p.cases)),
        }
        match mali_ref::compile_pair(&r.vs, &r.fs)
            .map(|pair| mali_ref::differences_members_but_cap(&r, &pair, p.members_set))
        {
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
    for p in PRR3 {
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

/// The table names every `deqp_snir_prr3_*` reference on disk, once.
#[test]
fn the_table_names_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snir_prr3_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = PRR3.iter().map(reference).collect();
    named.sort();
    assert_eq!(named, on_disk, "PRR3 names each deqp_snir_prr3_* reference once");
}
