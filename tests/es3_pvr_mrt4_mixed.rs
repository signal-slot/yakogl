// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The four-slot mixed key on the PowerVR (plan #325 item mrt4-key,
//! inv-mrt4-budget steps 1a and 1b). Every four-target dEQP
//! `fragment_out.random` case mixes an integer colour target with another
//! kind. The bit-25 mixed key (`yakogl::target_key::shc_blend_key_mixed`,
//! docs/notes/pvr-int-mixed-targets.md section 2.2) used to carry three draw
//! buffers. It now carries four. Slot 3 sits at [26:30], the room section
//! 2.3 kept for it, so the key is still a `u32` and needs no change to the
//! shader record's ABI.
//!
//! What is checked, for three RGBA8 targets plus an integer target 3:
//!
//! - the key holds four slots, decodes back to the list and leaves every
//!   three-target key's value as it was;
//! - the GL core builds that key from the framebuffer's draw buffers
//!   (`gl::target_keys::draw_mixed_key`, which `draw::current_blend_key`
//!   returns for a draw into several targets);
//! - the compiler's record of a fragment shader compiled under it carries
//!   the key and spans the four output registers (`chain::compile_fragment_for`,
//!   the entry the online `blend_variant` takes);
//! - the PowerVR back end builds the same key from the draw
//!   (`pvr::target_keys::draw_mixed_key`) and accepts the draw under that
//!   record (`pvr::backend::int_targets_drawn`);
//! - a four-target mix past the pixel's four output registers has a key
//!   since the budget lift (inv-mrt4-budget step 4, plan #325 item
//!   mrt4-budget-lift): its layout spills the last targets to tile buffers,
//!   and the back end accepts a draw under a record of that layout;
//! - for such a list (dEQP `fragment_out.random.21`, `.29`, `.41`, `.56`,
//!   `.72`, `.90` and a float-class mix) the compiler stores every target
//!   past the registers to its own tile buffer as its own format's dwords,
//!   in the layout `pvr::mrt_layout::layout` gives (`eot4_tb`, `eot4_tb2`,
//!   `eot4_tb3`; plan #325 item mrt4-mix-backend, step 2), and so does the
//!   program compiled under the list's mixed key.
//!
//! The whole draw (glDrawArrays to four PBE states) is
//! `es3_mrt4_formats_pvr::integer_attachment_3_beside_rgba8_draws`.
//! HOST-ONLY: no pixels.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_mrt4_mixed
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::c_void;

use yakogl::backend::{self, *};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glCheckFramebufferStatus, glDrawBuffers, glFramebufferRenderbuffer,
    glGenFramebuffers, glGenRenderbuffers, glRenderbufferStorage,
};
use yakogl::gl::state::glGetError;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::pvr::backend::int_targets_drawn;
use yakogl::pvr::target_keys::{draw_mixed_key, draw_spilled_slots, draw_target_keys, REFUSE_NOT_A_MIX};
use yakogl::shaderc::online::powervr::chain::{compile_fragment_for, mixed_key_targets, TargetPack};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{ShcIntRt, ShcShader, SHC_RT_RGBA8};
use yakogl::target_key::*;

/* ---- the keys --------------------------------------------------------------- */

fn tk(fmt: u8) -> u32 {
    gles_surf_target_key(fmt).expect("a per-target key")
}

/// RGBA8 on draw buffers 0-2, `int` on 3.
fn list(int: u8) -> [u32; 4] {
    [tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888), tk(int)]
}

/// The integer formats that take one output register, so three RGBA8
/// targets beside them fit the pixel's four.
const ONE_DWORD_INTS: [u8; 13] = [
    GLES_SURF_R8I,
    GLES_SURF_R8UI,
    GLES_SURF_R16I,
    GLES_SURF_R16UI,
    GLES_SURF_R32I,
    GLES_SURF_R32UI,
    GLES_SURF_RG8I,
    GLES_SURF_RG8UI,
    GLES_SURF_RG16I,
    GLES_SURF_RG16UI,
    GLES_SURF_RGBA8I,
    GLES_SURF_RGBA8UI,
    GLES_SURF_RGB10_A2UI,
];

