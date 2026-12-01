// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glTexSubImage2D into the texture at GL_COLOR_ATTACHMENT3 between clears on
//! the PowerVR host back end at four draw targets (the test knob
//! `pvr_debug_set_draw_targets(4)`; plan #368).
//!
//! Same harness as es3_mrt4_copytex_pvr.rs: the mock back end fills every
//! target a clear names (`clear_target_mask`) with the clear colour, inside
//! the scissor box when the clear is scissored. Attachments 0-3 are RGBA8
//! textures (32 bits a pixel, docs/notes/pvr-mrt4-budget.md); slot 3 is read
//! back through glReadBuffer(GL_COLOR_ATTACHMENT3).
//!
//! Pinned: (a) clear the four slots, glTexSubImage2D a 2x2 rectangle of slot
//! 3's texture: the upload inside, the clear outside; (b) upload, then a
//! scissored glClearBufferfv of slot 3: only the box shows the clear; (c)
//! upload with the framebuffer unbound, bind it, clear slots 0..2: slot 3
//! keeps the upload. Each passes when the four-slot clear has been finished
//! before the upload; with that clear still parked it lands over the upload
//! (ignored pins, the same defect as es3_mrt4_texsub_v3d.rs). Slot 0 is the
//! control. HOST-ONLY: what the GPU would write is not seen.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,test-knobs --test es3_mrt4_texsub_pvr
//! ```

#![cfg(all(
    feature = "host-test",
    feature = "test-knobs",
    feature = "gpu-powervr",
    feature = "shaderc-online",
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_void};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ---- a context on the host: the smallest OSAL and back end that make one -- */

unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let mem = Box::leak(vec![0u8; size].into_boxed_slice());
    let p = mem.as_mut_ptr();
    *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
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

/// The number of targets of each draw (or clear) the back end was handed.
static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Records the targets of each draw; a clear fills every target it names
/// with the clear colour in the target's layout (unorm bytes for a colour
/// surface, the raw 32-bit values for an integer one), rows at the
/// pair-padded pitch.
unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
    let d = &*d;
    let n = d.num_targets.max(1) as usize;
    SEEN.lock().unwrap().push(n);
    if !d.do_clear {
        return 0;
    }
    let all = (1u32 << n) - 1;
    let mask = if d.clear_target_mask == 0 { all } else { d.clear_target_mask as u32 & all };
    let (bx, by, bw, bh) = if d.scissor {
        let r = d.scissor_rect.map(|v| v.max(0) as usize);
        (r[0], r[1], r[2], r[3])
    } else {
        (0, 0, usize::MAX, usize::MAX)
    };
    for (i, t) in d.targets[..n].iter().enumerate() {
        if t.gpu == 0 || mask & (1 << i) == 0 {
            continue;
        }
        let bpp = backend::gles_surf_bytes_per_pixel(t.format) as usize;
        let mut px = vec![0u8; bpp];
        if let Some(l) = backend::gles_surf_int_layout(t.format) {
            let step = l.bits as usize / 8;
            for (ch, v) in d.clear_rgba.iter().enumerate().take(l.channels as usize) {
                px[ch * step..ch * step + step].copy_from_slice(&v.to_bits().to_le_bytes()[..step]);
            }
        } else {
            for (ch, v) in d.clear_rgba.iter().enumerate().take(bpp) {
                px[ch] = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        let pitch = ((t.w + 1) & !1) as usize;
        let base = t.gpu as *mut u8;
        for y in by..(t.h as usize).min(by.saturating_add(bh)) {
            for x in bx..(t.w as usize).min(bx.saturating_add(bw)) {
                core::ptr::copy_nonoverlapping(px.as_ptr(), base.add((y * pitch + x) * bpp), bpp);
            }
        }
    }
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

static BACKEND: YakoglBackend = YakoglBackend {
    name: c"es3-mrt4-texsub-pvr".as_ptr() as *const c_char,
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: both tables are statics; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            yakogl::pvr::debug::pvr_debug_set_draw_targets(4);
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
    }
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL call.
    while unsafe { glGetError() } != GL_NO_ERROR {}
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

const W: GLsizei = 4;

/// A `W` x `W` 2D texture of `f`.
fn texture(f: GLenum) -> GLuint {
    let mut tex = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexStorage2D(GL_TEXTURE_2D, 1, f, W, W);
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexStorage2D {f:#x}");
    tex
}

/// A bound framebuffer with RGBA8 textures at attachments 0-2 and `f3` at
/// attachment 3, all four draw buffers on. Returns the framebuffer and its
/// textures.
fn fbo(f3: GLenum) -> (GLuint, [GLuint; 4]) {
    let texs = [texture(GL_RGBA8), texture(GL_RGBA8), texture(GL_RGBA8), texture(f3)];
    let mut fb = 0;
    // SAFETY: room for one name; the textures are 2D level 0.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, t) in texs.iter().enumerate() {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as GLenum, GL_TEXTURE_2D, *t, 0);
        }
        let bufs: [GLenum; 4] = core::array::from_fn(|i| GL_COLOR_ATTACHMENT0 + i as GLenum);
        glDrawBuffers(4, bufs.as_ptr());
    }
    assert_eq!(err(), GL_NO_ERROR, "framebuffer setup");
    (fb, texs)
}

fn release(fb: GLuint, texs: [GLuint; 4]) {
    // SAFETY: names made by the test.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteTextures(4, texs.as_ptr());
    }
}

