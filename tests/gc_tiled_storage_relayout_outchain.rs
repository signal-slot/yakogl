// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a level kept across a re-layout that
//! the new chain's first layout does not hold (issue #24,
//! docs/notes/gc-tiled-storage.md section 2 row 15). A cube gets a 2x2
//! level 1 first (the 4x4 chain it implies), then a 5x5 level 0: the GL
//! core lays the cube out again for 5x5 (`relayout_keeping_levels`). GL
//! keeps level 1, which is 2x2 in the 5x5 chain too (ES 3.0 3.8.3: an
//! image is specified per level, and level 0's does not replace the
//! others). The 5x5 layout is one level until a level above it comes
//! (`grow_npot_chain`), so level 1 had no place in it: the linear chain
//! wrote it at `level_off[1]` and told the back end two levels of a
//! one-level chain, an owned layout had no level 1 to tile it into, and the
//! next level's grow dropped it on both. Now a kept level above 0 lays the
//! whole non-power-of-two chain out, and level 1 keeps its texels.
//!
//! Each case runs the same uploads twice, owned storage off (the GL core's
//! linear chain) and on (`vivante::owned::set_enabled(true)`), and checks:
//!
//! - every step reports the GL error it does on the other path, and the
//!   texture's record (defined levels, chain, levels told the back end) is
//!   the same on both; no step tells the back end more levels than its
//!   chain has;
//! - every allocation's 4 KiB guard past its end is untouched when it is
//!   freed and at teardown: no write ran past the storage;
//! - every level the final record defines reads back (glReadPixels of the
//!   level attached to a framebuffer) the same on both paths, and in the
//!   cases GL settles here, the texels last uploaded to it.
//!
//! The shapes: the cube in RGBA8 (owned: every cube) and a 2D texture in
//! RGBA16F (owned: every 64-bit texel texture), with and without the level
//! 2 that completes the chain; each again with a second level 0 of 4x4
//! after the 5x5, whose chain holds level 1 once more; and a 2D array of
//! three layers with the same uploads through glTexImage3D.
//!
//! What the GL core does where it parts from GL, the same on both paths
//! (pinned as owned = linear only, so a fix of the GL core changes no line
//! here): a level 0 respecified at another size drops the other levels
//! (the 4x4 after the 5x5 leaves level 1 undefined), and glTexImage3D
//! refuses a 2D array's level above 0 before its level 0
//! (GL_INVALID_VALUE), so an array never reaches the shape.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_relayout_outchain
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA8};
use yakogl::backend::{GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::context::GlTexture;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_relayout.rs) ------- */

/// Bytes past each allocation's end, filled with [`CANARY`] and checked
/// when it is freed and at teardown: a write past the storage shows there.
const GUARD: usize = 4096;
const CANARY: u8 = 0xa5;

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

