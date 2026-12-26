// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Contract 2 of triage-ledger (plan #494, gles2-triage O15, PR-RES): the
//! dEQP-GLES2 programs the shader NIR measure (tools/mali/snir_deqp.py)
//! lowered fully while the Mali product (feature `mali-shader-nir`, issue
//! #11251, docs/notes/mali-shader-nir.md) declined them, so the old path's
//! refusal stood ('a gl_FragColor lane other than the varying's own lane
//! or a constant', or the arithmetic refusal).
//!
//! The product's own refusal is dropped at the link (mali/entry.rs
//! `compile_program_stage`); `snir::product::compile_program` names it. In
//! the build that reports ES 2.0 (`report-es2`, the boards' dEQP-GLES2
//! library and the host measure's) most of these programs were turned down
//! after the path's steps by a route refusal of product.rs: 'a vertex
//! shader's cube look-up in a build that reports ES 2.0 (read as six
//! layers)'. Such a build reads a vertex shader's cube as the 2D array of
//! its six faces (docs/notes/mali-cube-noseam.md, `mali::vertex_cubes_as_
//! layers`), which the old path's vertex walk builds and the path did not.
//! The path now builds it too: pan_lower_tex.rs `cube_as_layers` stages S,
//! T and `u2f32(face >> 29)` with the array bit, the selection emits
//! `TEX_SINGLE ... .2d.array_enable` for it, and the record names the
//! index in `MaliShader::cube_layers`. A build without `report-es2` keeps
//! Mesa's cube look-up, so there the program is Mesa's words whole.
//!
//! [`PRR4`] holds the programs that go through the product now, each with
//! its reference `tools/mali/testdata/deqp_snir_prr4_<name>`: the dEQP
//! program (its key, the first 16 hex digits of sha256 of vs\0fs, beside
//! it; the sources of the program set of tools/cts/deqp-es2-programs.sh)
//! and Mesa 26.2.1's words for it, drawn by `tools/mali/deqp_ref.sh <vert>
//! <frag> <prefix> --instrument shim` (`--zero-uniforms` for a program
//! with a sampler in a structure: gl_ref.py sets no sampler member). For
//! each program:
//!
//! - the GL core's compile and link take both records from the shader NIR
//!   path (one program in both stages);
//! - the product's program is byte-equal to the reference in every region
//!   (`mali_ref::compile_pair`, `mali_ref::differences_members_but_cap`);
//!   in a `report-es2` build in the fragment regions, while the vertex
//!   program, which reads its cube as six layers, is the old path's vertex
//!   program for the same shader, byte for byte, and its record's
//!   `cube_layers` is its `cube_samplers`. A program whose vertex shader
//!   reads no cube (uniform_api.random.13) is Mesa's words in every region
//!   in both builds, and its vertex record has no cube.
//!
//! [`LEFT`] holds the programs of the contract the product still declines
//! for another cause, with the path's refusal in the product's scratch:
//! none now. struct_array_dynamic_index_fragment, which loads from the
//! uniform block in memory, compiles since the record keeps the block's
//! layout (tests/mali_snir_struct_uniform.rs checks the same program and
//! its block). uniform_api.random.13, refused for scratch before, compiles since the
//! path's runs get the product's whole scratch (tests/mali_snir_routegap.rs,
//! whose `deqp_fclane4_uapi_random_13` is the same program and reference).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_prroute4
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir,report-es2 --test mali_snir_prroute4
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir,report-es2
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::store::SCRATCH_BYTES;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// One program of the contract: the dEQP cases it stands for
/// (dEQP-GLES2.functional.<case>), the reference's name after
/// `deqp_snir_prr4_`, and whether the draw set its struct members
/// (`mali_ref::differences_members`: gl_ref.py's `--uniform-values` sets
/// them by their dEQP names; `--zero-uniforms` sets none), and whether its
/// vertex shader reads a cube (read as six layers in a `report-es2` build).
struct Prr4 {
    cases: &'static str,
    name: &'static str,
    members_set: bool,
    vertex_cube: bool,
}

/// The programs the product takes from the path; the program key in the
/// comment.
const PRR4: &[Prr4] = &[
    /* 8fea1f1d62aa4d55 */
    Prr4 {
        cases: "uniform_api.value.initial.get_uniform.basic_struct.sampler2D_samplerCube_both",
        name: "bss_both_init",
        members_set: false,
        vertex_cube: true,
    },
    /* 772e4fdc67a94d0d */
    Prr4 { cases: "uniform_api.random.13", name: "uapi_random_13", members_set: true, vertex_cube: false },
    /* 1b27dee266c31ad7 */
    Prr4 {
        cases: "shaders.struct.uniform.struct_array_dynamic_index_fragment",
        name: "sadi_fragment",
        members_set: true,
        vertex_cube: false,
    },
];

/// The programs of the contract the product still declines: the program,
/// the reference's name, and a piece of the path's refusal in the
/// product's scratch. One that compiles moves to [`PRR4`].
const LEFT: &[(&str, &str, &str)] = &[];

