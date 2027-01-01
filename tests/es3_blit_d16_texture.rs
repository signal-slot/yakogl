// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The depth formats glBlitFramebuffer compares (ES 3.0.6 4.3.3: an error
//! only where the formats differ) are the internal formats the application
//! asked for, for a texture as for a renderbuffer (issue #24, plan #583 item
//! d16-texture-blit). A DEPTH_COMPONENT16 texture reported 24 depth bits, so
//! a D16 renderbuffer could not be blitted into it, and a D24 one could.
//!
//! For D16, D24, D24S8, D32F and D32F_S8 this file blits depth renderbuffer
//! to texture, texture to renderbuffer and texture to texture, keeps every
//! pair of different depth formats GL_INVALID_OPERATION in all three, and
//! reads GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE of textures made by
//! glTexImage2D, glTexStorage2D, glTexImage3D and glTexStorage3D.
//!
//! No GPU runs: the stand-in back end keeps one depth plane of floats per
//! renderbuffer (`depth_resolve`, `ds_write`).
//!
//! Not in a `report-es2` build: glBlitFramebuffer is GL_INVALID_OPERATION
//! there.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_blit_d16_texture
//! ```

#![cfg(all(feature = "host-test", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glBlitFramebuffer, glCheckFramebufferStatus, glDeleteFramebuffers,
    glDeleteRenderbuffers, glFramebufferRenderbuffer, glFramebufferTexture2D, glFramebufferTextureLayer,
    glGenFramebuffers, glGenRenderbuffers, glGetFramebufferAttachmentParameteriv, glRenderbufferStorage,
};
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::glGetError;
use yakogl::gl::texture::{
    glBindTexture, glDeleteTextures, glGenTextures, glTexImage2D, glTexImage3D, glTexStorage2D, glTexStorage3D,
};
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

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
unsafe extern "C" fn b_draw(_d: *const GlesDraw) -> i32 {
    0
}

/// The depth planes the stand-in keeps, by object: width and the floats.
static PLANES: Mutex<BTreeMap<u32, (u32, Vec<f32>)>> = Mutex::new(BTreeMap::new());

fn planes() -> MutexGuard<'static, BTreeMap<u32, (u32, Vec<f32>)>> {
    PLANES.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn b_depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
    let planes = planes();
    let Some((pw, px)) = planes.get(&id) else { return 1 };
    assert_eq!((*pw, px.len()), (w, (w * h) as usize));
    for y in 0..h {
        for x in 0..w {
            // SAFETY: the caller's contract: `h` rows of `pitch` floats.
            unsafe { dst.add((y * pitch + x) as usize).write(px[(y * w + x) as usize]) };
        }
    }
    0
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn b_ds_write(
    id: u32,
    plane: u32,
    src: *const c_void,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pitch: u32,
) -> i32 {
    let mut planes = planes();
    let Some((pw, px)) = planes.get_mut(&id) else { return 1 };
    assert_eq!(plane, backend::DS_PLANE_DEPTH);
    for j in 0..h {
        for i in 0..w {
            // SAFETY: the caller's contract: `h` rows of `pitch` floats.
            px[((y + j) * *pw + x + i) as usize] = unsafe { (src as *const f32).add((j * pitch + i) as usize).read() };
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
    name: c"es3-blit-d16".as_ptr() as *const c_char,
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
    depth_resolve: Some(b_depth_resolve),
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: None,
    return_mipmap_chain: None,
    linear_row_align: 0,
    uniforms_host_only: false,
    ds_write: Some(b_ds_write),
    stencil_resolve: None,
    max_samples: 0,
    max_index_size: 0,
};

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn setup() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the tables are statics; the lock serialises the tests.
    unsafe {
        ONCE.call_once(|| {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            assert!(!context::gl_context_create(16, 16).is_null());
        });
        while glGetError() != GL_NO_ERROR {}
    }
    planes().clear();
    g
}

fn err() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glGetError() }
}

/// A depth format: the sized name, its base format, a transfer type, the
/// depth bits and the attachment point.
#[derive(Clone, Copy)]
struct Format {
    name: &'static str,
    internal: GLenum,
    base: GLenum,
    type_: GLenum,
    bits: GLint,
    point: GLenum,
}

const fn depth(name: &'static str, internal: GLenum, type_: GLenum, bits: GLint) -> Format {
    Format { name, internal, base: GL_DEPTH_COMPONENT, type_, bits, point: GL_DEPTH_ATTACHMENT }
}

const fn packed(name: &'static str, internal: GLenum, type_: GLenum, bits: GLint) -> Format {
    Format { name, internal, base: GL_DEPTH_STENCIL, type_, bits, point: GL_DEPTH_STENCIL_ATTACHMENT }
}