#[test]
fn integer_beside_three_rgba8_is_a_four_slot_key() {
    for f in ONE_DWORD_INTS {
        let l = list(f);
        let key = shc_blend_key_mixed(&l).unwrap_or_else(|| panic!("format {f}: no key"));
        assert!(shc_blend_key_is_mixed(key), "format {f}");
        assert_eq!(shc_blend_key_mixed_targets(key), Some((l, 4)), "format {f}");
        /* slot 3 at [26:30], [0:9] clear, the tag, bit 31 clear */
        assert_ne!((key >> shc_mixed_slot_shift(3)) & 0x1f, 0, "format {f}: slot 3");
        assert_eq!(key & 0x3ff, 0, "format {f}");
        assert_eq!(key & SHC_BLEND_KEY_MIXED_TAG, SHC_BLEND_KEY_MIXED_TAG, "format {f}");
        assert_eq!(key >> 31, 0, "format {f}");
        /* in order, one register each */
        assert_eq!(shc_mixed_out_layout(&l), Some(([0, 1, 2, 3], 4)), "format {f}");
    }
    /* the worked R8UI key: three RGBA8 slots (0x10) and R8UI's code */
    let r8ui = (tk(GLES_SURF_R8UI) >> 5) & 0x1f;
    assert_eq!(
        shc_blend_key_mixed(&list(GLES_SURF_R8UI)),
        Some(SHC_BLEND_KEY_MIXED_TAG | 0x10 << 10 | 0x10 << 15 | 0x10 << 20 | r8ui << 26)
    );
    /* the compiler decodes four targets, integer last */
    let key = shc_blend_key_mixed(&list(GLES_SURF_R32UI)).unwrap();
    let (t, n) = mixed_key_targets(key).expect("the compiler's list");
    assert_eq!(n, 4);
    assert_eq!(t[..3], [TargetPack::Class(SHC_RT_RGBA8); 3]);
    assert_eq!(t[3], TargetPack::Int(ShcIntRt { channels: 1, bits: 32, signed: false }));
}

/// A three-target key keeps its value: slot 3 empty is [26:30] clear.
#[test]
fn three_target_keys_are_unchanged() {
    let m = shc_blend_key_mixed(&[tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R32I), tk(GLES_SURF_RGBA16F)]);
    assert_eq!(m, Some(0x034C_C000));
    assert_eq!(shc_blend_key_mixed(&[tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R32UI)]), Some(0x0204_C000));
}

/// Past the four registers a four-target list has a key since the budget
/// lift: its layout spills the last target(s), and the back end takes the
/// same key and marks the same slots spilled. With no program it refuses
/// the draw as any mix (`REFUSE_NOT_A_MIX`), no longer as past the
/// registers.
#[test]
fn four_targets_past_the_registers_have_a_spilling_key() {
    let over = [tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R32UI), tk(GLES_SURF_RGBA16F)];
    assert_eq!(shc_mixed_layout(&over), Some(ShcMixedLayout { start: [0, 1, 2, 0], span: 3, spilled: 1 }));
    let key = shc_blend_key_mixed(&over).expect("a key");
    assert_eq!(shc_blend_key_mixed_targets(key), Some((over, 4)));
    let wide = [tk(GLES_SURF_RGBA32UI), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R8UI), tk(GLES_SURF_RGBA8888)];
    assert_eq!(shc_mixed_layout(&wide).map(|l| l.spilled_slots(4)), Some(0b1110));
    assert!(shc_blend_key_mixed(&wide).is_some());
    /* the back end's key and spilled slots */
    let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_R32UI, GLES_SURF_RGBA16F]);
    assert_eq!(draw_mixed_key(&d), Ok(key));
    assert_eq!(draw_spilled_slots(&d), 0b1000);
    assert_eq!(int_targets_drawn(&d, None), Err(REFUSE_NOT_A_MIX));
    let fs = ShcShader { blend_key: key, num_outputs: 3, num_tile_buffers: 1, ..ShcShader::ZERO };
    assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()));
    let short = ShcShader { num_tile_buffers: 0, ..fs };
    assert_eq!(int_targets_drawn(&d, Some(&short)), Err(REFUSE_NOT_A_MIX), "a record that stores no tile buffer");
}

/* ---- the back end ----------------------------------------------------------- */

fn draw(fmts: &[u8]) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = 0x1000;
    d.target_format = fmts[0];
    d.target_w = 64;
    d.target_h = 64;
    d.num_targets = fmts.len() as u8;
    d.color_write = true;
    d.color_mask = 0xf;
    for (i, &f) in fmts.iter().enumerate() {
        d.targets[i] = GlesDrawTarget { gpu: 0x1000 * (i as u64 + 1), w: 64, h: 64, format: f, out_shift: 0 };
    }
    d
}

