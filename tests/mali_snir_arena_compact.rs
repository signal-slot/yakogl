// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the shader's packer itself costs in the scratch, and the variable
//! table it leaves (feature `mali-shader-nir`, issue #11251, plan #630 item
//! arena-compact).
//!
//! Each stage of dEQP-GLES2 `uniform_api.random.3`, `.23` and `.79` (their
//! sources under tools/mali/testdata/deqp_snir_scratch_r<n>.{vert,frag})
//! is brought to the `ssa` point by the steps of snir/product.rs
//! `at_ssa_owned`: the translation, the pack, `nir_lower_vars_to_ssa`,
//! `nir_remove_dead_variables`, the sweep and the pack. The translation
//! here is `from_ir::shader_of`, not the product's `shader_of_owned`, so
//! both front-end modules stay under the shader; the packs move the shader
//! alone, as the product's do. Two things are bounded on every stage:
//!
//! - [`LIST`]: what the pack after the translation adds on top of what the
//!   translation left, which is the packer's list of what moves. The
//!   arena's peak is started again before the pack (`Arena::restart_peak`).
//!   The list once had an entry for every variable and structure name. It
//!   has one for every chunk of a table that grows in chunks
//!   (`arena::ChunkVec`): 48 bytes for a chunk of 1,024 bytes (the
//!   load_consts' values) to 14,336 (the sources).
//! - [`VARS`]: the variable table after the `ssa` point's sweep. The
//!   variables `nir_remove_dead_variables` took out once stayed in it.
//!
//! A second test holds which removed variables the sweep must keep: one an
//! instruction names, and a split sampler variable, whose indices the link
//! counts. The variables that stay are the ones with a mode, in the order they had.
//! The arena is 256 MiB, so that a run the product's scratch cannot hold is
//! measured too. The bounds are the measures of the change that set them
//! plus a small margin; that commit's message names the bytes before and
//! after. They are bounds on memory, not counts.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_arena_compact -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ast::Precision;
use yakogl::shaderc::online::mali::snir::{
    from_ir, lower_samplers, lower_vars_to_ssa, mode, remove_dead_variables, BaseType, Builder, Kind, Shader, Stage,
    Type, Var, VarId,
};
use yakogl::shaderc::online::{codegen, reflect, sema};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The most the pack after the translation may add, in bytes, on any stage.
const LIST: usize = 23_300;

/// The most the variable table may hold after the `ssa` point, in bytes, on
/// any stage.
const VARS: usize = 3_200;

/// The mediump and lowp uniforms of a stage (snir/product.rs `Fp16`).
fn fp16_names(stage: sema::Stage, src: &str) -> Vec<String> {
    let mut buf = vec![0u8; 16 << 20];
    let a = Arena::new(&mut buf);
    let src = a.alloc_str(src).unwrap();
    let d = reflect::interface(&a, stage, src).unwrap_or_else(|_| panic!("the interface of a stage"));
    d.uniforms
        .iter()
        .filter(|u| matches!(u.precision, Precision::Medium | Precision::Low))
        .map(|u| u.name.to_string())
        .collect()
}

/// The variables of `sh` that are in one of its lists: mode, name, location.
fn listed(sh: &Shader) -> Vec<(u32, String, i32)> {
    let vars = (0..sh.num_vars()).map(|v| sh.var(VarId(v)));
    vars.filter(|v| v.mode != 0).map(|v| (v.mode, v.name.to_string(), v.location)).collect()
}

/// One stage's measure, in bytes.
struct Measure {
    /// What the pack after the translation added.
    list: usize,
    /// The variable table after the translation, and after the `ssa` point.
    translated: usize,
    vars: usize,
}

