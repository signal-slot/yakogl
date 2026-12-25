// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): one draw that samples more cube maps
//! than the tiled-copy budget holds keeps a tiled copy for every one of them.
//!
//! dEQP-GLES3 texture.units' many-cube draws (all_units.only_cube.0-3,
//! all_units.mixed.3 and .7, 2_units.only_cube.3) failed on the X2 with
//! 'Image comparison failed' (tools/cts/x2-gles3-families/gc-units-cube-mixed.txt,
//! gc-units-cube-residual.txt; issue #24). Each of those cubes is sampled
//! from its tiled copy (the old twin, since deleted), and the copies shared a
//! 16 MiB budget. Making room for the copy of a later unit freed, least
//! recently used first, the copies the same draw had just made for its
//! earlier units: their last kick had completed (or they had none yet), so
//! nothing held them. The descriptors of those units then named the linear
//! storage, which the texture unit steps through with the wrong face
//! offsets.
//!
//! Mesa's etnaviv has no such budget: each such texture is its own TILED
//! resource (etnaviv_resource.c etna_resource_alloc,
//! etnaviv_texture.c etna_texture_handle_incompatible), so its descriptor
//! reads TYPE CUBE_MAP, ADDRESSING TILED for every unit of the draw. This
//! file draws eight 256x256 RGBA16F cubes (3 MiB of copy each) in one draw
//! on the stand-in OSAL and checks that every slot's descriptor is that, and
//! that every face of every slot's level 0 holds its own texture's texels,
//! 4x4-tiled.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_gc_units_cube
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_spec_cube7_gc.rs) -------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    kicks: Vec<Vec<u32>>,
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
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
            p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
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
        let Some(a) = p.allocs.get(&k.stream_gpu) else {
            p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
            return -22;
        };
        // SAFETY: the allocation holds at least `stream_bytes` bytes.
        let words: &[u32] =
            unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
        p.kicks.push(words.to_vec());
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