/* ---- the compiler's record -------------------------------------------------- */

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Three float outputs and an integer output 3 of `sign` ("u" or "i").
fn four_outputs(sign: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\n\
         layout(location = 0) out vec4 o0;\n\
         layout(location = 1) out vec4 o1;\n\
         layout(location = 2) out vec4 o2;\n\
         layout(location = 3) out highp {sign}vec4 o3;\n\
         void main() {{ o0 = vec4(1.0, 0.0, 0.0, 1.0); o1 = vec4(0.0, 1.0, 0.0, 1.0); \
         o2 = vec4(0.0, 0.0, 1.0, 1.0); o3 = {sign}vec4(7, 8, 9, 10); }}\n"
    )
}

/// The record's `blend_key`, `num_outputs` and `num_tile_buffers` of
/// `src` compiled under `key`, or the refusal.
fn compile(src: &str, key: u32) -> Result<(u32, u8, u8), String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("front end: {}", e.msg))?;
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).map_err(|e| format!("chain: {e:?}"))?;
        Ok((rec.blend_key, rec.num_outputs, rec.num_tile_buffers))
    })
    .expect("scratch")
}

/// The variant of the four-slot key: its record carries the key, the four
/// registers and no tile buffer, and the back end accepts the draw under
/// it. Under a record of another span, or with none, the draw is refused.
#[test]
fn the_record_carries_the_key_and_the_back_end_draws_under_it() {
    for f in [GLES_SURF_RGBA8UI, GLES_SURF_R8UI, GLES_SURF_RG16I, GLES_SURF_R32I] {
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, f]);
        let key = draw_mixed_key(&d).unwrap_or_else(|e| panic!("format {f}: {e}"));
        assert_eq!(draw_target_keys(&d), Ok((list(f), 4)), "format {f}");
        assert_eq!(Some(key), shc_blend_key_mixed(&list(f)), "format {f}: the back end's key is the core's");
        let src = four_outputs(if gles_surf_int_layout(f).is_some_and(|l| l.signed) { "i" } else { "u" });
        let (rec_key, outs, tbs) = compile(&src, key).unwrap_or_else(|e| panic!("format {f}: {e}"));
        assert_eq!((rec_key, outs, tbs), (key, 4, 0), "format {f}: the record");
        let mut fs = ShcShader::ZERO;
        fs.blend_key = rec_key;
        fs.num_outputs = outs;
        fs.num_tile_buffers = tbs;
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "format {f}");
        assert_eq!(int_targets_drawn(&d, None), Err(REFUSE_NOT_A_MIX), "format {f}: no program");
        let short = ShcShader { num_outputs: 3, ..fs };
        assert_eq!(int_targets_drawn(&d, Some(&short)), Err(REFUSE_NOT_A_MIX), "format {f}: three registers");
    }
}

/* ---- the GL core ------------------------------------------------------------ */

/* A GL context on the host: host memory (a GPU address is its CPU pointer)
 * and a stand-in back end that draws nothing (`testutil::TestGl` is the
 * library's `cfg(test)` and cannot be linked from here). */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size.max(1)].into_boxed_slice());
    let p = mem.as_mut_ptr();
    // SAFETY: the caller passes a valid out pointer.
    unsafe {
        *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void }
    };
    0
}
unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn b_init() -> i32 {
    0
}
unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
    0x1000_0000
}
unsafe extern "C" fn b_ok() -> i32 {
    0
}
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(m_gpu_alloc),
    gpu_free: Some(m_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: None,
    wait: None,
    completed: None,
    reg_read: None,
    reg_write: None,
    query: None,
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

static STANDIN: YakoglBackend = YakoglBackend {
    name: c"pvr-mrt4-mixed".as_ptr() as *const core::ffi::c_char,
    native_attrib_formats: 0,
    rt_rgba8888_is_bgra: false,
    mip_level_align: 0,
    compressed_blocks_in_rows: false,
    native_layered_textures: false,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: false,
    init: Some(b_init),
    shutdown: None,
    draw: Some(b_draw),
    flush: Some(b_ok),
    finish: Some(b_ok),
    finish_previous: None,
    kick_id: None,
    kick_pending: None,
    heap_base: Some(b_heap_base),
    counters: None,
    texture_released: None,
    surface_swapped: None,
    texture_uploaded: None,
    max_instance_divisor: 1,
    wait_kick: None,
    samples_texel_copies: false,
    attachment_gone: None,
    depth_resolve: None,
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/// The one GL context of this file, current, with [`STANDIN`] as the back
/// end; held for the test's length.
fn gl() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static ONCE: std::sync::Once = std::sync::Once::new();
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the tables are statics; the lock serialises the GL users.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            backend::g_backend = &STANDIN;
            assert!(!context::gl_context_create(8, 8).is_null());
        });
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