/// Stage `stage` of the pair (`vs`, `fs`) through the `ssa` point.
fn measure(stage: u32, vs: &str, fs: &str) -> Measure {
    let mut buf = vec![0u8; 256 << 20];
    let a = Arena::new(&mut buf);
    let vm = codegen::lower_source_nir(SHC_STAGE_VERTEX, vs.as_bytes(), &[], &a).expect("the vertex stage").module;
    let fm = codegen::lower_source_nir(SHC_STAGE_FRAGMENT, fs.as_bytes(), &[], &a).expect("the fragment stage").module;
    let (m, partner, names) = if stage == SHC_STAGE_VERTEX {
        (&vm, &fm, fp16_names(sema::Stage::Vertex, vs))
    } else {
        (&fm, &vm, fp16_names(sema::Stage::Fragment, fs))
    };
    let fp16 = |n: &str| names.iter().any(|x| x == n);
    let table = |sh: &Shader| sh.num_vars() as usize * size_of::<Var>();
    let mark = a.used();
    let mut sh = from_ir::shader_of(m, Some(partner), &fp16, &a).unwrap_or_else(|e| panic!("translation: {e:?}"));
    let before = listed(&sh);
    a.restart_peak();
    let held = a.peak();
    // SAFETY: shader_of returns the shader alone: nothing else it allocated
    // from `mark` on is read again.
    unsafe { sh.compact(mark) }.expect("the shader packs");
    let list = a.peak() - held;
    assert!(listed(&sh) == before, "the pack changed a variable");
    let translated = table(&sh);

    let mark = sh.compact_mark();
    lower_vars_to_ssa::lower_vars_to_ssa(&mut sh).unwrap_or_else(|e| panic!("nir_lower_vars_to_ssa: {e:?}"));
    remove_dead_variables::remove_dead_variables(&mut sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)
        .unwrap_or_else(|e| panic!("nir_remove_dead_variables: {e:?}"));
    let before = listed(&sh);
    sh.sweep_dead();
    // SAFETY: the two passes return no data of their own.
    unsafe { sh.compact(mark) }.expect("the shader packs");
    assert!(listed(&sh) == before, "the sweep or the pack changed a variable that stays");
    Measure { list, translated, vars: table(&sh) }
}

fn read(name: &str, ext: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.{ext}"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_packer_lists_what_moves_and_the_sweep_drops_dead_variables() {
    let mut over = Vec::new();
    for name in ["deqp_snir_scratch_r3", "deqp_snir_scratch_r23", "deqp_snir_scratch_r79"] {
        let (vs, fs) = (read(name, "vert"), read(name, "frag"));
        for (stage, label) in [(SHC_STAGE_VERTEX, "vertex"), (SHC_STAGE_FRAGMENT, "fragment")] {
            let m = measure(stage, &vs, &fs);
            println!(
                "{name} {label}: the pack added {} bytes; the variables held {} bytes translated, {} at the ssa point",
                m.list, m.translated, m.vars
            );
            if m.list > LIST {
                over.push(format!("{name} {label}: the pack added {} bytes, more than {LIST}", m.list));
            }
            if m.vars > VARS {
                over.push(format!("{name} {label}: the variable table holds {} bytes, more than {VARS}", m.vars));
            }
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}

#[test]
fn the_sweep_keeps_the_removed_variables_something_reads() {
    let mut buf = vec![0u8; 1 << 16];
    let a = Arena::new(&mut buf);
    let split = a.alloc_str(&format!("{}s.tex", lower_samplers::SPLIT_PREFIX)).unwrap();
    let mut sh = Shader::new(&a, Stage::Fragment).unwrap();
    let mark = a.used();
    let mut make = |name: &str, mode: u32| {
        let name = a.alloc_str(name).unwrap();
        let var = Var {
            mode,
            ty: Type::vec(BaseType::Float, 4),
            precision: 1,
            location: 0,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name,
        };
        sh.var_create(var).unwrap()
    };
    let gone = make("gone", mode::FUNCTION_TEMP);
    let named = make("named", mode::FUNCTION_TEMP);
    let sampler = make(split, mode::UNIFORM);
    let also_gone = make("also gone", mode::SHADER_TEMP);
    let out = make("gl_FragColor", mode::SHADER_OUT);
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    b.deref_var(out).unwrap();
    b.deref_var(named).unwrap();
    for v in [gone, named, sampler, also_gone] {
        sh.var_remove(v);
    }
    assert!(sh.sweep_dead(), "the shader sweeps");
    // SAFETY: above `mark` only the shader is read again.
    unsafe { sh.compact(mark) }.expect("the shader packs");
    let names: Vec<&str> = (0..sh.num_vars()).map(|v| sh.var(VarId(v)).name).collect();
    assert_eq!(names, ["named", split, "gl_FragColor"]);
    let start = sh.start_block();
    let derefs = sh.block_instrs(start).filter_map(|i| match sh.instr(i).kind {
        Kind::Deref(d) => Some(sh.var(d.var).name),
        _ => None,
    });
    assert_eq!(derefs.collect::<Vec<_>>(), ["gl_FragColor", "named"]);
}
