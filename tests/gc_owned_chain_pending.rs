// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2; host only, not measured on a board): a
//! CPU access of an owned texture's tiled storage waits for the GPU work it
//! depends on, a GPU mipmap chain included (`vivante::storage::gc_read_texels`,
//! `vivante::mipmap`; issue #24, docs/notes/gc-tiled-storage.md).
//!
//! The host OSAL runs no GPU. Its stand-in writes what a test arms into the
//! storage only when the kick that holds it is waited for, so a CPU pass that
//! skipped the wait sees the old texels. The wait can be made to fail, and
//! then nothing lands.
//!
//! - an RGBA8 chain, then level 1 read with no render named (`target_kick` 0):
//!   the chain's texels;
//! - chains of textures A and B, then A read first: A's texels;
//! - a chain the CPU filters (level 1 is attached to a framebuffer, so the GPU
//!   is not asked), with a render of level 0 still in the open kick: level 1 is
//!   filtered from the rendered texels;
//! - a failed wait, for a colour chain, a 128-bit render and a depth render:
//!   `read_texels` answers false and leaves the destination as it was.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_chain_pending
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXBIND_OWNED, GLES_TEXBIND_OWNED_DEPTH,
    GLES_TEXFMT_D24S8, GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
#[cfg(not(feature = "report-es2"))]
use yakogl::gl::framebuffer::{glBindFramebuffer, glFramebufferTexture2D, glGenFramebuffers};
use yakogl::gl::program::{
    glAttachShader, glBindAttribLocation, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram,
};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
#[cfg(not(feature = "report-es2"))]
use yakogl::gl::state::glFinish;
use yakogl::gl::state::glGetError;
#[cfg(not(feature = "report-es2"))]
use yakogl::gl::texture::{glBindTexture, glGenTextures, glGenerateMipmap, glTexImage2D};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::{gc_init, gc_kick_id, gc_kick_pending, gc_shutdown, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::mipmap::{gc_backend_mip_chains, gc_generate_mipmap};
use yakogl::vivante::owned::{self, Layout};

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_readback.rs) ------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

/// Bytes the stand-in's "GPU" writes at `gpu` once fence `fence` (the first
/// submit after they were armed) is waited for.
struct GpuWrite {
    fence: Option<i64>,
    gpu: u64,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    /// The newest fence a wait succeeded for: what has completed.
    done: i64,
    armed: Vec<GpuWrite>,
    /// Every `wait` fails while set.
    fail_wait: bool,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer and the back end are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The bytes at GPU address `gpu`, `n` of them, inside one allocation.
fn bytes_at(p: &mut Platform, gpu: u64, n: usize) -> &mut [u8] {
    let (base, a) = p.allocs.range_mut(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
    let off = (gpu - base) as usize;
    assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
    // SAFETY: inside the allocation (checked just above).
    unsafe { core::slice::from_raw_parts_mut((a.mem.as_mut_ptr() as *mut u8).add(off), n) }
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor, cleared here (the OSAL
    // contract). The block stays until the test ends.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            p.faults.push(format!("submit with magic 0x{:x}", k.magic));
            return -22;
        }
        p.fence += 1;
        let fence = p.fence;
        for w in p.armed.iter_mut().filter(|w| w.fence.is_none()) {
            w.fence = Some(fence);
        }
        fence
    })
}