/// A framebuffer with a `formats[i]` renderbuffer at colour attachment `i`,
/// bound, every attachment a draw buffer; its status.
fn fbo(formats: &[GLenum]) -> GLenum {
    let bufs: Vec<GLenum> = (0..formats.len() as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
    // SAFETY: plain GL calls on the current context, room for one name each.
    unsafe {
        let mut fb = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, &f) in formats.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, f, 8, 8);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glGetError(), GL_NO_ERROR);
        glCheckFramebufferStatus(GL_FRAMEBUFFER)
    }
}

/// The GL core keys the four draw buffers with the four-slot key, the same
/// number the back end builds from the draw.
#[test]
fn the_gl_core_keys_four_draw_buffers() {
    let _g = gl();
    for (int, surf) in [(GL_R8UI, GLES_SURF_R8UI), (GL_RGBA8I, GLES_SURF_RGBA8I), (GL_RG16UI, GLES_SURF_RG16UI)] {
        assert_eq!(fbo(&[GL_RGBA8, GL_RGBA8, GL_RGBA8, int]), GL_FRAMEBUFFER_COMPLETE, "{int:#x}");
        let c = context::current().expect("a current context");
        let (keys, n) = yakogl::gl::target_keys::draw_target_keys(c).expect("the list");
        assert_eq!((keys, n), (list(surf), 4), "{int:#x}");
        let key = yakogl::gl::target_keys::draw_mixed_key(c).expect("a mixed key");
        assert_eq!(Some(key), shc_blend_key_mixed(&list(surf)), "{int:#x}");
        assert_eq!(shc_blend_key_mixed_targets(key).map(|t| t.1), Some(4), "{int:#x}");
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, surf]);
        assert_eq!(draw_mixed_key(&d), Ok(key), "{int:#x}: the back end's key");
    }
    /* integer target first: the same four slots in its order */
    assert_eq!(fbo(&[GL_R32UI, GL_RGBA8, GL_RGBA8, GL_RGBA8]), GL_FRAMEBUFFER_COMPLETE);
    let c = context::current().expect("a current context");
    let key = yakogl::gl::target_keys::draw_mixed_key(c).expect("a mixed key");
    let want = [tk(GLES_SURF_R32UI), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888)];
    assert_eq!(shc_blend_key_mixed_targets(key), Some((want, 4)));
}

/* ---- the compiler's spill of four-target mixes (inv-mrt4-budget step 2) ---- */

/* Past the four output registers a four-target mix has a key since the
 * budget lift (step 4); its program is compiled here for the per-target
 * list itself, and checked against the one compiled under the key (`chain::compile_fragment_targets`, the list
 * a mixed key decodes to, `mixed_key_targets`). What the compiler does
 * with it is pinned: the targets that fit go to their registers, the first
 * that does not and every one after it are stored to tile buffers 0.., each
 * as its own format's dwords (`st.tiled`, one store a dword, at the
 * pixel's `tiled_st_comp` offsets 58..), the buffer's address from the
 * shared pair the record names -- the layout `pvr::mrt_layout::layout`
 * gives and the end-of-tile programs `eot4_tb`, `eot4_tb2`, `eot4_tb3`
 * read back. */

use yakogl::pvr::mrt_layout::{layout, EotProgram, Place};
use yakogl::shaderc::online::powervr::chain::{compile_fragment_targets, target_layout, TargetSlot};
use yakogl::shaderc::online::powervr::decode::{decode_group, Group};
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs, Operand};

/// The compiler's view of a target of surface format `fmt`: its own
/// per-target key, decoded as `chain::mixed_key_targets` decodes a slot.
fn pack_of(fmt: u8) -> TargetPack {
    let k = tk(fmt);
    match ShcIntRt::of_key(k) {
        Some(rt) => TargetPack::Int(rt),
        None => TargetPack::Class(k >> yakogl::shaderc::SHC_BLEND_KEY_RT_SHIFT),
    }
}