impl Alloc {
    fn guard_intact(&self) -> bool {
        // SAFETY: `mem` holds size + GUARD bytes (rounded up to whole u64s).
        let bytes = unsafe { core::slice::from_raw_parts(self.mem.as_ptr() as *const u8, self.size + GUARD) };
        bytes[self.size..].iter().all(|&b| b == CANARY)
    }
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
static SERIAL: Mutex<()> = Mutex::new(());

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut mem = vec![0u64; (size + GUARD).div_ceil(8)].into_boxed_slice();
        // SAFETY: `mem` holds size + GUARD bytes.
        unsafe { core::ptr::write_bytes((mem.as_mut_ptr() as *mut u8).add(size), CANARY, GUARD) };
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += ((size + GUARD) as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if m.impl_.is_null() {
            return;
        }
        match p.allocs.remove(&m.gpu) {
            None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
            Some(a) if !a.guard_intact() => {
                p.faults.push(format!("a write past the {}-byte allocation at 0x{:x}", a.size, m.gpu))
            }
            Some(_) => {}
        }
    });
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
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
        p.fence
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.fence)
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage `owned_on`, and a fresh 64x64 context; its result back.
fn on_gc7000<R>(owned_on: bool, case: impl FnOnce() -> R) -> R {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage */
        owned::set_enabled(owned_on);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        c
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(false);
    let faults = with_platform(|p| {
        let mut faults = core::mem::take(&mut p.faults);
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (gpu, a) in core::mem::take(&mut p.allocs) {
            if !a.guard_intact() {
                faults.push(format!("a write past the {}-byte allocation at 0x{gpu:x}", a.size));
            }
            core::mem::forget(a.mem);
        }
        faults
    });
    let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(faults.is_empty(), "the back end broke the OSAL contract (owned {owned_on}): {faults:?}");
    r
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the textures ------------------------------------------------------- */

/// A texel format of this file.
#[derive(Clone, Copy)]
struct Format {
    internal: GLenum,
    data_type: GLenum,
    texfmt: u8,
    /// RGBA16F: uploaded as halves, read back as floats.
    half: bool,
}

const RGBA8: Format =
    Format { internal: GL_RGBA8, data_type: GL_UNSIGNED_BYTE, texfmt: GLES_TEXFMT_RGBA8, half: false };
/// 64-bit texels: an owned 2D texture.
const RGBA16F: Format =
    Format { internal: GL_RGBA16F, data_type: GL_HALF_FLOAT, texfmt: GLES_TEXFMT_RGBA16F, half: true };

/// The four channels of texel (x, y) of layer `layer` of level `l` from
/// upload `step`: they name all of those, and each is exact in a byte and
/// in a half (1 + n/1024).
fn value(step: u32, l: u32, layer: u32, x: u32, y: u32) -> [u32; 4] {
    [step * 16 + l, layer + 1, x + 1, y + 1]
}

/// The `w x h` image of one layer: as GL takes it (`read` false), or as
/// glReadPixels gives it back (`read` true: a half read as a float).
fn image(f: Format, step: u32, l: u32, layer: u32, (w, h): (u32, u32), read: bool) -> Vec<u8> {
    let channel = |n: u32| -> Vec<u8> {
        match (f.half, read) {
            (false, _) => vec![(n ^ 0x40) as u8],
            (true, false) => ((0x3c00 + n) as u16).to_le_bytes().to_vec(),
            (true, true) => (1.0f32 + n as f32 / 1024.0).to_ne_bytes().to_vec(),
        }
    };
    (0..h).flat_map(|y| (0..w).flat_map(move |x| value(step, l, layer, x, y))).flat_map(channel).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Tex2D,
    Cube,
    Array,
}

impl Kind {
    fn target(self) -> GLenum {
        match self {
            Kind::Tex2D => GL_TEXTURE_2D,
            Kind::Cube => GL_TEXTURE_CUBE_MAP,
            Kind::Array => GL_TEXTURE_2D_ARRAY,
        }
    }

    fn type_(self) -> u8 {
        match self {
            Kind::Tex2D => GLES_TEXTYPE_2D,
            Kind::Cube => GLES_TEXTYPE_CUBE,
            Kind::Array => GLES_TEXTYPE_2D_ARRAY,
        }
    }

    fn layers(self) -> u32 {
        match self {
            Kind::Tex2D => 1,
            Kind::Cube => 6,
            Kind::Array => 3,
        }
    }
}

/// Upload `step`: level `l` at `w x h` (every face of a cube, every layer
/// of an array); the GL error it raised.
fn upload(k: Kind, f: Format, step: u32, l: u32, (w, h): (u32, u32)) -> GLenum {
    let (li, wi, hi) = (l as GLint, w as GLsizei, h as GLsizei);
    let internal = f.internal as GLint;
    // SAFETY: plain GL calls; each image holds the texels of its size.
    unsafe {
        match k {
            Kind::Tex2D => {
                let img = image(f, step, l, 0, (w, h), false);
                glTexImage2D(GL_TEXTURE_2D, li, internal, wi, hi, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
            }
            Kind::Cube => {
                for face in 0..6 {
                    let img = image(f, step, l, face, (w, h), false);
                    let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                    glTexImage2D(target, li, internal, wi, hi, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
                }
            }
            Kind::Array => {
                let d = k.layers();
                let img: Vec<u8> = (0..d).flat_map(|n| image(f, step, l, n, (w, h), false)).collect();
                let (target, di) = (GL_TEXTURE_2D_ARRAY, d as GLsizei);
                glTexImage3D(target, li, internal, wi, hi, di, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
            }
        }
        glGetError()
    }
}

/// The texture's record after a step.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Record {
    /// The GL error of the step.
    error: GLenum,
    level_defined: u16,
    chain_levels: u8,
    /// The levels the back end is told the texture has.
    levels: u8,
}

/// The one live texture of `k`'s target in the current context.
fn live(k: Kind) -> &'static GlTexture {
    let c = yakogl::gl::context::current().expect("a current context");
    let mut live = c.objs_ref().textures.iter().filter(|x| x.used && x.target == k.target());
    let t = live.next().expect("the texture");
    assert!(live.next().is_none(), "one texture of the target alive");
    t
}

/// glReadPixels of layer `layer` of level `l` (`w x h`) attached to a
/// framebuffer; `None` when the framebuffer is not complete.
fn read_level(k: Kind, f: Format, name: GLuint, l: u32, layer: u32, (w, h): (u32, u32)) -> Option<Vec<u8>> {
    let mut fb: GLuint = 0;
    let mut out = vec![0xeeu8; (w * h * if f.half { 16 } else { 4 }) as usize];
    let li = l as GLint;
    // SAFETY: plain GL calls; `out` holds h rows of w pixels of the type's
    // size, PACK_ALIGNMENT 4.
    let complete = unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match k {
            Kind::Tex2D => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, li),
            Kind::Cube => {
                let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer;
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, face, name, li)
            }
            Kind::Array => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, li, layer as GLint),
        }
        let complete = glCheckFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE;
        if complete {
            glPixelStorei(GL_PACK_ALIGNMENT, 4);
            let ty = if f.half { GL_FLOAT } else { GL_UNSIGNED_BYTE };
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, ty, out.as_mut_ptr().cast());
        }
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        complete
    };
    no_error(&format!("read level {l} layer {layer}"));
    complete.then_some(out)
}

