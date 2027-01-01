// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Samplers in nested arrays of structures, on the Mali's shader NIR path
//! (feature `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md):
//! dEQP-GLES2 `uniform_api.random.23` and `random.79`, whose look-ups read
//! a sampler member inside two arrays of structures
//! (`u_var0.m3[i].m0[j].m1`, `u_var0.m4[i].m2[j].m2`), stopped in the
//! translation at "a sampler in nested arrays of structures (an array of
//! arrays)", and `random.3`, whose `u_var4.m0[i].m1[j]` is a sampler
//! array inside an array of structures, at "a sampler array in an array
//! of structures (an array of arrays)" (from_ir/tex.rs `member_of`).
//!
//! Mesa's `gl_nir_lower_samplers_as_deref` splits such a member out as
//! `lower@<path>`, an array of arrays over the arrays around it
//! (`samplerCube[4][3]`), whose binding is the opaque index
//! `get_next_index` gave the member: at its first meeting it reserves one
//! index for every element of the arrays around it and of its own, and
//! each element then takes the next ones, the outer array's element
//! first (gl_nir_link_uniforms.c:797-829). `nir_lower_samplers` folds a
//! constant chain to `binding + i * 3 + j` (nir_lower_samplers.c:28-111,
//! `glsl_get_aoa_size` of each level). The translation's split variable
//! is one array over the front end's rows of the member, in their order
//! (the outer element first, a row's own elements after it), so element
//! `i * 3 + j` is the same sampler at the same index; the refusals are
//! lifted, and lower_samplers.rs `struct_sampler_index` already numbers
//! the member's first index as `get_next_index` does.
//!
//! random.3's `u_var1`, `u_var3` and `u_var4` are each a structure of
//! samplers and values whose values the stage reads: their variables
//! stand among the block's uniforms in the source's order, which is the
//! order Mesa numbers them in, so a look-up of `u_var1.m1[0]` (declared
//! before `u_var3`) is no longer refused as "a look-up of a sampler
//! declared before a structure holding samplers and values" (from_ir/tex.rs
//! `struct_holder_first`); a plain sampler declared before such a
//! structure still is (tests/mali_snir_sampler_instruct.rs).
//!
//! `sampler_aoa_random_<n>_looks` are the harvest's programs
//! (DEQP_ES2_PROGRAMS f1cdeb76143e77ff, 1865261da876bdc5, 65f8449680efb41d)
//! with every declaration and every look-up kept and, of the value reads,
//! the first of each uniform only. The whole programs now pass the
//! translation and stop later, in the pass pipeline, which this change
//! does not touch: random.23 and random.79 on the scratch arena,
//! random.3's vertex stage at the vectorizer's table of 256 accesses of a
//! block (tests/mali_snir_struct_uniform.rs and mali_snir_uapi_random.rs
//! pin that stop for the slice's references; random.3's fragment stage is
//! Mesa's words). `sampler_aoa_cut` is the two lifted shapes alone: a
//! sampler member inside two arrays of structures and a sampler array
//! inside an array of structures, each array a uniform's own (`u_o[2]`,
//! `u_a[2]`), read at every element.
//!
//! `sampler_aoa_resized` is a sampler array inside an array of structures
//! holding values too, `u[3]` read up to `u[1]`: `update_array_sizes`
//! resizes Mesa's structure array to 2, and the split variable is
//! `sampler2D[2][2]`, indices 0-3. link_uniforms.rs gave the translation's
//! split variable the structure array's new length (2) instead of its
//! elements over the new length (4), so `u[1].t[0]` and `u[1].t[1]` were
//! clamped to element 1; `resize_split` keeps `len * inner` now.
//!
//! The references are Mesa 26.2.1's words on the G610 drm-shim, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim --zero-uniforms`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_snir_sampler_aoa
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]

mod mali_ref;

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::fau::FauWord;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// Programs that compile through the path to Mesa's words.
const EQUAL: &[&str] = &[
    "sampler_aoa_random_3_looks",
    "sampler_aoa_random_23_looks",
    "sampler_aoa_random_79_looks",
    "sampler_aoa_cut",
    "sampler_aoa_resized",
];

fn testdata(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_sampler_aoa").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The value after `"key":` in `s`.
fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":");
    s.find(&k).map(|i| s[i + k.len()..].trim_start())
}

/// The array of hex strings (or `null`s) after `"key":` in `s`.
fn hex_list(s: &str, key: &str) -> Option<Vec<Option<u64>>> {
    let w = after(s, key)?;
    let end = w.find(']')?;
    Some(
        w[1..end]
            .split(',')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(|x| u64::from_str_radix(x.trim_matches('"'), 16).ok())
            .collect(),
    )
}

/// The words of region `name` of a reference.
fn region_words(json: &str, name: &str) -> Option<Vec<u64>> {
    let r = after(json, name)?;
    Some(hex_list(r, "words")?.into_iter().flatten().collect())
}

/// The FAU words of region `name` of a reference (`None`: a word the
/// driver fills).
fn region_fau(json: &str, name: &str) -> Option<Vec<Option<u64>>> {
    hex_list(after(json, name)?, "fau")
}