/// The program image of `src` compiled for the per-target list `t`, and
/// its record's (num_outputs, num_tile_buffers, tile_buffer_sh).
fn compile_targets(src: &str, t: &[TargetPack]) -> (Vec<u8>, (u8, u8, u16)) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_targets(&l.module, &l.reflection, a, t).unwrap_or_else(|e| panic!("{t:?}: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        (
            code.iter().flat_map(|w| w.to_le_bytes()).collect(),
            (rec.num_outputs, rec.num_tile_buffers, rec.tile_buffer_sh),
        )
    })
    .expect("scratch")
}

fn groups(image: &[u8]) -> Vec<Group> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        off += g.total;
        out.push(g);
    }
    out
}

fn names(g: &Group) -> Vec<&'static str> {
    g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next().map(|o| o.name)).collect()
}

fn group_srcs(g: &Group) -> [Option<Operand>; 6] {
    let mut out = [None; 6];
    for r in [g.lower.as_ref(), g.upper.as_ref()].into_iter().flatten() {
        for (o, s) in out.iter_mut().zip(srcs(r)) {
            if s.is_some() {
                *o = s;
            }
        }
    }
    out
}

fn group_dsts(g: &Group) -> [Option<Operand>; 2] {
    g.dst.as_ref().map(dsts).unwrap_or([None; 2])
}

/* `regbank` (isa_tables.rs ENUMS) */
const SPECIAL: u32 = 0;
const SHARED: u32 = 4;

/// Every tile-buffer store of the program, in order: the shared pair its
/// address was made from (`add64_32` of the pair's low dword and the
/// offset) and the `tiled_st_comp` offset (a special register).
fn tile_stores(image: &[u8]) -> Vec<(u32, u32)> {
    let gs = groups(image);
    let mut out = Vec::new();
    for (i, g) in gs.iter().enumerate() {
        if names(g) != ["st.tiled"] {
            continue;
        }
        let addr = group_srcs(g)[3].expect("the address in s3");
        let add = gs[..i]
            .iter()
            .rev()
            .find(|g| names(g) == ["add64_32"] && group_dsts(g)[0] == Some(addr))
            .expect("the address's add64_32");
        let a = group_srcs(add);
        let (lo, off) = (a[0].unwrap(), a[2].unwrap());
        assert_eq!((lo.bank, off.bank), (SHARED, SPECIAL));
        out.push((lo.index, off.index));
    }
    out
}

/// The pixel output registers the program writes (`mbyp` to o0..o3).
fn pixout_regs(image: &[u8]) -> Vec<u32> {
    groups(image)
        .iter()
        .filter(|g| names(g) == ["mbyp"])
        .filter_map(|g| group_dsts(g)[0].filter(|d| d.bank == SPECIAL && (32..36).contains(&d.index)))
        .map(|d| d.index - 32)
        .collect()
}

/// A fragment shader writing output `i` of the type its target `fmts[i]`
/// takes (uvec4, ivec4 or vec4).
fn outputs_for(fmts: &[u8]) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    let ty = |f: u8| match gles_surf_int_layout(f) {
        Some(l) if l.signed => "ivec4",
        Some(_) => "uvec4",
        None => "vec4",
    };
    for (i, &f) in fmts.iter().enumerate() {
        s += &format!("layout(location = {i}) out highp {} o{i};\n", ty(f));
    }
    s += "void main() {\n";
    for (i, &f) in fmts.iter().enumerate() {
        let t = ty(f);
        s += &format!("  o{i} = {t}({});\n", if t == "vec4" { "0.25, 0.5, 0.75, 1.0" } else { "1, 2, 3, 4" });
    }
    s + "}\n"
}

