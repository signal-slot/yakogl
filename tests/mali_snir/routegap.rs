// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The product's route to the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md section
//! 7.4) takes the programs the path compiles to Mesa's words (plan #435,
//! item route-gap). snir-board-gain found T6 dEQP-GLES2 not-pass cases
//! whose programs the path compiles to Mesa's words while the product
//! refused them at the link: the stage that waits for its program
//! (`MaliShader::awaits_program`) got the old path's refusal
//! (backend.rs `awaiting_refusal`) because `mali::compile_program_stage`
//! had refused the program as OutOfScratch. Its runs were given the
//! product's 4 MiB scratch less a 1 MiB reserve for the record, which is
//! made only after the runs give their scratch back
//! (snir/product.rs `compile_program`); `uniform_api.random.13`'s pair
//! needs 3.7 MB at its deepest run. The reserve is gone.
//!
//! The same refusal met dEQP-GLES2 uniform_api.random.3, 21, 23, 24, 25 and
//! 79 on the OK3572-C's shader NIR image (plan #494 item snir-scratch,
//! issue #27010): their runs held more than the scratch has, random.21's
//! about twice it. The scratch is not larger; the path holds less
//! (docs/notes/mali-shader-nir.md, "What a run holds"). [`SCRATCH`] has
//! the six: [`the_runs_fit_the_product_s_scratch`]. random.3, 23 and 79
//! fitted only because the translation stopped them at their samplers in
//! nested arrays of structures; linked as Mesa does
//! (tests/mali_snir_sampler_aoa.rs), their runs go on and hold more than
//! the scratch has before their next stop, the vectorizer's 256 accesses
//! of a block (in a 64 MiB arena: random.3 and 79 reach it in 16 MiB and
//! not in 8, random.23 in 32 MiB and not in 16). That is the scratch
//! arena's own work (plan #543 item snir-scratch-arena), so [`SCRATCH`]
//! pins their verdict, the scratch, until it lands. random.3 and 79 compile
//! since the translation takes each call's variables to SSA as it builds
//! the call (plan #630 item arena-ssa, tests/mali_snir_arena_ssa.rs), to
//! Mesa's words: they are in [`PROGRAMS`] as well.
//!
//! Each program of [`PROGRAMS`] (references under tools/mali/testdata,
//! Mesa 26.2.1's words, drawn with their struct members set) is checked
//! twice: `mali::compile_program_stage` takes both stages in the product's
//! scratch, and the GL core's compile, compile and link (the back end's
//! entry points) give the path's records, one program key in both, whose
//! words and facts are the reference's byte for byte. Without the feature
//! the route is off and nothing here is built.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_routegap
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::{es2, mali_ref};

use core::ffi::c_char;
use yakogl::shaderc::online::backend::{forget_compiled, release};
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::{store, SHC_ONLINE};
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The programs, by the dEQP-GLES2 case they stand for.
const PROGRAMS: &[&str] = &[
    /* uniform_api.random.*: refused at the link before (the product's
     * scratch) */
    "deqp_fclane4_uapi_random_13",
    "deqp_snir_fagg_uapi_random_81",
    /* uniform_api.value.*.sampler2D_samplerCube_both: a structure of a
     * sampler2D and a samplerCube read in both stages; plain, nested, in
     * an array of structures */
    "deqp_fscubeharn_sbasic_both",
    "deqp_fscubeharn_snest_both",
    "deqp_fscubeharn_ssia_both",
    "deqp_texcoord_uapi_struct_cube_both",
    /* shaders.struct.uniform.* */
    "deqp_unif2_fs_struct_uniform",
    "deqp_unif2_vs_struct_uniform",
    /* uniform_api.random.79: samplerCubes in nested arrays of structures
     * read in both stages; ran out of the scratch before (SCRATCH) */
    "deqp_snir_scratch_r79",
    /* uniform_api.random.3: ran out of the scratch before (SCRATCH) */
    "deqp_snir_scratch_r3",
];

/// What the path gives a program of [`SCRATCH`] in the product's scratch.
#[derive(Clone, Copy, PartialEq)]
enum Verdict {
    /// Both stages compile.
    Compiles,
    /// Both stages run out of the scratch: the scratch arena's item
    /// (plan #543 snir-scratch-arena), pinned until it lands.
    OutOfScratch,
}

/// The dEQP-GLES2 uniform_api.random programs whose runs ran out of the
/// product's scratch on the path, by their sources under
/// tools/mali/testdata (`<name>.vert`, `<name>.frag`, as dEQP logs them),
/// and what the path gives each today.
const SCRATCH: &[(&str, Verdict)] = &[
    ("deqp_snir_scratch_r3", Verdict::Compiles),
    ("deqp_snir_ubo_r21", Verdict::Compiles),
    ("deqp_snir_scratch_r23", Verdict::OutOfScratch),
    ("deqp_snir_scratch_r24", Verdict::Compiles),
    ("deqp_snir_scratch_r25", Verdict::Compiles),
    ("deqp_snir_scratch_r79", Verdict::Compiles),
];