/// The kick of `fence` completes now: the bytes armed up to it land.
unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        if p.fail_wait {
            return -5;
        }
        p.done = p.done.max(fence);
        let done = p.done;
        let (land, keep): (Vec<GpuWrite>, Vec<GpuWrite>) =
            core::mem::take(&mut p.armed).into_iter().partition(|w| w.fence.is_some_and(|f| f <= done));
        p.armed = keep;
        for w in land {
            bytes_at(p, w.gpu, w.bytes.len()).copy_from_slice(&w.bytes);
        }
        0
    })
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = OsalOps {
    init: None,
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_cache),
    cache_invd: Some(p_cache),
    submit: Some(p_submit),
    wait: Some(p_wait),
    completed: Some(p_completed),
    reg_read: None,
    reg_write: None,
    query: Some(p_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// A heap of its own for the owned resources, above the back end's.
const OWNED_HEAP: u64 = 0xc000_0000;

/// A fresh back end, context and platform per case.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(gc_init(), 0, "gc_init");
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    with_platform(|p| p.fail_wait = false);
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        gc_shutdown();
    }
    let faults = with_platform(|p| {
        /* leaked, not freed: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        p.armed.clear();
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- owned textures ---------------------------------------------------- */

/// An owned 16x16 2D texture: the binding as the GL core gives it, and its
/// layout.
struct Tex {
    bind: GlesTextureBind,
    layout: Layout,
}

const SIDE: u32 = 16;

/// An owned texture of `texfmt` (`GLES_TEXFMT_D24S8`: a depth texture) with
/// `levels` levels, every byte of its storage `old`.
fn owned_tex(texfmt: u8, levels: u8, old: u8) -> Tex {
    let layout = owned::layout_of(GLES_TEXTYPE_2D, texfmt, SIDE, SIDE, 1, levels).expect("an owned class");
    let mut m = OsalGpuMem::ZERO;
    // SAFETY: a writable descriptor.
    let r = unsafe { p_gpu_alloc(OWNED_HEAP, layout.bytes as usize, 0, &mut m) };
    assert_eq!(r, 0, "the resource's allocation");
    with_platform(|p| bytes_at(p, m.gpu, layout.bytes as usize).fill(old));
    let depth = texfmt == GLES_TEXFMT_D24S8;
    let bind = GlesTextureBind {
        format: if depth { GLES_TEXFMT_R32F } else { texfmt },
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        owned: if depth { GLES_TEXBIND_OWNED_DEPTH } else { GLES_TEXBIND_OWNED },
        base_gpu: m.gpu,
        cpu: m.cpu as *const c_void,
        width: SIDE,
        height: SIDE,
        bytes: layout.bytes,
        mip_levels: levels,
        ..GlesTextureBind::ZERO
    };
    Tex { bind, layout }
}

impl Tex {
    /// Where level `l` lies and how many bytes it spans.
    fn level(&self, l: u8) -> (u64, usize) {
        (
            self.bind.base_gpu + self.layout.layer_offset(l, 0) as u64,
            self.layout.level[usize::from(l)].layer_stride as usize,
        )
    }

    /// The stand-in's "GPU" is to write `value` into every byte of level `l`
    /// (one value, so the texels do not depend on the tiling), with the next
    /// kick submitted.
    fn arm(&self, l: u8, value: u8) {
        let (gpu, n) = self.level(l);
        with_platform(|p| p.armed.push(GpuWrite { fence: None, gpu, bytes: vec![value; n] }));
    }

    /// The first byte of level `l` in memory now, without any wait.
    fn peek(&self, l: u8) -> u8 {
        let (gpu, _) = self.level(l);
        with_platform(|p| bytes_at(p, gpu, 1)[0])
    }

    /// Level `l` read with `read_texels`, `bpp` bytes a texel, into a buffer
    /// of [`FILL`] bytes: its answer and the buffer.
    fn read(&self, l: u8, bpp: usize, aspect: TexelAspect) -> (bool, Vec<u8>) {
        let lv = &self.layout.level[usize::from(l)];
        let mut out = vec![FILL; (lv.width * lv.height) as usize * bpp];
        let r = TexelRect { level: l, layer: 0, x: 0, y: 0, w: lv.width, h: lv.height, aspect };
        // SAFETY: `out` holds the rectangle's rows; the binding's CPU view is the resource.
        let ok = unsafe { read_texels(&self.bind, &r, out.as_mut_ptr(), lv.width * bpp as u32) };
        (ok, out)
    }

    /// [`gc_generate_mipmap`] of the whole chain: the back end makes it.
    fn generate(&self) {
        // SAFETY: a live binding.
        let made = unsafe { gc_generate_mipmap(&self.bind, u32::from(self.layout.levels)) };
        assert_eq!(made, 1, "the back end made the chain");
    }
}

const FILL: u8 = 0xee;

fn all(bytes: &[u8], value: u8) -> bool {
    !bytes.is_empty() && bytes.iter().all(|&b| b == value)
}

fn mip_chains() -> (u32, u32) {
    let (mut made, mut refused) = (0u32, 0u32);
    // SAFETY: two writable counters.
    unsafe { gc_backend_mip_chains(&mut made, &mut refused) };
    (made, refused)
}

/* ---- a render still in flight ------------------------------------------ */

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One quad drawn into the window, its kick left open: the kick's id, which
/// stands for a render of the textures above (what the stand-in writes for it
/// is what a test armed).
fn open_kick() -> u32 {
    let vs = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    let kick = gc_kick_id();
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    assert!(gc_kick_pending(kick), "the kick is still to complete");
    kick
}

/* ---- the cases ---------------------------------------------------------- */

/// An owned RGBA8 chain, then level 1 read with no render named: the read
/// waits for the chain's kick and gives the chain's texels.
#[test]
fn a_read_after_a_chain_waits_for_the_chain() {
    on_gc7000(|| {
        let t = owned_tex(GLES_TEXFMT_RGBA8, 5, 0x10);
        t.arm(1, 0x7c);
        let (made, _) = mip_chains();
        t.generate();
        assert_eq!(mip_chains().0, made + 1, "a GPU chain");
        assert_eq!(t.bind.target_kick, 0, "no render is named");
        assert_eq!(t.peek(1), 0x10, "the chain has not landed before the read");
        let (ok, got) = t.read(1, 4, TexelAspect::default());
        assert!(ok && all(&got, 0x7c), "level 1 is the chain's: {ok} {:02x?}", &got[..4]);
    });
}

/// Chains of two textures, then the first one's level 1 read first: its
/// chain is still remembered.
#[test]
fn an_older_chain_is_still_waited_for() {
    on_gc7000(|| {
        let a = owned_tex(GLES_TEXFMT_RGBA8, 5, 0x10);
        let b = owned_tex(GLES_TEXFMT_RGBA8, 5, 0x20);
        a.arm(1, 0x7c);
        a.generate();
        b.arm(1, 0x3b);
        b.generate();
        assert_eq!((a.peek(1), b.peek(1)), (0x10, 0x20), "neither chain has landed");
        let (ok, got) = a.read(1, 4, TexelAspect::default());
        assert!(ok && all(&got, 0x7c), "A's chain: {ok} {:02x?}", &got[..4]);
        let (ok, got) = b.read(1, 4, TexelAspect::default());
        assert!(ok && all(&got, 0x3b), "B's chain: {ok} {:02x?}", &got[..4]);
    });
}

/// A chain the CPU filters, since level 1 is attached to a framebuffer, while
/// a render of level 0 is in the open kick: glGenerateMipmap waits for it and
/// level 1 is filtered from the rendered texels.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_cpu_chain_waits_for_the_render_into_level_0() {
    on_gc7000(|| {
        let (mut name, mut fbs) = (0, [0; 2]);
        let side = SIDE as GLsizei;
        // SAFETY: plain GL calls; no texels are passed.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_2D, name);
            let rgba = GL_RGBA as GLint;
            glTexImage2D(GL_TEXTURE_2D, 0, rgba, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            glGenerateMipmap(GL_TEXTURE_2D);
            glGenFramebuffers(2, fbs.as_mut_ptr());
            for (level, &fb) in fbs.iter().enumerate().rev() {
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                let at = GL_COLOR_ATTACHMENT0;
                glFramebufferTexture2D(GL_FRAMEBUFFER, at, GL_TEXTURE_2D, name, level as GLint);
            }
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        /* level 0 is bound: a first render, so the one that counts converts
         * no texel on the CPU */
        open_kick();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        let t = &yakogl::gl::context::current().expect("the context").objs_ref().textures[name as usize];
        let layout = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, SIDE, SIDE, 1, 5).expect("an owned class");
        let bind = GlesTextureBind { bytes: layout.bytes, mip_levels: 5, ..yakogl::gl::draw::texture_bind_2d(t) };
        let t = Tex { bind, layout };
        open_kick();
        t.arm(0, 0xc4);
        let chains = mip_chains();
        // SAFETY: plain GL calls.
        unsafe {
            glGenerateMipmap(GL_TEXTURE_2D);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        assert_eq!(mip_chains(), chains, "the GPU is not asked: the CPU filtered it");
        let (ok, got) = t.read(1, 4, TexelAspect::default());
        assert!(ok && all(&got, 0xc4), "level 1 from the rendered level 0: {ok} {:02x?}", &got[..4]);
    });
}

/// With every wait failing, `read_texels` of level `l` of `t` answers false
/// and leaves the destination as it was. With the waits working again it
/// answers true (the read itself is one this binding allows).
fn check_failed_wait(t: &Tex, l: u8, bpp: usize, aspect: TexelAspect) {
    with_platform(|p| p.fail_wait = true);
    let (ok, got) = t.read(l, bpp, aspect);
    assert!(all(&got, FILL), "the destination keeps its fill: {:02x?}", &got[..bpp]);
    assert!(!ok, "nothing was read");
    with_platform(|p| p.fail_wait = false);
    let (ok, got) = t.read(l, bpp, aspect);
    assert!(ok && !all(&got, FILL), "the control: the same read with waits that work");
}

#[test]
fn a_failed_wait_for_a_chain_leaves_the_destination_alone() {
    on_gc7000(|| {
        let t = owned_tex(GLES_TEXFMT_RGBA8, 5, 0x10);
        t.arm(1, 0x7c);
        t.generate();
        check_failed_wait(&t, 1, 4, TexelAspect::default());
    });
}

#[test]
fn a_failed_wait_for_a_128_bit_render_leaves_the_destination_alone() {
    on_gc7000(|| {
        let mut t = owned_tex(GLES_TEXFMT_RGBA32F, 1, 0x10);
        t.arm(0, 0x3d);
        t.bind.target_kick = open_kick();
        check_failed_wait(&t, 0, 16, TexelAspect::default());
    });
}

#[test]
fn a_failed_wait_for_a_depth_render_leaves_the_destination_alone() {
    on_gc7000(|| {
        let mut t = owned_tex(GLES_TEXFMT_D24S8, 1, 0x10);
        t.arm(0, 0x3d);
        t.bind.target_kick = open_kick();
        check_failed_wait(&t, 0, 4, TexelAspect::Depth);
    });
}
