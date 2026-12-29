// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The online back end's arch-7 link (issue #31625): with the arch-7 GPU
//! set (`mali_codegen::set_arch7_gpu`, the Mali-G31), glLinkProgram compiles
//! both stages with the Bifrost compile into the fragment shader's record
//! (`backend.rs` `arch7_program`, mali/mod.rs `compile_arch7_program`).
//! The GPU is process-wide, so this is a test binary of its own, and its
//! tests run one at a time.
//!
//! - the fragment record carries `MaliShader::arch7`, with the sampler
//!   bindings of the program's fragment stage (a stage's own record, before
//!   the link, carries none);
//! - a second link of the same pair finds the record in the cache;
//! - a program the Bifrost compile refuses fails the link with -ENOTSUP,
//!   and the fragment shader stays the caller's;
//! - a zero list or a blend key on a stage gives `Arch7Variant`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_arch7_link
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::c_char;
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::backend::release;
use yakogl::shaderc::online::codegen::{BackEndError, CompileError};
use yakogl::shaderc::online::mali::{compile_linked_blocks, MaliShader};
use yakogl::shaderc::online::mali_codegen::{set_arch7_gpu, MaliError};
use yakogl::shaderc::online::{store, SHC_ONLINE};
use yakogl::shaderc::{
    declared, ShcAttribMap, ShcShader, SHC_ATTRIB_NO_LOCATION, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX,
};

/// The Mali-G31's GPU_ID.
const G31: u32 = 0x7093_0000;
/// A GPU_ID of another architecture (10): the Bifrost compile refuses every
/// program for it.
const ARCH10: u32 = 0xa867_0000;
const ENOTSUP: i32 = 95;

fn jm_ref(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/panfrost/jm_ref").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Holds the process-wide arch-7 GPU for one test and puts the Valhall code
/// generator back after it.
struct Arch7(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

fn arch7() -> Arch7 {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let g = ONE.lock().unwrap_or_else(|p| p.into_inner());
    set_arch7_gpu(G31);
    Arch7(g)
}

impl Drop for Arch7 {
    fn drop(&mut self) {
        set_arch7_gpu(0);
    }
}

fn text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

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

/// glLinkProgram's steps: the attribute layout, which an arch-7 vertex
/// record leaves to the link (`layout_at_link`), decided here as the GL core
/// decides it with nothing bound (declaration order), and the vertex record
/// at it; the relink for the fragment shader (which an arch-7 GPU answers
/// with 1, the record stays); and the link. The program's records, or the
/// link's return code (the fragment shader released).
fn link(vs_src: &str, fs_src: &str) -> Result<(ShcShader, ShcShader), (i32, String)> {
    let compiled = compile(SHC_STAGE_VERTEX, vs_src);
    let fs = compile(SHC_STAGE_FRAGMENT, fs_src);
    assert!(MaliShader::of(&fs).expect("a record").arch7.is_none(), "no program before the link");
    assert_ne!(compiled.layout_at_link, 0, "the link lays the attributes out");
    let mut map = ShcAttribMap::ZERO;
    let mut location = 0;
    for (e, d) in map.b.iter_mut().zip(declared(&compiled)) {
        *e = *d;
        e.location = SHC_ATTRIB_NO_LOCATION;
        if d.active != 0 {
            e.location = location;
            location += d.columns;
        }
        map.count += 1;
    }
    let z = format!("{vs_src}\0");
    let mut log = [0 as c_char; 1024];
    let mut vs = ShcShader::ZERO;
    let relink = SHC_ONLINE.compile_vs_linked.expect("the back end relinks");
    // SAFETY: a NUL-terminated source, a map, a valid fragment shader, a
    // real output and a log of the size announced.
    let rc = unsafe { relink(z.as_ptr().cast(), &map, &fs, &mut vs, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "the vertex record at the link's locations: {}", text(&log));
    release(&compiled);
    let mut out = ShcShader::ZERO;
    // SAFETY: as above, with no map.
    let rc = unsafe { relink(z.as_ptr().cast(), core::ptr::null(), &fs, &mut out, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 1, "an arch-7 link keeps the vertex record: {}", text(&log));
    let mut fs = fs;
    let l = SHC_ONLINE.link.expect("the back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { l(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        release(&vs);
        release(&fs);
        return Err((rc, text(&log)));
    }
    Ok((vs, fs))
}

#[test]
fn the_fragment_record_carries_the_program_and_its_sampler_bindings() {
    let _g = arch7();
    let (vs, fs) = link(&jm_ref("../tri/pf_tri.vert"), &jm_ref("tex2d.frag")).expect("links");
    let m = MaliShader::of(&fs).expect("a Mali record");
    let p = m.arch7.expect("the program is in the fragment record");
    assert_eq!(p.gpu_id, G31);
    let (bound, cubes) = p.samplers(false);
    assert_eq!((bound.len(), cubes), (1, 0), "tex2d.frag samples one 2D texture");
    assert_eq!(m.samplers, bound, "the record's bindings are the program's");
    assert_eq!(m.sampler, bound.first().copied());
    release(&vs);
    release(&fs);
}

#[test]
fn a_second_link_of_the_same_pair_hits_the_cache() {
    let _g = arch7();
    let (v, f) = (jm_ref("../tri/pf_tri.vert"), jm_ref("../tri/pf_tri.frag"));
    let (vs1, fs1) = link(&v, &f).expect("links");
    let first = MaliShader::of(&fs1).expect("a record") as *const MaliShader<'_>;
    let (vs2, fs2) = link(&v, &f).expect("links again");
    let second = MaliShader::of(&fs2).expect("a record") as *const MaliShader<'_>;
    assert_eq!(first, second, "the program's record is the cached one");
    assert!(MaliShader::of(&fs2).expect("a record").arch7.is_some());
    /* the cached record outlives the first program's release */
    release(&vs1);
    release(&fs1);
    assert!(MaliShader::of(&fs2).expect("a record").arch7.is_some());
    release(&vs2);
    release(&fs2);
}

#[test]
fn a_program_the_bifrost_compile_refuses_fails_the_link_with_enotsup() {
    let _g = arch7();
    /* refused for its GPU, not for a shape the compile may take later */
    set_arch7_gpu(ARCH10);
    let Err((rc, log)) = link(&jm_ref("../tri/pf_tri.vert"), &jm_ref("../tri/pf_tri.frag")) else {
        panic!("the link is refused")
    };
    assert_eq!(rc, -ENOTSUP, "{log}");
    assert!(log.contains("arch-7 compile refused"), "{log}");
}

#[test]
fn a_zero_list_or_a_blend_key_is_an_arch7_variant() {
    let _g = arch7();
    let _k = store::test_keep();
    let mut buf = vec![0u8; 16 << 20];
    let arena = Arena::new(&mut buf);
    let src = jm_ref("../tri/pf_tri.frag");
    let variant = |blend: u32, zero: &[&str]| {
        compile_linked_blocks(SHC_STAGE_FRAGMENT, src.as_bytes(), blend, zero, &arena, store::keep()).map(|_| ())
    };
    let want = Err(CompileError::BackEnd(BackEndError::Mali(MaliError::Arch7Variant)));
    assert_eq!(variant(1, &[]), want);
    assert_eq!(variant(0, &["v_col"]), want);
    assert_eq!(variant(0, &[]), Ok(()), "the plain stage is its reflection");
}