const D16: Format = depth("D16", GL_DEPTH_COMPONENT16, GL_UNSIGNED_SHORT, 16);
/// D16 uploaded from 32-bit words (ES 3.0 table 3.2): still 16 bits.
const D16_UINT: Format = depth("D16 of UNSIGNED_INT", GL_DEPTH_COMPONENT16, GL_UNSIGNED_INT, 16);
const D24: Format = depth("D24", GL_DEPTH_COMPONENT24, GL_UNSIGNED_INT, 24);
const D32F: Format = depth("D32F", GL_DEPTH_COMPONENT32F, GL_FLOAT, 32);
const D24S8: Format = packed("D24S8", GL_DEPTH24_STENCIL8, GL_UNSIGNED_INT_24_8, 24);
const D32FS8: Format = packed("D32F_S8", GL_DEPTH32F_STENCIL8, GL_FLOAT_32_UNSIGNED_INT_24_8_REV, 32);

const ALL: [Format; 6] = [D16, D16_UINT, D24, D32F, D24S8, D32FS8];

/// The blit compares depth bits and type, and stencil only where both sides
/// have it: D24 and D24S8 match, as D32F and D32F_S8 do.
fn same_depth(a: Format, b: Format) -> bool {
    a.bits == b.bits
}

const SIDE: u32 = 4;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Holder {
    Renderbuffer,
    Texture,
}

/// A depth image of `f` on a framebuffer of its own.
struct Image {
    kind: Holder,
    name: GLuint,
    fb: GLuint,
}

fn image(kind: Holder, f: Format) -> Image {
    let (mut name, mut fb) = (0, 0);
    let n = SIDE as i32;
    // SAFETY: room for one name each; no pixels.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match kind {
            Holder::Renderbuffer => {
                glGenRenderbuffers(1, &mut name);
                glBindRenderbuffer(GL_RENDERBUFFER, name);
                glRenderbufferStorage(GL_RENDERBUFFER, f.internal, n, n);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, f.point, GL_RENDERBUFFER, name);
            }
            Holder::Texture => {
                glGenTextures(1, &mut name);
                glBindTexture(GL_TEXTURE_2D, name);
                glTexImage2D(GL_TEXTURE_2D, 0, f.internal as GLint, n, n, 0, f.base, f.type_, core::ptr::null());
                glFramebufferTexture2D(GL_FRAMEBUFFER, f.point, GL_TEXTURE_2D, name, 0);
            }
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{kind:?} {}", f.name);
    }
    assert_eq!(err(), GL_NO_ERROR, "{kind:?} {}", f.name);
    Image { kind, name, fb }
}

fn release(images: &[Image]) {
    // SAFETY: names these tests made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        for i in images {
            glDeleteFramebuffers(1, &i.fb);
            match i.kind {
                Holder::Renderbuffer => glDeleteRenderbuffers(1, &i.name),
                Holder::Texture => glDeleteTextures(1, &i.name),
            }
        }
    }
}

fn renderbuffer_ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

/// Texel `i` of level 0 of depth texture `tex`, as stored (one float).
fn texel_ptr(tex: GLuint, i: u32) -> *mut f32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    let off = t.level_off[0] as usize + ((i / SIDE) as usize * t.level_pitch_at(0) as usize + (i % SIDE) as usize) * 4;
    assert!(off + 4 <= t.mem.size);
    (t.mem.cpu as *mut u8).wrapping_add(off) as *mut f32
}

fn put(i: &Image, px: &[f32]) {
    match i.kind {
        Holder::Renderbuffer => {
            planes().insert(renderbuffer_ds_id(i.name), (SIDE, px.to_vec()));
        }
        // SAFETY: inside the texture's host allocation (texel_ptr checks).
        Holder::Texture => (0..).zip(px).for_each(|(k, &v)| unsafe { texel_ptr(i.name, k).write(v) }),
    }
}

fn get(i: &Image) -> Vec<f32> {
    match i.kind {
        Holder::Renderbuffer => planes()[&renderbuffer_ds_id(i.name)].1.clone(),
        // SAFETY: as in `put`.
        Holder::Texture => (0..SIDE * SIDE).map(|k| unsafe { texel_ptr(i.name, k).read() }).collect(),
    }
}

/// Blit the depth of a `from` image into a `to` image for every pair of
/// formats: the same depth format copies, a different one is
/// GL_INVALID_OPERATION and leaves the destination.
fn every_pair(from: Holder, to: Holder) {
    let _g = setup();
    let src: Vec<f32> = (0..SIDE * SIDE).map(|k| k as f32 / 64.0).collect();
    let old = vec![0.75f32; (SIDE * SIDE) as usize];
    let n = SIDE as i32;
    for s in ALL {
        for d in ALL {
            let (a, b) = (image(from, s), image(to, d));
            put(&a, &src);
            put(&b, &old);
            // SAFETY: plain GL calls.
            unsafe {
                glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, b.fb);
                glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_DEPTH_BUFFER_BIT, GL_NEAREST);
            }
            let what = format!("{from:?} {} -> {to:?} {}", s.name, d.name);
            let (error, want) = if same_depth(s, d) { (GL_NO_ERROR, &src) } else { (GL_INVALID_OPERATION, &old) };
            assert_eq!(err(), error, "{what}");
            assert_eq!(&get(&b), want, "{what}");
            release(&[a, b]);
        }
    }
}