/// What a run gives: the record after each step, and what each layer of
/// each level the final record defines reads back.
#[derive(PartialEq, Debug)]
struct Outcome {
    records: Vec<Record>,
    texels: BTreeMap<(u32, u32), Option<Vec<u8>>>,
}

/// Make a texture of `k`, run `uploads` (`(level, (w, h))`, in order) with
/// owned storage `owned_on`, then read back every layer of every level
/// its final record defines, at the sizes of the chain of its last level 0
/// (`size0`).
fn run(owned_on: bool, k: Kind, f: Format, uploads: &[(u32, (u32, u32))], size0: (u32, u32)) -> Outcome {
    on_gc7000(owned_on, || {
        let mut name: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glGenTextures(1, &mut name);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(k.target(), name);
        }
        let mut records = Vec::new();
        for (step, &(l, size)) in uploads.iter().enumerate() {
            let error = upload(k, f, step as u32, l, size);
            let t = live(k);
            let r = Record { error, level_defined: t.level_defined, chain_levels: t.chain_levels, levels: t.levels };
            assert!(
                r.levels <= r.chain_levels.max(1),
                "owned {owned_on}, step {step}: the back end told {} levels of a {}-level chain",
                r.levels,
                r.chain_levels
            );
            records.push(r);
        }
        let t = live(k);
        if owned_on {
            let layout = owned::layout_of(k.type_(), f.texfmt, t.width, t.height, k.layers(), t.chain_levels)
                .expect("owned storage for the texture");
            assert!(
                t.mem.size >= layout.bytes as usize,
                "storage of {} bytes for a {}-byte layout",
                t.mem.size,
                layout.bytes
            );
        }
        let defined = t.level_defined;
        let mut texels = BTreeMap::new();
        for l in (0..16).filter(|l| defined >> l & 1 != 0) {
            let size = ((size0.0 >> l).max(1), (size0.1 >> l).max(1));
            for layer in 0..k.layers() {
                texels.insert((l, layer), read_level(k, f, name, l, layer, size));
            }
        }
        // SAFETY: a plain GL call.
        unsafe { glDeleteTextures(1, &name) };
        no_error("glDeleteTextures");
        Outcome { records, texels }
    })
}

/// [`run`] with owned storage off and on: the two give the same records
/// and texels. The owned run's outcome back.
fn same_on_both_paths(k: Kind, f: Format, uploads: &[(u32, (u32, u32))], size0: (u32, u32)) -> Outcome {
    let linear = run(false, k, f, uploads, size0);
    let owned = run(true, k, f, uploads, size0);
    assert_eq!(owned.records, linear.records, "{k:?}: the records, owned and linear");
    for (key, lin) in &linear.texels {
        assert!(lin == &owned.texels[key], "{k:?} level {} layer {}: owned reads what linear reads", key.0, key.1);
    }
    assert_eq!(owned.texels.len(), linear.texels.len(), "{k:?}: the levels read back");
    owned
}