/// One program at a time: the compiler's scratch, keep arena and record
/// cache are process-wide, and tests run on threads.
fn one_at_a_time() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// `mali::compile_program_stage` of each stage in the product's scratch
/// (`store::with_scratch`, the 4 MiB the T6 image lends): `ok` or the
/// path's refusal. The records are rolled back with the keep transaction.
fn program_stages(vs: &str, fs: &str) -> [String; 2] {
    let _keep = store::begin_keep().expect("no compile holds the keep arena");
    store::with_scratch(|a| {
        [SHC_STAGE_VERTEX, SHC_STAGE_FRAGMENT].map(|stage| {
            let mark = a.used();
            let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
            let v = match yakogl::shaderc::online::mali::compile_program_stage(stage, src, 1, a, store::keep()) {
                Ok(_) => String::from("ok"),
                Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
                Err(PassError::Mali(e)) => e.message().to_string(),
            };
            // SAFETY: nothing made after `mark` is read again: the verdict
            // is a String, and the record is dropped unread.
            unsafe { a.reset_to(mark) };
            v
        })
    })
    .expect("no compile holds the scratch")
}

/// One stage through `SHC_ONLINE.compile`.
fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let z = format!("{src}\0");
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let f = SHC_ONLINE.compile.expect("the back end compiles");
    // SAFETY: a NUL-terminated source, a real output and a log of the size
    // announced.
    let rc = unsafe { f(stage, z.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(sh)
    } else {
        Err(text(&log))
    }
}

/// glCompileShader of both stages and glLinkProgram's two steps
/// (`compile_vs_linked` with no map, then `link`): the program's vertex
/// and fragment records (the caller releases both), or the first log.
fn product_program(vs_src: &str, fs_src: &str) -> Result<(ShcShader, ShcShader), String> {
    forget_compiled();
    let vs = compile(SHC_STAGE_VERTEX, vs_src).map_err(|e| format!("vertex compile: {e}"))?;
    let fs = match compile(SHC_STAGE_FRAGMENT, fs_src) {
        Ok(fs) => fs,
        Err(e) => {
            release(&vs);
            return Err(format!("fragment compile: {e}"));
        }
    };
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
            return Err(format!("compile_vs_linked: {}", text(&log)));
        }
    };
    let mut fs = fs;
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        release(&vs);
        release(&fs);
        return Err(format!("link: {}", text(&log)));
    }
    Ok((vs, fs))
}

/// The path takes each program's two stages in the product's scratch.
#[test]
fn compile_program_stage_takes_the_programs() {
    let _one = one_at_a_time();
    let mut broken = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        let [v, f] = program_stages(&r.vs, &r.fs);
        if v != "ok" || f != "ok" {
            broken.push(format!("{name}: vertex {v}; fragment {f}"));
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// Each program of [`SCRATCH`] in the product's scratch
/// (`store::SCRATCH_BYTES`, which `program_stages` compiles in) gives its
/// verdict in both stages: the programs the path compiles compile, and
/// the scratch is the stop of no other program.
#[test]
fn the_runs_fit_the_product_s_scratch() {
    let _one = one_at_a_time();
    let out_of_scratch = yakogl::shaderc::online::mali::MaliError::OutOfScratch.message();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let read = |name: &str, ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    let mut broken = Vec::new();
    for &(name, want) in SCRATCH {
        let [v, f] = program_stages(&read(name, "vert"), &read(name, "frag"));
        println!("{name}: vertex {v}; fragment {f}");
        let expected = match want {
            Verdict::Compiles => "ok",
            Verdict::OutOfScratch => out_of_scratch,
        };
        if v != expected || f != expected {
            broken.push(format!("{name}: vertex {v}; fragment {f} (pinned: {expected} in both)"));
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// The product links each program from the path's records (one program
/// key in both, none waiting) with Mesa's words and facts.
#[test]
fn the_product_links_the_path_s_programs_byte_equal() {
    let _one = one_at_a_time();
    let mut broken = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        let (v, f) = match product_program(&r.vs, &r.fs) {
            Ok(p) => p,
            Err(e) => {
                broken.push(format!("{name}: refused at {e}"));
                continue;
            }
        };
        let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
        if vr.program == 0 || vr.program != fr.program || vr.awaits_program.is_some() || fr.awaits_program.is_some() {
            broken.push(format!(
                "{name}: not the path's program (keys {:#x} {:#x}, waiting {:?} {:?})",
                vr.program, fr.program, vr.awaits_program, fr.awaits_program
            ));
        }
        let pair = mali_ref::Pair { vs: mali_ref::stage_of(&v), fs: mali_ref::stage_of(&f) };
        release(&v);
        release(&f);
        let d = es2::compared(&r, mali_ref::differences_members_but_cap(&r, &pair, true));
        if !d.is_empty() {
            broken.push(format!("{name}: differs from its reference:\n  {}", d.join("\n  ")));
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