/// `n` bytes of the stand-in's memory at GPU address `gpu`.
fn read_gpu(gpu: u64, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back().unwrap_or_else(|| panic!("no allocation at 0x{gpu:x}"));
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} runs off the allocation at 0x{base:x} ({} bytes)", a.size);
        // SAFETY: inside the allocation (checked just above).
        unsafe { core::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

fn words_at(gpu: u64, n: usize) -> Vec<u32> {
    let b = read_gpu(gpu, n * 4);
    let (words, _) = b.as_chunks::<4>();
    words.iter().map(|c| u32::from_le_bytes(*c)).collect()
}

/// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
fn writes(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                if let Some(v) = words.get(i + 1 + k) {
                    out.push((base + 4 * k as u32, *v));
                }
            }
            i += 1 + count;
            continue;
        }
        i += match w & 0xf800_0000 {
            GC_OP_DRAW_INSTANCED => 4,
            GC_OP_STALL => 2,
            _ => 1,
        };
    }
    out
}

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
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
    let faults = with_platform(|p| {
        /* leaked, not freed, as in gc_npot_repeat.rs: addresses keep counting up */
        for (_, a) in core::mem::take(&mut p.allocs) {
            core::mem::forget(a.mem);
        }
        core::mem::take(&mut p.faults)
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
}

/* ---- GL plumbing -------------------------------------------------------- */

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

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

/* ---- the case ----------------------------------------------------------- */

/// Cubes the draw samples, and their face size: eight copies of
/// 6 x 256 x 256 x 8 bytes are 24 MiB, over the 16 MiB budget.
const UNITS: u32 = 8;
const SIZE: u32 = 256;

/// Eight samplerCube units summed, as texture.units' fragment shader does.
fn program() -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    for u in 0..UNITS {
        fs += &format!("uniform highp samplerCube s{u};\n");
    }
    fs += "out vec4 o;\nvoid main() {\n  vec3 d = vec3(0.3, 0.5, 0.7);\n  o = vec4(0.0)";
    for u in 0..UNITS {
        fs += &format!(" + texture(s{u}, d)");
    }
    fs += ";\n}\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One quad with program `p`, sampler `s<u>` on unit `u`: the last kick's writes.
fn draw(p: GLuint) -> Vec<(u32, u32)> {
    let kicks0 = with_platform(|p| p.kicks.len());
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, 64, 64);
        glUseProgram(p);
        for u in 0..UNITS {
            let name = CString::new(format!("s{u}")).unwrap();
            glUniform1i(glGetUniformLocation(p, name.as_ptr()), u as GLint);
        }
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("draw");
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let stream = with_platform(|p| {
        assert!(p.kicks.len() > kicks0, "the quad produced no kick");
        p.kicks.last().cloned().unwrap()
    });
    writes(&stream)
}

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/// Channel `c` of texel (x, y) of `face` of cube `unit`: a finite half
/// float (1.0 and up) that names all four, distinct over the whole draw.
fn texel(unit: u32, face: u32, x: u32, y: u32, c: u32) -> u16 {
    let v = match c {
        0 => unit * 8 + face,
        1 => x,
        2 => y,
        _ => 0x2a,
    };
    (0x3c00 + v) as u16
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of 8-byte texels.
fn tiled_at(x: u32, y: u32, tw: u32) -> u32 {
    ((y / 4) * (tw / 4) + x / 4) * 16 * 8 + (y % 4) * 4 * 8 + (x % 4) * 8
}

#[test]
fn eight_rgba16f_cubes_in_one_draw_are_each_sampled_from_their_own_tiled_storage() {
    on_gc7000(|| {
        // SAFETY: plain GL calls; each image holds SIZE x SIZE RGBA16F texels.
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            for u in 0..UNITS {
                let mut t: GLuint = 0;
                glGenTextures(1, &mut t);
                glActiveTexture(GL_TEXTURE0 + u);
                glBindTexture(GL_TEXTURE_CUBE_MAP, t);
                for face in 0..6 {
                    let mut img = Vec::with_capacity((SIZE * SIZE * 8) as usize);
                    for y in 0..SIZE {
                        for x in 0..SIZE {
                            for c in 0..4 {
                                img.extend(texel(u, face, x, y, c).to_le_bytes());
                            }
                        }
                    }
                    glTexImage2D(
                        GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                        0,
                        GL_RGBA16F as GLint,
                        SIZE as GLsizei,
                        SIZE as GLsizei,
                        0,
                        GL_RGBA,
                        GL_HALF_FLOAT,
                        img.as_ptr().cast(),
                    );
                    no_error(&format!("glTexImage2D unit {u} face {face}"));
                }
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
                glTexParameteri(GL_TEXTURE_CUBE_MAP, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
            }
        }
        no_error("textures");
        let p = program();
        /* twice: the second draw finds the first one's copies, whose kick has
         * completed, and must not trade them for each other either */
        for pass in 0..2 {
            let stream = draw(p);
            let mut seen = [false; UNITS as usize];
            for slot in 0..UNITS {
                let d = descriptor(&stream, slot).unwrap_or_else(|| panic!("pass {pass}: a descriptor in slot {slot}"));
                assert_eq!(
                    d[GC_TEXDESC_CONFIG0 as usize / 4] & (texdesc_type(0xf) | texdesc_addressing_mode(0x3)),
                    texdesc_type(GC_TEX_TYPE_CUBE_MAP) | texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                    "pass {pass} slot {slot}: a TILED cube, as etnaviv's descriptor for its TILED resource"
                );
                assert_eq!(
                    d[GC_TEXDESC_SIZE as usize / 4],
                    texdesc_size_width(SIZE) | texdesc_size_height(SIZE),
                    "pass {pass} slot {slot}: the level-0 size"
                );
                let a0 = u64::from(d[texdesc_lod_addr(0) as usize / 4]);
                let layer = u64::from(SIZE * SIZE * 8);
                /* whose texels: channel 0 of face 0's first texel */
                let first = read_gpu(a0, 2);
                let unit = (u32::from(u16::from_le_bytes([first[0], first[1]])) - 0x3c00) / 8;
                assert!(unit < UNITS, "pass {pass} slot {slot}: no cube's texel at level 0 (0x{a0:x})");
                assert!(!seen[unit as usize], "pass {pass}: two slots sample cube {unit}");
                seen[unit as usize] = true;
                for face in 0..6 {
                    for (x, y) in [(0, 0), (5, 3), (SIZE - 1, 7), (17, SIZE - 1), (SIZE - 1, SIZE - 1)] {
                        let at = a0 + u64::from(face) * layer + u64::from(tiled_at(x, y, SIZE));
                        let want: Vec<u8> = (0..4).flat_map(|c| texel(unit, face, x, y, c).to_le_bytes()).collect();
                        assert_eq!(
                            read_gpu(at, 8),
                            want,
                            "pass {pass} slot {slot} (cube {unit}) face {face} ({x}, {y})"
                        );
                    }
                }
            }
        }
    });
}