/// glReadBuffer(a) and its error.
fn set_read_buffer(a: GLenum) -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glReadBuffer(a) };
    err()
}

fn read_rgba8(x: GLint, y: GLint) -> [u8; 4] {
    let mut px = [0xEEu8; 4];
    // SAFETY: room for one RGBA8 pixel.
    unsafe { glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "glReadPixels");
    px
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const CYAN: [u8; 4] = [0, 255, 255, 255];

/// The uploaded rectangle: (1,1) to (2,2).
fn in_rect(x: GLint, y: GLint) -> bool {
    (1..3).contains(&x) && (1..3).contains(&y)
}

/// Uploads a green 2x2 block at (1,1) into `tex`, a texture bound at one of
/// the framebuffer's attachments.
fn upload_green(tex: GLuint) {
    let px: [u8; 16] = core::array::from_fn(|i| GREEN[i % 4]);
    // SAFETY: 2x2 RGBA8 = 16 bytes.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr() as *const c_void);
    }
    assert_eq!(err(), GL_NO_ERROR, "glTexSubImage2D");
}

/// Every texel of colour attachment `slot` of the bound framebuffer, read
/// through glReadBuffer(GL_COLOR_ATTACHMENT0 + slot), row by row from (0,0).
fn read_slot(slot: GLenum) -> Vec<[u8; 4]> {
    assert_eq!(set_read_buffer(GL_COLOR_ATTACHMENT0 + slot), GL_NO_ERROR, "glReadBuffer slot {slot}");
    let mut out = Vec::new();
    for y in 0..W {
        for x in 0..W {
            out.push(read_rgba8(x, y));
        }
    }
    out
}

/// `want(x, y)` for every texel, in read_slot's order.
fn expect(want: impl Fn(GLint, GLint) -> [u8; 4]) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for y in 0..W {
        for x in 0..W {
            out.push(want(x, y));
        }
    }
    out
}