/// Four-target mixes past the four output registers: dEQP-GLES3
/// `fragment_out.random.<n>` lists without an sRGB or RGB10_A2 slot
/// (tests/es3_pvr_int_beside.rs FOUR_IN_A_MIX), and a float-class mix.
const OVER_BUDGET: &[(&str, [u8; 4], EotProgram)] = &[
    (
        "random.21",
        [GLES_SURF_RG8I, GLES_SURF_RG32I, GLES_SURF_RG16I, GLES_SURF_RG16I],
        EotProgram::Eot4Tb { spilled: 2 },
    ),
    (
        "random.29",
        [GLES_SURF_R16UI, GLES_SURF_RGBA32UI, GLES_SURF_RG32UI, GLES_SURF_RGBA16UI],
        EotProgram::Eot4Tb { spilled: 3 },
    ),
    (
        "random.41",
        [GLES_SURF_RG8UI, GLES_SURF_RGBA8UI, GLES_SURF_RGBA16I, GLES_SURF_R32I],
        EotProgram::Eot4Tb { spilled: 1 },
    ),
    (
        "random.56",
        [GLES_SURF_RGBA8UI, GLES_SURF_RG8UI, GLES_SURF_RG8UI, GLES_SURF_RG32I],
        EotProgram::Eot4Tb { spilled: 1 },
    ),
    (
        "random.72",
        [GLES_SURF_RG16I, GLES_SURF_RGBA16I, GLES_SURF_RG32I, GLES_SURF_R16I],
        EotProgram::Eot4Tb { spilled: 2 },
    ),
    (
        "random.90",
        [GLES_SURF_R16I, GLES_SURF_RGBA32UI, GLES_SURF_R16I, GLES_SURF_RGBA16I],
        EotProgram::Eot4Tb { spilled: 3 },
    ),
    (
        "RGBA16F, RGBA16F, RGBA8, RGBA8",
        [GLES_SURF_RGBA16F, GLES_SURF_RGBA16F, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888],
        EotProgram::Eot4Tb { spilled: 2 },
    ),
];

/// The compiler stores each spilled target of a four-target mix to its own
/// tile buffer as its own format's dwords, where the end-of-tile program of
/// the layout reads it back.
#[test]
fn four_target_mixes_spill_each_target_to_its_tile_buffer_in_its_own_format() {
    for &(name, fmts, program) in OVER_BUDGET {
        let t = fmts.map(pack_of);
        let dw: Vec<u8> = t.iter().map(|p| p.dwords() as u8).collect();
        let l = layout(&dw).unwrap_or_else(|e| panic!("{name}: {dw:?}: {e:?}"));
        assert_eq!(l.program, program, "{name}: {dw:?}");
        /* the compiler's walk is the back end's */
        let c = target_layout(&t).expect("a layout");
        for (i, (&place, &d)) in l.place.iter().zip(&dw).enumerate() {
            let want = match place {
                Place::Register { first } => TargetSlot::Register { first },
                Place::TileBuffer { index } => TargetSlot::TileBuffer { index },
            };
            assert_eq!(c.place[i], (want, d), "{name}: target {i}");
        }
        /* the mixed key since the budget lift, which decodes to the list */
        let key = shc_blend_key_mixed(&fmts.map(tk)).unwrap_or_else(|| panic!("{name}: a mixed key"));
        assert_eq!(shc_blend_key_mixed_targets(key), Some((fmts.map(tk), 4)), "{name}");

        let (image, (outs, tbs, sh)) = compile_targets(&outputs_for(&fmts), &t);
        assert_eq!((outs, tbs), (l.output_regs, l.tile_buffers), "{name}: the record");
        /* the program of the key is the same layout */
        let (rec_key, k_outs, k_tbs) = compile(&outputs_for(&fmts), key).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!((rec_key, k_outs, k_tbs), (key, outs, tbs), "{name}: the record under the key");
        /* the targets that fit: their own registers (an odd one before a
         * pair is left unwritten) */
        let mut in_regs = Vec::new();
        for (&place, &d) in l.place.iter().zip(&dw) {
            if let Place::Register { first } = place {
                in_regs.extend(u32::from(first)..u32::from(first) + u32::from(d));
            }
        }
        let mut regs = pixout_regs(&image);
        regs.sort_unstable();
        assert_eq!(regs, in_regs, "{name}: the registers written");
        /* each spilled target: its own dwords, to its own buffer's pair */
        let mut want = Vec::new();
        for (&place, &d) in l.place.iter().zip(&dw) {
            if let Place::TileBuffer { index } = place {
                let pair = u32::from(sh) + 2 * u32::from(index);
                want.extend((0..u32::from(d)).map(|k| (pair, 58 + k)));
            }
        }
        assert_eq!(tile_stores(&image), want, "{name}: (shared pair, tiled_st_comp) per stored dword");
    }
}