/// The uploads of the shape: level 1 at 2x2 (a 4x4 chain), then level 0 at
/// 5x5 (laid out again; level 1 is 2x2 in its chain as well).
const OUT_OF_CHAIN: [(u32, (u32, u32)); 2] = [(1, (2, 2)), (0, (5, 5))];

/// The shape, then `more`: no error at any step, level 1 kept in the 5x5
/// chain from the first upload, and every level of the final chain holds
/// the texels last uploaded to it on both paths.
fn keeps_level_1(k: Kind, f: Format, more: &[(u32, (u32, u32))]) {
    let uploads: Vec<_> = OUT_OF_CHAIN.iter().chain(more).copied().collect();
    let got = same_on_both_paths(k, f, &uploads, (5, 5));
    for (step, r) in got.records.iter().enumerate() {
        assert_eq!(r.error, GL_NO_ERROR, "{k:?} step {step}");
    }
    let after_level_0 = got.records[1];
    assert_eq!(after_level_0.level_defined, 0b11, "{k:?}: levels 0 and 1 defined after the 5x5 level 0");
    assert_eq!(after_level_0.chain_levels, 3, "{k:?}: the 5x5 chain laid out whole for the kept level 1");
    let want_levels = 2 + more.len() as u32;
    assert_eq!(got.texels.len() as u32, want_levels * k.layers(), "{k:?}: every level read back");
    for (&(l, layer), texels) in &got.texels {
        let step = uploads.iter().rposition(|&(ul, _)| ul == l).expect("an upload of the level") as u32;
        let want = image(f, step, l, layer, ((5 >> l).max(1), (5 >> l).max(1)), true);
        let got = texels.as_ref().unwrap_or_else(|| panic!("{k:?} level {l} layer {layer}: attachable"));
        assert!(got == &want, "{k:?} level {l} layer {layer}: the texels of upload {step}");
    }
}

#[test]
fn a_cube_relaid_out_by_a_5x5_level_0_keeps_its_2x2_level_1() {
    keeps_level_1(Kind::Cube, RGBA8, &[]);
}

#[test]
fn a_cube_completed_after_the_relayout_keeps_level_1() {
    keeps_level_1(Kind::Cube, RGBA8, &[(2, (1, 1))]);
}

#[test]
fn a_64_bit_2d_texture_relaid_out_by_a_5x5_level_0_keeps_its_2x2_level_1() {
    keeps_level_1(Kind::Tex2D, RGBA16F, &[]);
}

#[test]
fn a_64_bit_2d_texture_completed_after_the_relayout_keeps_level_1() {
    keeps_level_1(Kind::Tex2D, RGBA16F, &[(2, (1, 1))]);
}

/// The shape, then a 4x4 level 0 (a chain that holds a 2x2 level 1 again)
/// and its 1x1 level 2: owned and linear agree step by step. The GL core
/// drops the other levels when a defined level 0 changes size, so level 1
/// is undefined at the end on both paths (GL would keep it).
fn second_level_0(k: Kind, f: Format) {
    let more = [(0, (4, 4)), (2, (1, 1))];
    let uploads: Vec<_> = OUT_OF_CHAIN.iter().chain(&more).copied().collect();
    let got = same_on_both_paths(k, f, &uploads, (4, 4));
    for (step, r) in got.records.iter().enumerate() {
        assert_eq!(r.error, GL_NO_ERROR, "{k:?} step {step}");
    }
}

#[test]
fn a_cube_with_a_second_level_0_is_the_same_owned_and_linear() {
    second_level_0(Kind::Cube, RGBA8);
}

#[test]
fn a_64_bit_2d_texture_with_a_second_level_0_is_the_same_owned_and_linear() {
    second_level_0(Kind::Tex2D, RGBA16F);
}

/// The same uploads on a 2D array of three layers, completed by level 2,
/// and with a second level 0: glTexImage3D refuses the level 1 before
/// level 0 on both paths, so the array never holds an out-of-chain level;
/// owned and linear agree step by step.
#[test]
fn a_2d_array_with_the_same_uploads_is_the_same_owned_and_linear() {
    same_on_both_paths(Kind::Array, RGBA8, &[(1, (2, 2)), (0, (5, 5)), (2, (1, 1))], (5, 5));
    same_on_both_paths(Kind::Array, RGBA8, &[(1, (2, 2)), (0, (5, 5)), (0, (4, 4)), (2, (1, 1))], (4, 4));
}