/// Slots 0..2 cleared to red with glClear, slot 3 to blue with
/// glClearBufferfv; `finish` waits for the clears before returning.
fn clear_four(finish: bool) {
    let blue = [0.0f32, 0.0, 1.0, 1.0];
    // SAFETY: plain GL calls; a four-element array.
    unsafe {
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glClearBufferfv(GL_COLOR, 3, blue.as_ptr());
        if finish {
            glFinish();
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "clears");
}

/// (a) with the clears finished: the upload inside the rectangle, slot 3's
/// clear outside it.
#[test]
fn upload_after_a_finished_clear_sits_inside_the_rectangle() {
    let _g = context();
    let (fb, texs) = fbo(GL_RGBA8);
    clear_four(true);
    upload_green(texs[3]);
    let got = read_slot(3);
    release(fb, texs);
    assert_eq!(got, expect(|x, y| if in_rect(x, y) { GREEN } else { BLUE }), "slot 3");
}

/// (a), control: the same on slot 0 with its clear still parked.
#[test]
fn slot_0_control_upload_between_clears() {
    let _g = context();
    let (fb, texs) = fbo(GL_RGBA8);
    clear_four(false);
    upload_green(texs[0]);
    let got = read_slot(0);
    release(fb, texs);
    assert_eq!(got, expect(|x, y| if in_rect(x, y) { GREEN } else { RED }), "slot 0");
}

/// (a) with slot 3's clear still parked at the upload. DEFECT: the clear is
/// not flushed before the upload and lands over it.
#[test]
#[ignore = "defect: src/gl/texture.rs:874 flush_clear_into checks the bound framebuffer's attachment 0 and depth only, not COLOR_ATTACHMENT1..3: a parked clear of slot 3 lands over the glTexSubImage2D (slot 0 passes)"]
fn upload_between_clears_sits_inside_the_rectangle() {
    let _g = context();
    let (fb, texs) = fbo(GL_RGBA8);
    clear_four(false);
    upload_green(texs[3]);
    let got = read_slot(3);
    release(fb, texs);
    assert_eq!(got, expect(|x, y| if in_rect(x, y) { GREEN } else { BLUE }), "slot 3");
}

/// (b) upload, then a scissored glClearBufferfv of slot 3 over (2,0)-(3,1):
/// the box shows the clear, the rest of the upload and the first clear stay.
#[test]
fn scissored_clear_after_upload_shows_only_the_box() {
    let _g = context();
    let (fb, texs) = fbo(GL_RGBA8);
    clear_four(true);
    upload_green(texs[3]);
    let red = [1.0f32, 0.0, 0.0, 1.0];
    // SAFETY: plain GL calls; a four-element array.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(2, 0, 2, 2);
        glClearBufferfv(GL_COLOR, 3, red.as_ptr());
        glDisable(GL_SCISSOR_TEST);
    }
    assert_eq!(err(), GL_NO_ERROR, "scissored clear");
    let got = read_slot(3);
    let others = [read_slot(0), read_slot(1), read_slot(2)];
    release(fb, texs);
    let want = expect(|x, y| {
        if x >= 2 && y < 2 {
            RED
        } else if in_rect(x, y) {
            GREEN
        } else {
            BLUE
        }
    });
    assert_eq!(got, want, "slot 3: the box red, the upload and the clear elsewhere");
    for (i, o) in others.iter().enumerate() {
        assert_eq!(*o, expect(|_, _| RED), "slot {i} untouched by the slot 3 clear");
    }
}

/// (c) the clears finished, the framebuffer unbound, the upload, the
/// framebuffer bound again and slots 0..2 cleared to cyan: slot 3 keeps the
/// upload and its first clear.
#[test]
fn upload_while_unbound_survives_a_clear_of_slots_0_to_2() {
    let _g = context();
    let (fb, texs) = fbo(GL_RGBA8);
    clear_four(true);
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    upload_green(texs[3]);
    let cyan = [0.0f32, 1.0, 1.0, 1.0];
    // SAFETY: plain GL calls; a four-element array per clear.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for i in 0..3 {
            glClearBufferfv(GL_COLOR, i, cyan.as_ptr());
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "clears of slots 0..2");
    let got = read_slot(3);
    let s0 = read_slot(0);
    release(fb, texs);
    assert_eq!(got, expect(|x, y| if in_rect(x, y) { GREEN } else { BLUE }), "slot 3 keeps the upload");
    assert_eq!(s0, expect(|_, _| CYAN), "slot 0 was cleared");
}

/// (c) with slot 3's clear still parked when the framebuffer is unbound.
/// DEFECT: the parked clear lands over the later upload.
#[test]
#[ignore = "defect: src/gl/texture.rs:874 flush_clear_into checks the bound framebuffer only; a clear of slot 3 parked at glBindFramebuffer(0) lands over a later glTexSubImage2D into slot 3's texture"]
fn upload_while_unbound_after_a_parked_clear_survives() {
    let _g = context();
    let (fb, texs) = fbo(GL_RGBA8);
    clear_four(false);
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    upload_green(texs[3]);
    let cyan = [0.0f32, 1.0, 1.0, 1.0];
    // SAFETY: plain GL calls; a four-element array per clear.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for i in 0..3 {
            glClearBufferfv(GL_COLOR, i, cyan.as_ptr());
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "clears of slots 0..2");
    let got = read_slot(3);
    release(fb, texs);
    assert_eq!(got, expect(|x, y| if in_rect(x, y) { GREEN } else { BLUE }), "slot 3 keeps the upload");
}