fn trim(w: &[u64]) -> Vec<u64> {
    let mut v = w.to_vec();
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

/// The program through the path: both stages, or the refusal.
fn compiled(vs: &str, fs: &str) -> Result<(Vec<u64>, Vec<u64>), String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => Ok((p.vs.code.to_vec(), p.fs.code.to_vec())),
        Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => Err(format!("{e:?}")),
    }
}

/// The differences of the path's words from Mesa's: the vertex shader's
/// position then varying program (the varying one at the reference's
/// `secondary_offset`, in bytes), the fragment shader's.
fn differences(name: &str, vs: &[u64], fs: &[u64]) -> Vec<String> {
    let json = testdata(&format!("{name}.expect.json"));
    let mut want_vs = region_words(&json, "vs.position").expect("the reference has vs.position");
    if let Some(var) = region_words(&json, "vs.varying") {
        let off = after(&json, "secondary_offset")
            .and_then(|t| t.split(',').next()?.trim().parse::<usize>().ok())
            .expect("a reference with a varying program has its secondary_offset");
        want_vs.resize(off / 8, 0);
        want_vs.extend(var);
    }
    let want_fs = region_words(&json, "fs.fragment").expect("the reference has fs.fragment");
    let layered = mali_ref::layered_vertex_cube(&reference(name));
    let mut d: Vec<String> = if layered { mali_ref::unlayered(vs).into_iter().collect() } else { Vec::new() };
    for (stage, ours, theirs) in [("vertex", trim(vs), trim(&want_vs)), ("fragment", trim(fs), trim(&want_fs))] {
        if ours != theirs && !(layered && stage == "vertex") {
            let at = ours.iter().zip(&theirs).position(|(a, b)| a != b).unwrap_or(ours.len().min(theirs.len()));
            d.push(format!(
                "{name} {stage}: {} words ours, {} Mesa's; first difference at word {at}: {:x?} ours, {:x?} Mesa's",
                ours.len(),
                theirs.len(),
                ours.get(at),
                theirs.get(at)
            ));
        }
    }
    d
}

/// The fixture `name` as `mali_ref`'s reference, for its rule of a vertex
/// cube (`mali_ref::layered_vertex_cube`).
fn reference(name: &str) -> mali_ref::Reference {
    let read = |ext: &str| testdata(&format!("{name}.{ext}"));
    let (vs, fs, json) = (read("vert"), read("frag"), read("expect.json"));
    mali_ref::Reference { name: name.to_string(), vs, fs, json, uniform_values: false }
}

fn pair(name: &str) -> (String, String) {
    (testdata(&format!("{name}.vert")), testdata(&format!("{name}.frag")))
}

#[test]
fn samplers_in_nested_arrays_of_structures_give_mesa_s_words() {
    let mut bad = Vec::new();
    for &name in EQUAL {
        let (vs, fs) = pair(name);
        match compiled(&vs, &fs) {
            Ok((v, f)) => bad.extend(differences(name, &v, &f)),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile` (tests/mali_snir_sampler_instruct.rs).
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

/// The differences of the path's promoted constants from Mesa's FAU words
/// of region `region`: each `Constant` of ours is Mesa's word there (the
/// uniforms are 0 in the reference's draw), among them the look-ups'
/// texture descriptors at Mesa's indices, and the tables are as long.
fn fau_differences(name: &str, region: &str, json: &str, ours: &[FauWord]) -> Vec<String> {
    let theirs = region_fau(json, region).expect("the reference has the region's FAU words");
    let mut d = Vec::new();
    if ours.len().next_multiple_of(2) != theirs.len().next_multiple_of(2) {
        d.push(format!("{name} {region}: {} FAU words ours, {} Mesa's", ours.len(), theirs.len()));
    }
    for (i, w) in ours.iter().enumerate() {
        if let FauWord::Constant(c) = *w {
            if theirs.get(i).copied().flatten() != Some(u64::from(c)) {
                d.push(format!("{name} {region}: FAU word {i} ours {c:08x}, Mesa's {:x?}", theirs.get(i)));
            }
        }
    }
    d
}

/// The records of each program through the driver's entry points: one
/// shader NIR program, and promoted constants that are Mesa's FAU words,
/// the texture descriptors of every index included (the descriptor word
/// `0x2000_1800 + k * 0x1_0001` of index k: a member of nested arrays at
/// its `get_next_index` index).
#[test]
fn the_records_hold_mesa_s_texture_descriptors() {
    let mut d = Vec::new();
    for &name in EQUAL {
        let (vs_src, fs_src) = pair(name);
        let vs = compile(SHC_STAGE_VERTEX, &vs_src);
        let fs = compile(SHC_STAGE_FRAGMENT, &fs_src);
        let (v, f) = link(&vs_src, vs, fs);
        let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
        assert_ne!(fr.program, 0, "{name}: the shader NIR path's program");
        assert_eq!(vr.program, fr.program, "{name}: one program");
        let json = testdata(&format!("{name}.expect.json"));
        let mut regions = vec![("vs.position", vr.fau), ("fs.fragment", fr.fau)];
        if region_fau(&json, "vs.varying").is_some() {
            regions.push(("vs.varying", vr.fau));
        }
        for (region, fau) in regions {
            if mali_ref::layered_vertex_cube(&reference(name)) && region != "fs.fragment" {
                continue;
            }
            d.extend(fau_differences(name, region, &json, fau));
        }
        release(&v);
        release(&f);
    }
    assert!(d.is_empty(), "{}", d.join("\n"));
}