fn reference(name: &str) -> String {
    format!("deqp_snir_prr4_{name}")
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

/// The program's two records as the GL core builds them.
fn records(vs_src: &str, fs_src: &str) -> Result<(ShcShader, ShcShader), String> {
    let vs = compile(SHC_STAGE_VERTEX, vs_src)?;
    let fs = match compile(SHC_STAGE_FRAGMENT, fs_src) {
        Ok(fs) => fs,
        Err(e) => {
            release(&vs);
            return Err(e);
        }
    };
    link(vs_src, vs, fs)
}

/// The build reads a vertex shader's cube as six layers
/// (docs/notes/mali-cube-noseam.md).
const LAYERS: bool = cfg!(feature = "report-es2");

/// A difference of the vertex program (its regions and the offset of its
/// varying program), which a `report-es2` build compares with the old
/// path's program instead of Mesa's.
fn of_vertex(d: &str) -> bool {
    d.starts_with("vs") || d.starts_with("secondary_offset")
}

#[test]
fn each_prr4_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR4 {
        let name = reference(p.name);
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path) */
                let d: Vec<String> = mali_ref::differences_members(&r, &pair, p.members_set)
                    .into_iter()
                    .filter(|d| !d.contains(": FAU words ours") && !(LAYERS && p.vertex_cube && of_vertex(d)))
                    .collect();
                if !d.is_empty() {
                    bad.push(format!("{} ({name}): the path differs:\n  {}", p.cases, d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{} ({name}): the path refuses in the product's scratch: {e}", p.cases)),
        }
        match mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| {
            mali_ref::differences_members_but_cap(&r, &pair, p.members_set)
                .into_iter()
                .filter(|d| !(LAYERS && p.vertex_cube && of_vertex(d)))
                .collect::<Vec<_>>()
        }) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{} ({name}): the product differs:\n  {}", p.cases, d.join("\n  "))),
            Err(e) => bad.push(format!("{} ({name}): the product refuses: {e}", p.cases)),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The GL core's records of each program are the shader NIR path's: one
/// program in both stages, none left awaiting it. The vertex record reads
/// its cubes as six layers in a `report-es2` build only, every cube it
/// reads. A vertex shader without a cube has neither.
#[test]
fn the_product_takes_both_records_from_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR4 {
        let name = reference(p.name);
        let r = mali_ref::Reference::load(&name);
        let (v, f) = match records(&r.vs, &r.fs) {
            Ok(vf) => vf,
            Err(e) => {
                bad.push(format!("{} ({name}): {e}", p.cases));
                continue;
            }
        };
        match (MaliShader::of(&v), MaliShader::of(&f)) {
            (Some(vr), Some(fr)) if fr.program != 0 && vr.program == fr.program => {
                let want = if LAYERS { vr.cube_samplers } else { 0 };
                if (vr.cube_samplers != 0) != p.vertex_cube || vr.cube_layers != want {
                    bad.push(format!(
                        "{} ({name}): the vertex record's cube_samplers {:#x}, cube_layers {:#x}, not {want:#x}",
                        p.cases, vr.cube_samplers, vr.cube_layers
                    ));
                }
                if fr.cube_layers != 0 {
                    bad.push(format!("{} ({name}): the fragment record reads a cube as layers", p.cases));
                }
            }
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

/// In a `report-es2` build the program's vertex shader, which reads its
/// cube as six layers, is the old path's vertex program for the same
/// shader (its own compile, which the old path makes: the vertex walk's
/// `Nir::cube_layer`), byte for byte, with the same facts. Without
/// `report-es2` both are Mesa's cube look-up, which the test above
/// compares with Mesa.
#[test]
fn in_an_es2_build_the_vertex_program_is_the_old_path_s_six_layer_read() {
    if !LAYERS {
        return;
    }
    let _one = serial();
    let mut bad = Vec::new();
    for p in PRR4.iter().filter(|p| p.vertex_cube) {
        let name = reference(p.name);
        let r = mali_ref::Reference::load(&name);
        let old = match compile(SHC_STAGE_VERTEX, &r.vs) {
            Ok(sh) => {
                let rec = MaliShader::of(&sh).map(|m| (m.program, m.cube_layers));
                let s = mali_ref::stage_of(&sh);
                release(&sh);
                match rec {
                    Some((0, layers)) if layers != 0 => s,
                    other => {
                        bad.push(format!(
                            "{} ({name}): the vertex shader's own record is not the old path's six-layer read: \
                             (program, cube_layers) {other:?}",
                            p.cases
                        ));
                        continue;
                    }
                }
            }
            Err(e) => {
                bad.push(format!("{} ({name}): the old path refuses the vertex shader: {e}", p.cases));
                continue;
            }
        };
        let new = match records(&r.vs, &r.fs) {
            Ok((v, f)) => {
                let s = mali_ref::stage_of(&v);
                release(&v);
                release(&f);
                s
            }
            Err(e) => {
                bad.push(format!("{} ({name}): {e}", p.cases));
                continue;
            }
        };
        if let Some(d) = mali_ref::word_diff("vs", &new.code, &old.code) {
            bad.push(format!("{} ({name}): the path's vertex words, against the old path's:\n{d}", p.cases));
        }
        let facts = |s: &mali_ref::Stage| (s.work_reg_count, s.preload, s.secondary, s.no_psiz);
        if facts(&new) != facts(&old) {
            bad.push(format!(
                "{} ({name}): the vertex facts (work registers, preload, secondary, no_psiz) are {:?}, the old path's {:?}",
                p.cases,
                facts(&new),
                facts(&old)
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The programs of [`LEFT`] stop at their named refusal on the path in the
/// product's scratch; one that compiles moves to [`PRR4`].
#[test]
fn each_left_program_stops_at_its_refusal() {
    let _one = serial();
    let mut bad = Vec::new();
    for (case, n, why) in LEFT {
        let name = reference(n);
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) if e.contains(why) => {}
            Err(e) => bad.push(format!("{case} ({name}): refused for another reason: {e} (not '{why}')")),
            Ok(_) => bad.push(format!("{case} ({name}): compiles in the product's scratch now: move it to PRR4")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The tables name every `deqp_snir_prr4_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snir_prr4_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> =
        PRR4.iter().map(|p| reference(p.name)).chain(LEFT.iter().map(|l| reference(l.1))).collect();
    named.sort();
    assert_eq!(named, on_disk, "PRR4 and LEFT name each deqp_snir_prr4_* reference once");
}