#[test]
fn depth_blits_from_a_renderbuffer_into_a_texture() {
    every_pair(Holder::Renderbuffer, Holder::Texture);
}

#[test]
fn depth_blits_from_a_texture_into_a_renderbuffer() {
    every_pair(Holder::Texture, Holder::Renderbuffer);
}

#[test]
fn depth_blits_between_textures() {
    every_pair(Holder::Texture, Holder::Texture);
}

/// GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE and _COMPONENT_TYPE of the depth
/// attachment of the bound framebuffer.
fn depth_query() -> (GLint, GLint) {
    let (mut size, mut ty) = (-1, -1);
    // SAFETY: room for one value each.
    unsafe {
        let (t, a) = (GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT);
        glGetFramebufferAttachmentParameteriv(t, a, GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE, &mut size);
        glGetFramebufferAttachmentParameteriv(t, a, GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE, &mut ty);
    }
    assert_eq!(err(), GL_NO_ERROR);
    (size, ty)
}

fn component(f: Format) -> GLint {
    (if f.bits == 32 { GL_FLOAT } else { GL_UNSIGNED_NORMALIZED }) as GLint
}

#[test]
fn a_depth_texture_reports_the_bits_of_its_sized_format() {
    let _g = setup();
    /* DEPTH_STENCIL_ATTACHMENT has no one component type: ask the depth point */
    for f in ALL {
        let n = SIDE as i32;
        let i = image(Holder::Texture, f);
        assert_eq!(depth_query(), (f.bits, component(f)), "glTexImage2D {}", f.name);
        release(&[i]);

        let (mut tex, mut fb) = (0, 0);
        // SAFETY: room for one name each; no pixels.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexStorage2D(GL_TEXTURE_2D, 1, f.internal, n, n);
            glFramebufferTexture2D(GL_FRAMEBUFFER, f.point, GL_TEXTURE_2D, tex, 0);
        }
        assert_eq!(depth_query(), (f.bits, component(f)), "glTexStorage2D {}", f.name);
        // SAFETY: the name made above.
        unsafe { glDeleteTextures(1, &tex) };

        for immutable in [false, true] {
            // SAFETY: room for one name; no pixels.
            unsafe {
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                if immutable {
                    glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, f.internal, n, n, 2);
                } else {
                    let (i, t) = (f.internal as GLint, f.type_);
                    glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, i, n, n, 2, 0, f.base, t, core::ptr::null());
                }
                glFramebufferTextureLayer(GL_FRAMEBUFFER, f.point, tex, 0, 1);
            }
            assert_eq!(depth_query(), (f.bits, component(f)), "array layer {} immutable {immutable}", f.name);
            // SAFETY: the name made above.
            unsafe { glDeleteTextures(1, &tex) };
        }
        // SAFETY: the name made above.
        unsafe { glDeleteFramebuffers(1, &fb) };
    }
}

/// A level 0 specified again in another sized format reports the new one,
/// also where the storage is kept (D16 and D24 are laid out alike).
#[test]
fn a_respecified_depth_texture_reports_the_new_format() {
    let _g = setup();
    let n = SIDE as i32;
    for target in [GL_TEXTURE_2D, GL_TEXTURE_2D_ARRAY] {
        let (mut tex, mut fb) = (0, 0);
        // SAFETY: room for one name each.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenTextures(1, &mut tex);
            glBindTexture(target, tex);
        }
        for f in [D16_UINT, D24, D16] {
            // SAFETY: no pixels.
            unsafe {
                let (i, t, none) = (f.internal as GLint, f.type_, core::ptr::null());
                if target == GL_TEXTURE_2D {
                    glTexImage2D(target, 0, i, n, n, 0, f.base, t, none);
                    glFramebufferTexture2D(GL_FRAMEBUFFER, f.point, target, tex, 0);
                } else {
                    glTexImage3D(target, 0, i, n, n, 2, 0, f.base, t, none);
                    glFramebufferTextureLayer(GL_FRAMEBUFFER, f.point, tex, 0, 0);
                }
            }
            assert_eq!(depth_query(), (f.bits, component(f)), "{target:#x} again as {}", f.name);
        }
        // SAFETY: the names made above.
        unsafe {
            glDeleteFramebuffers(1, &fb);
            glDeleteTextures(1, &tex);
        }
    }
}
