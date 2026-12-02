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
//! - a four-target mix past the pixel's four output registers still has no
//!   key. The back end refuses it by name (`REFUSE_FOUR_REGISTERS`) until
//!   the budget lift (inv-mrt4-budget step 4) wires the four-target spill.
//!
//! The whole draw (glDrawArrays to four PBE states) is
//! `es3_mrt4_formats_pvr::integer_attachment_3_beside_rgba8_draws`.
//! HOST-ONLY: no pixels.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_mrt4_mixed
//! ```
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
use yakogl::pvr::target_keys::{draw_mixed_key, draw_target_keys, REFUSE_FOUR_REGISTERS, REFUSE_NOT_A_MIX};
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

/// Past the four registers a four-target list has no key yet.
#[test]
fn four_targets_past_the_registers_have_no_key() {
    let over = [tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R32UI), tk(GLES_SURF_RGBA16F)];
    assert_eq!(shc_mixed_layout(&over), None);
    assert_eq!(shc_blend_key_mixed(&over), None);
    let wide = [tk(GLES_SURF_RGBA32UI), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R8UI), tk(GLES_SURF_RGBA8888)];
    assert_eq!(shc_blend_key_mixed(&wide), None);
    /* the back end names the refusal */
    let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_R32UI, GLES_SURF_RGBA16F]);
    assert_eq!(draw_mixed_key(&d), Err(REFUSE_FOUR_REGISTERS));
    assert_eq!(int_targets_drawn(&d, None), Err(REFUSE_FOUR_REGISTERS));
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
