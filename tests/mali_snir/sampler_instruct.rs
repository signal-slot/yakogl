// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Samplers held inside a structure uniform beside its values, on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md): dEQP-GLES2 `uniform_api.random.72`,
//! whose `u_var2` is a structure of values with a `sampler2D` field
//! (`m0`, unread) and a nested structure's `sampler2D` field (`m2.m1`,
//! read), stopped in the translation at "a structure holding a sampler and
//! a value of the uniform block" (from_ir/tex.rs).
//!
//! Mesa's variable is the whole structure, sampler fields included
//! (glsl_to_nir.cpp:442-447); a sampler field takes no word of the block
//! (`glsl_count_dword_slots`), and `gl_nir_link_uniforms` gives the
//! structure's samplers their indices where it stands among the uniforms,
//! field by field, read or not (`get_next_index`,
//! gl_nir_link_uniforms.c:797-829): `u_var2.m0` 0, `u_var2.m2.m1` 1,
//! `u_var3` 2. `gl_nir_lower_samplers_as_deref` then splits the read one
//! out as `lower@u_var2.m2.m1`, whose binding is its member's index. The
//! translation now keeps the sampler fields in the structure's type
//! (from_ir/struct_uniforms.rs `member_type`), `opaque_indices`
//! (nir/lower_samplers.rs) numbers them in the walk of the type as
//! `get_next_index` does and gives a split variable its member's index,
//! and the product's descriptor list holds the index nothing reads as the
//! old path does (snir/product.rs `Samplers::of`: the next read index's
//! binding). Refused by name: an array of such structures, which
//! `update_array_sizes` may shrink.
//!
//! `sampler_instruct_72` and `_94` are the harvest's programs (the
//! DEQP_ES2_PROGRAMS programs 9c2ec0d9d70dd563 and f2c8b7c518725481).
//! Both now stop later, at the uniform block's layout
//! ([`AT_THE_LAYOUT`]): only `u_var0[2]` of `u_var0[4]` is read, so
//! `update_array_sizes` shrinks it to three elements and the next uniform
//! starts a word earlier than the layout's push of the declared array
//! (mali/select.rs `UboLayout::from_loads`, snir/select.rs `ubo_layout`).
//! 94 holds no sampler in a structure; it stopped at that layout before
//! this change too. `sampler_instruct_72_whole` is 72 reading `u_var0[3]`
//! and `u_var2.m3[2]` instead (no array shrinks; its comments are the
//! original's): Mesa's words and promoted constants (the texture
//! descriptors 1 and 2 are FAU words) in both stages, and the descriptor
//! list Mesa's indices give.
//!
//! The references are Mesa 26.2.1's words on the G610 drm-shim, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim --zero-uniforms`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sampler_instruct
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

use core::ffi::c_char;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::mali::fau::FauWord;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// Programs that compile through the path to Mesa's words.
const EQUAL: &[&str] = &["sampler_instruct_72_whole"];

/// The harvest's programs, which stop at the uniform block's layout.
const AT_THE_LAYOUT: &[&str] = &["sampler_instruct_72", "sampler_instruct_94"];

/// The refusal [`AT_THE_LAYOUT`] stop at (`MaliError::UniformType` of
/// `UboLayout::from_loads`: a uniform at a word the push of the one
/// before it already took).
const LAYOUT: &str = "a uniform other than a float, vec2, vec3, vec4 or mat4 is not lowered yet";

/// The refusal this work lifts.
const LIFTED: &str = "a structure holding a sampler and a value of the uniform block";

fn testdata(name: &str) -> String {
    let p =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_sampler_instruct").join(name);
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

/// The program through the path: both stages, or the refusal. The keep
/// arena under the process-wide test lock (the modules of tests/mali_snir/
/// are one process).
fn compiled(vs: &str, fs: &str) -> Result<(Vec<u64>, Vec<u64>), String> {
    let _keep = yakogl::shaderc::online::store::test_keep();
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(p) => Ok((p.vs.code.to_vec(), p.fs.code.to_vec())),
        Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => Err(format!("{e:?}")),
    }
}

