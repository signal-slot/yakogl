// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 compile at the link, through the back end's entry points
//! (`online::backend`: glCompileShader's `compile`, `compile_vs_linked`,
//! `link`, in the GL core's order), with the arch-7 GPU set on this thread
//! ([`set_arch7_gpu_here`]; the process-wide switch would change every
//! Mali test of the binary running beside). The programs are jm_ref's
//! (tools/mali/panfrost/jm_ref, tools/mali/panfrost/tri).
//!
//! The run is: `cargo test -p yakogl-shaderc-mali --no-default-features
//! --features host-test,gpu-mali,shaderc-online,no-shader-table --lib
//! arch7_link`.

extern crate std;
use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use super::snir::product_bifrost::compile_pair;
use super::tests::linked;
use super::{compile_vs_mapped_blocks, MaliError, MaliShader};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::mali_codegen::{set_arch7_gpu_here, Sources};
use crate::shaderc::online::store;
use crate::shaderc::{ShcAttribBinding, ShcAttribMap, SHC_ATTRIB_NO_DECL};

/// The Mali-G31's GPU_ID (tools/mali/drm_shim_ref.sh --gpu g31).
const G31: u32 = 0x7093_0000;

/// This thread compiles for the G31 until dropped.
struct OnG31(u32);

impl OnG31 {
    fn set() -> OnG31 {
        OnG31(set_arch7_gpu_here(G31))
    }
}

impl Drop for OnG31 {
    fn drop(&mut self) {
        set_arch7_gpu_here(self.0);
    }
}

fn jm_ref(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tools/mali/panfrost").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// What `compile_pair` says of the program: the fragment sampler bindings
/// and the vertex attribute locations.
fn product_of(vs: &str, fs: &str) -> (Vec<u8>, u64, Vec<Option<u8>>) {
    let _k = store::test_keep();
    let mut buf = vec![0u8; 64 << 20];
    let arena = Arena::new(&mut buf);
    let p = compile_pair(Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, G31, &arena)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let kept = p.keep(crate::shaderc::online::store::keep()).expect("kept");
    let (s, c) = kept.samplers(false);
    (s.to_vec(), c, (0..kept.attribute_count()).map(|r| kept.attribute_location(r)).collect())
}

/// pf_tri's and the sampling programs: the link's fragment record holds the
/// arch-7 program, whose sampler bindings and attribute rows are
/// `compile_pair`'s; a second link of the pair finds that record again.
#[test]
fn the_link_compiles_the_program_for_the_gpu_and_caches_it() {
    let _g = OnG31::set();
    for (v, f) in [
        ("tri/pf_tri.vert", "tri/pf_tri.frag"),
        ("jm_ref/gl/uniform_array.vert", "jm_ref/gl/uniform_array.frag"),
        ("tri/pf_tri.vert", "jm_ref/tex2d.frag"),
    ] {
        let (vs, fs) = (jm_ref(v), jm_ref(f));
        let (samplers, cubes, attrs) = product_of(&vs, &fs);
        let first = linked(&vs, &fs).unwrap_or_else(|r| panic!("{v} {f}: {r:?}"));
        let m = MaliShader::of(&first.records[1]).unwrap_or_else(|| panic!("{v} {f}: no Mali record"));
        let p = m.arch7.unwrap_or_else(|| panic!("{v} {f}: the fragment record has no arch-7 program"));
        assert_eq!(p.samplers(false), (&samplers[..], cubes), "{v} {f}: sampler bindings");
        assert_eq!(&m.samplers[..samplers.len()], &samplers[..], "{v} {f}: the record's bindings");
        let rows: Vec<_> = (0..p.attribute_count()).map(|r| p.attribute_location(r)).collect();
        assert_eq!(rows, attrs, "{v} {f}: attribute rows");
        /* the program's vertex record is the front end's reflection: no program */
        assert!(MaliShader::of(&first.records[0]).is_none_or(|m| m.arch7.is_none()), "{v} {f}");
        /* the cache: the second link's fragment record is the first's */
        let second = linked(&vs, &fs).expect("links again");
        let (a, b) = (MaliShader::of(&first.records[1]), MaliShader::of(&second.records[1]));
        assert!(
            core::ptr::eq(a.expect("first"), b.expect("second")),
            "{v} {f}: the second link compiled the program again"
        );
    }
}

/// A program `compile_pair` refuses (jm_ref/uniforms.vert reads a matrix
/// column at a run-time index) fails the link with -ENOTSUP and the
/// refusal's name in the log.
#[test]
fn a_refused_program_fails_the_link_with_its_name() {
    let _g = OnG31::set();
    let (vs, fs) = (jm_ref("jm_ref/uniforms.vert"), jm_ref("jm_ref/uniforms.frag"));
    let r = match linked(&vs, &fs) {
        Ok(_) => panic!("the program links"),
        Err(r) => r,
    };
    assert_eq!(r.rc, -95, "-ENOTSUP: {r:?}");
    assert!(r.log.contains("a select of a run-time index"), "{r:?}");
}

fn map_of(binds: &[(&str, u8)]) -> ShcAttribMap {
    let mut map = ShcAttribMap::ZERO;
    for (d, (n, loc)) in map.b.iter_mut().zip(binds) {
        let mut name = [0 as core::ffi::c_char; 32];
        for (c, b) in name.iter_mut().zip(n.bytes()) {
            *c = b as core::ffi::c_char;
        }
        *d =
            ShcAttribBinding { name, location: *loc, columns: 1, gl_type: 0x1406, active: 1, decl: SHC_ATTRIB_NO_DECL };
    }
    map.count = binds.len() as u8;
    map
}

/// A vertex shader compiled with the link's attribute map takes the
/// arch-7 mapped record: the rows at the map's locations, no code, and a
/// fragment shader's reads (a variant of the stage) refused by name.
#[test]
fn a_mapped_vertex_shader_is_the_arch7_mapped_record() {
    let _g = OnG31::set();
    let _lock = store::test_lock();
    let vs = jm_ref("tri/pf_tri.vert");
    let map = map_of(&[("pos", 3), ("col", 5)]);
    let _k = store::test_keep();
    let mut buf = vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let (sh, _) =
        compile_vs_mapped_blocks(vs.as_bytes(), &map, None, &[], &arena, store::keep()).expect("mapped record");
    let mut at: Vec<u8> = sh.attribs[..sh.num_attribs as usize].iter().map(|a| a.location).collect();
    at.sort();
    assert_eq!(at, [3, 5], "the rows are at the map's locations");
    assert_eq!(sh.usc_dw, 0, "no Valhall code on an arch-7 GPU");
    let e = compile_vs_mapped_blocks(vs.as_bytes(), &map, Some(&[(0, 0xf)]), &[], &arena, store::keep())
        .err()
        .expect("a variant is refused");
    assert!(format!("{e:?}").contains(&format!("{:?}", MaliError::Arch7Variant)), "{e:?}");
}