/// The differences of the path's promoted constants from Mesa's FAU words
/// of region `region`: each `Constant` of ours is Mesa's word there (the
/// uniforms are 0 in the reference's draw and the driver's own words are
/// compared by the other tests), and the tables are as long.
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
    let mut d = Vec::new();
    for (stage, ours, theirs) in [("vertex", trim(vs), trim(&want_vs)), ("fragment", trim(fs), trim(&want_fs))] {
        if ours != theirs {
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

fn pair(name: &str) -> (String, String) {
    (testdata(&format!("{name}.vert")), testdata(&format!("{name}.frag")))
}

#[test]
fn a_sampler_inside_a_structure_uniform_is_linked_to_mesa_s_words() {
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

/// The harvest's programs pass the translation's sampler site and stop at
/// the layout of a shrunk uniform array (this file's head); a program that
/// compiles gives Mesa's words.
#[test]
fn the_harvest_s_programs_stop_only_at_the_layout() {
    for &name in AT_THE_LAYOUT {
        let (vs, fs) = pair(name);
        match compiled(&vs, &fs) {
            Ok((v, f)) => {
                let d = differences(name, &v, &f);
                assert!(d.is_empty(), "{}", d.join("\n"));
            }
            Err(e) => {
                assert!(!e.contains(LIFTED), "{name}: {e}");
                assert!(e.contains(LAYOUT), "{name}: a stop other than the layout's: {e}");
            }
        }
    }
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

/// One stage through `SHC_ONLINE.compile` (tests/mali_snir_sampler_struct.rs).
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

/// glLinkProgram's two steps (tests/mali_snir_sampler_struct.rs): the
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

/// Both records of `sampler_instruct_72_whole` list Mesa's indices: 0 is
/// `u_var2.m0`, which no look-up reads (it names the binding of index 1,
/// the old path's rule), 1 `u_var2.m2.m1` (the reflection's unit 1), 2
/// `u_var3` (unit 2, a cube map); and their promoted constants are Mesa's
/// FAU words, among them the look-ups' texture descriptors at those
/// indices (the vertex stage's position and varying programs share the
/// stage's table).
#[test]
fn the_records_publish_mesa_s_descriptor_order() {
    /* the records are the back end's cache: no other module's compile or
     * forget_compiled between the compile and the releases */
    let _one = yakogl::shaderc::online::store::test_lock();
    let (vs_src, fs_src) = pair("sampler_instruct_72_whole");
    let vs = compile(SHC_STAGE_VERTEX, &vs_src);
    let fs = compile(SHC_STAGE_FRAGMENT, &fs_src);
    let (v, f) = link(&vs_src, vs, fs);
    let (vr, fr) = (MaliShader::of(&v).expect("a record"), MaliShader::of(&f).expect("a record"));
    assert_ne!(fr.program, 0, "the shader NIR path's program");
    assert_eq!(vr.program, fr.program, "one program");
    for (stage, r) in [("vertex", &vr), ("fragment", &fr)] {
        assert_eq!((r.samplers.to_vec(), r.sampler, r.cube_samplers), (vec![1, 1, 2], Some(1), 0b100), "{stage}");
    }
    let json = testdata("sampler_instruct_72_whole.expect.json");
    let mut d = Vec::new();
    for (region, fau) in [("vs.position", vr.fau), ("vs.varying", vr.fau), ("fs.fragment", fr.fau)] {
        d.extend(fau_differences("sampler_instruct_72_whole", region, &json, fau));
    }
    assert!(d.is_empty(), "{}", d.join("\n"));
    /* the texture descriptor words of indices 1 and 2 (Mesa's FAU words) */
    for (stage, r) in [("vertex", &vr), ("fragment", &fr)] {
        for want in [0x2001_1801u32, 0x2002_1802] {
            assert!(r.fau.iter().any(|w| matches!(*w, FauWord::Constant(c) if c == want)), "{stage}: {want:08x}");
        }
    }
    release(&v);
    release(&f);
}

/// A sampler declared before a structure of samplers and values, both read:
/// Mesa numbers the sampler first (the source's order); the path's `live`
/// ordering in `Tx::declare_samplers` does the same, so the shape compiles
/// (it was refused before, as "a look-up of a sampler declared before a
/// structure holding samplers and values"). The numbers are the texture
/// descriptors' (the FAU words), not the instruction words, so this holds
/// that both orders compile.
#[test]
fn a_sampler_before_a_structure_of_samplers_and_values_compiles() {
    let vs = "attribute highp vec4 a_position;\nvoid main (void) { gl_Position = a_position; }\n";
    let body =
        "void main (void) { gl_FragColor = texture2D(u_first, vec2(0.0)) + texture2D(u_s.t, vec2(0.0)) * u_s.a; }\n";
    let head = "precision mediump float;\nstruct S { float a; sampler2D t; };\n";
    let before = format!("{head}uniform sampler2D u_first;\nuniform S u_s;\n{body}");
    let after = format!("{head}uniform S u_s;\nuniform sampler2D u_first;\n{body}");
    for (what, fs) in [("sampler first", &before), ("structure first", &after)] {
        if let Err(e) = compiled(vs, fs) {
            panic!("{what}: refused: {e}");
        }
    }
}
