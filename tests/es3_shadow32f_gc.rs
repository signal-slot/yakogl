// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a shadow look-up on a DEPTH_COMPONENT32F or
//! DEPTH32F_STENCIL8 texture compares in the shader, unclamped.
//!
//! The Armadillo-X2 slice tools/cts/log/2026-12-25-x2-gles3-e75894ea-rows86-91
//! (measured on the X2) left only the `*_depth_component32f` cases of
//! dEQP-GLES3 texture.shadow failing, with wrong compare values (fixed by
//! 10850951c, the change this file pins). The texture
//! engine compares on the D24X8 words of the owned D24S8 storage
//! (docs/notes/gc-shadow-compare.md section 9), which clamps the texel and
//! the reference to [0, 1] and holds 24 bits; ES 3.0.6 3.8.15.1 clamps neither for float depth, and dEQP's
//! float cases have texels down to -0.5 and references -0.1 and 1.1
//! (es3fTextureShadowTests.cpp). Now, as Mesa's etnaviv does for its
//! emulated `Z32_FLOAT` (`shadow_compare_no_clamp`), the GL core keys the
//! unit of such a texture into the stage's per-draw key
//! (`Wide128Planes::cmp_mask`), the compiler makes each shadow look-up on it
//! a plain look-up and a float compare (`shaderc::online::vivante::shadow_cmp`),
//! and the back end samples the owned D24S8 storage in place (a float depth
//! is stored there as a 24-bit depth, as GL stores any depth written to the
//! storage, so the compare is the shader's, the texel the storage holds).
//! Note section 10.
//!
//! The host read-back is black, so the values are checked on the IR the
//! compiler selects from, run in the reference evaluator (`eval`) against a
//! texture model: GL's `ref FUNC texel` for every function, with texels and
//! references outside [0, 1] and a difference finer than 24 bits. The words
//! are checked decoded (a `texld` with no reference in SRC2, and no look-up
//! at all for NEVER and ALWAYS), and a draw through the GL API on a stand-in
//! OSAL, with owned storage switched on, shows the key and the descriptor
//! (D24X8 over the owned storage's words), while a DEPTH_COMPONENT24
//! texture keeps the engine compare unkeyed. What the texture engine returns is the board's to show
//! (target x2).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_shadow32f_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use yakogl::backend::{GLES_TEXFMT_D24S8, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
use yakogl::shaderc::online::eval::{self, Inputs, Texture};
use yakogl::shaderc::online::ir::IoSlot;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::texref::{Level, MinFilter};
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::shadow_cmp::compare_in_shader;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{release_shader, wide128_variant, LodKey, ShcShader, Wide128Planes, SHC_STAGE_FRAGMENT};
use yakogl::vivante::depth_sample::GC_TEX_FORMAT_D24X8;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/es3_lod_range_gc.rs) ---------------- */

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
/// Serialises the tests: the OSAL pointer, the back end, `g_backend` and
/// the compiler's keep arena (which every compile resets) are
/// process-global.
static COMPILING: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|e| e.into_inner())
}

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
    // SAFETY: the guard serialises the tests; the tables are statics.
    let (ctx, was) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage: a depth texture is owned D24S8 */
        let was = owned::set_enabled(true);
        let c = yakogl::gl::context::gl_context_create(64, 64);
        assert!(!c.is_null(), "context pool exhausted");
        (c, was)
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
    // SAFETY: the context made above.
    unsafe {
        yakogl::gl::context::gl_context_destroy(ctx);
        yakogl::vivante::backend::gc_shutdown();
    }
    owned::set_enabled(was);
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

/* ---- the values: the compiler's IR in the reference evaluator ----------- */

/// GL's functions in `compare_op` order (GL function less GL_NEVER).
const FUNCS: [GLenum; 8] = [GL_NEVER, GL_LESS, GL_EQUAL, GL_LEQUAL, GL_GREATER, GL_NOTEQUAL, GL_GEQUAL, GL_ALWAYS];

/// GL's `ref FUNC texel` (ES 3.0.6 table 3.20), nothing clamped (float depth).
fn gl_compare(func: GLenum, r: f32, t: f32) -> bool {
    match func {
        GL_NEVER => false,
        GL_LESS => r < t,
        GL_EQUAL => r == t,
        GL_LEQUAL => r <= t,
        GL_GREATER => r > t,
        GL_NOTEQUAL => r != t,
        GL_GEQUAL => r >= t,
        _ => true,
    }
}

/// The same through the texture engine's D24X8 route: both clamped to
/// [0, 1] and rounded to 24 bits.
fn d24_compare(func: GLenum, r: f32, t: f32) -> bool {
    let q = |v: f32| (f64::from(v.clamp(0.0, 1.0)) * 16_777_215.0 + 0.5) as u32;
    let (r, t) = (q(r), q(t));
    match func {
        GL_NEVER => false,
        GL_LESS => r < t,
        GL_EQUAL => r == t,
        GL_LEQUAL => r <= t,
        GL_GREATER => r > t,
        GL_NOTEQUAL => r != t,
        GL_GEQUAL => r >= t,
        _ => true,
    }
}

/// (reference, texel) pairs the D24X8 route gets wrong for some function:
/// dEQP's out-of-range references against texels of exactly 0 and 1, its
/// gradient texture's negative texels, and a reference one float step from
/// a texel of 0.5 on either side (2^-24 above, 2^-25 below: under half a
/// 24-bit step); and two it gets right. The texels are exact in f16, which
/// the evaluator's texture model asks for.
const PAIRS: [(f32, f32); 8] = [
    (-0.1, 0.0),
    (1.1, 1.0),
    (0.0, -0.5),
    (-0.1, -0.25),
    (0.5 + 1.0 / 16_777_216.0, 0.5),
    (0.5 - 1.0 / 33_554_432.0, 0.5),
    (0.25, 0.75),
    (0.5, 0.5),
];

/// The one-texel texture model of a `shape` look-up: (t, 0, 0, 1).
fn texel_model(shape: Shape, t: f32) -> Texture {
    let faces = match shape {
        Shape::D2 => 1,
        Shape::Cube => 6,
        Shape::D2Array => LAYERS,
    };
    Texture {
        cube: shape == Shape::Cube,
        min: MinFilter::Nearest,
        levels: vec![Level { width: 1, height: 1, faces: vec![vec![[t, 0.0, 0.0, 1.0]]; faces] }],
    }
}

/// A fragment shader writing `look` (a float) to red.
fn shadow_fs(sampler: &str, look: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nuniform highp {sampler} s;\nout vec4 o;\n\
         void main() {{ o = vec4({look}, 0.0, 0.0, 1.0); }}\n"
    )
}

/// The red `src` writes, its look-ups compared in the shader under `key`
/// (`None`: no key, the module as compiled), run against `tex` on unit 0.
fn run(src: &str, key: Option<Wide128Planes>, tex: Texture) -> Result<f32, String> {
    store::with_scratch(|a| {
        let text = a.alloc_str(src).map_err(|e| format!("{e:?}"))?;
        let mut l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("{e:?}"))?;
        if let Some(p) = key {
            l = compare_in_shader(a, l, p).map_err(|e| format!("{e:?}"))?;
        }
        let o = eval::run_with_textures(&l.module, &Inputs { io: &[], uniforms: &[] }, &[tex])?;
        o.output_f32(IoSlot::FragColor(0)).map(|v| v[0]).ok_or_else(|| "no colour stored".into())
    })
    .ok_or_else(|| "the scratch region is busy".to_string())?
}

fn lit(v: f32) -> String {
    format!("{v:e}")
}

/// Every function, on 2D, cube and 2D array, over [`PAIRS`]: the compared
/// look-up gives GL's unclamped answer, 1.0 or 0.0, where the D24X8 route
/// differs too.
#[test]
fn the_shader_compare_is_gls_unclamped_answer_for_every_function() {
    let _g = serial();
    let mut d24_wrong = 0;
    for (fi, &func) in FUNCS.iter().enumerate() {
        let key = Wide128Planes::NONE.with_compare(0, fi as u8);
        for (r, t) in PAIRS {
            for shape in [Shape::D2, Shape::Cube, Shape::D2Array] {
                let look = match shape {
                    Shape::D2 => format!("texture(s, vec3(0.5, 0.5, {}))", lit(r)),
                    Shape::Cube => format!("texture(s, vec4(1.0, 0.0, 0.0, {}))", lit(r)),
                    Shape::D2Array => format!("texture(s, vec4(0.5, 0.5, 1.0, {}))", lit(r)),
                };
                let src = shadow_fs(shape.sampler(), &look);
                let got = run(&src, Some(key), texel_model(shape, t)).unwrap_or_else(|e| panic!("{e}\n{src}"));
                let want = gl_compare(func, r, t);
                assert_eq!(got, if want { 1.0 } else { 0.0 }, "GL 0x{func:04x}, {shape:?}, ref {r}, texel {t}");
                d24_wrong += usize::from(shape == Shape::D2 && d24_compare(func, r, t) != want);
            }
        }
    }
    /* the pairs are the ones that matter: the old route misses some of each */
    assert!(d24_wrong > 0, "the pairs show nothing the D24X8 route gets wrong");
}

/// `textureProj` (2D): the reference is divided by q before the compare, and
/// `textureLod` and `textureOffset` keep their level and offset on the plain
/// look-up.
#[test]
fn projective_lod_and_offset_forms_compare_the_same() {
    let _g = serial();
    let key = Wide128Planes::NONE.with_compare(0, 1); /* GL_LESS */
    for (look, r) in [
        /* r = 1.1 * 2 / 2: above a texel of 1.0, unclamped */
        ("textureProj(s, vec4(1.0, 1.0, 2.2, 2.0))", 1.1f32),
        ("textureProj(s, vec4(1.0, 1.0, -0.2, 2.0))", -0.1),
        ("textureLod(s, vec3(0.5, 0.5, -0.1), 0.0)", -0.1),
        ("textureOffset(s, vec3(0.5, 0.5, 1.1), ivec2(0, 0))", 1.1),
    ] {
        for t in [0.0f32, 1.0, -0.5] {
            let src = shadow_fs("sampler2DShadow", look);
            let got = run(&src, Some(key), texel_model(Shape::D2, t)).unwrap_or_else(|e| panic!("{e}\n{src}"));
            assert_eq!(got, if r < t { 1.0 } else { 0.0 }, "{look}, texel {t}");
        }
    }
}

/// With no compare unit in the key (an empty key, or one for another unit)
/// the module is the one compiled: the shadow look-up is still there, which
/// the evaluator refuses by name (the texture engine compares it).
#[test]
fn a_key_without_this_unit_leaves_the_shadow_lookup() {
    let _g = serial();
    let src = shadow_fs("sampler2DShadow", "texture(s, vec3(0.5, 0.5, 0.5))");
    for key in [None, Some(Wide128Planes::NONE), Some(Wide128Planes::NONE.with_compare(3, 1))] {
        let e = run(&src, key, texel_model(Shape::D2, 0.25)).expect_err("a shadow look-up is not evaluated");
        assert!(e.contains("shadow"), "{key:?}: {e}");
    }
}

/* ---- the words: the variant the draw compiles ---------------------------- */

fn log_text(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|c| decode_instr(&c.try_into().unwrap()).expect("decodes")).collect()
}

fn lookups(code: &[Instr]) -> Vec<&Instr> {
    code.iter().filter(|i| i.get("TEX_ID").is_some()).collect()
}

/// `src` compiled as glCompileShader does, then as the draw's variant under
/// `key`: the decoded words of both.
fn plain_and_keyed(src: &str, key: Wide128Planes) -> (Vec<Instr>, Vec<Instr>) {
    forget_compiled();
    let text = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(SHC_STAGE_FRAGMENT, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    assert_eq!(rc, 0, "{}\n{src}", log_text(&log));
    let plain = decoded(sh.usc_words());
    let mut out = ShcShader::ZERO;
    let rc = wide128_variant(&sh, key, LodKey::NONE, &mut out, &mut log);
    assert_eq!(rc, 0, "the keyed variant: {}\n{src}", log_text(&log));
    let keyed = decoded(out.usc_words());
    release_shader(&out);
    release_shader(&sh);
    (plain, keyed)
}

/// The plain program's shadow look-up hands the texture engine the
/// reference (SRC2); the keyed variant's look-up hands it none, and the
/// compare is the shader's own: a `cmp` with the condition after the
/// look-up (and its boolean made 0.0 / 1.0). NEVER and ALWAYS sample
/// nothing.
#[test]
fn the_keyed_variant_samples_without_a_reference_and_compares_after() {
    let _g = serial();
    for (sampler, look) in [LOOK_2D, LOOK_CUBE, LOOK_ARRAY] {
        let src = shadow_fs(sampler, look);
        for (fi, func) in FUNCS.iter().enumerate() {
            let (plain, keyed) = plain_and_keyed(&src, Wide128Planes::NONE.with_compare(0, fi as u8));
            let what = format!("{sampler}, GL 0x{func:04x}");
            let p = lookups(&plain);
            assert_eq!(p.len(), 1, "{what}: the plain program has one look-up");
            assert!(p[0].src(2).is_some(), "{what}: the plain look-up hands the engine the reference");
            let k = lookups(&keyed);
            if fi == 0 || fi == 7 {
                assert!(k.is_empty(), "{what}: a constant compare samples nothing: {:?}", names(&keyed));
                continue;
            }
            assert_eq!(k.len(), 1, "{what}: one look-up: {:?}", names(&keyed));
            assert_eq!(k[0].op().name, "texld", "{what}");
            assert!(k[0].src(2).is_none(), "{what}: no reference for the engine: {:?}", names(&keyed));
            assert_eq!(k[0].get("TEX_ID"), Some(0), "{what}: unit 0");
            let at = keyed.iter().position(|i| i.get("TEX_ID").is_some()).unwrap();
            assert!(
                keyed[at + 1..].iter().any(|i| i.op().name.starts_with("cmp")),
                "{what}: a compare after the look-up: {:?}",
                names(&keyed)
            );
        }
    }
}

fn names(code: &[Instr]) -> Vec<&'static str> {
    code.iter().map(|i| i.op().name).collect()
}

/* ---- through the GL core: the key and the descriptor --------------------- */

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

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
        assert_eq!(ok, 1, "the shader compiles: {text:?}");
        s
    }
}

fn program(sampler: &str, look: &str) -> GLuint {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &shadow_fs(sampler, look)));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        p
    }
}

/// The texture's shape and its shadow sampler in GLSL.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    D2,
    Cube,
    D2Array,
}

impl Shape {
    fn sampler(self) -> &'static str {
        match self {
            Shape::D2 => "sampler2DShadow",
            Shape::Cube => "samplerCubeShadow",
            Shape::D2Array => "sampler2DArrayShadow",
        }
    }
}

const LOOK_2D: (&str, &str) = ("sampler2DShadow", "texture(s, vec3(0.5, 0.5, 0.5))");
const LOOK_CUBE: (&str, &str) = ("samplerCubeShadow", "texture(s, vec4(1.0, 0.0, 0.0, 0.5))");
const LOOK_ARRAY: (&str, &str) = ("sampler2DArrayShadow", "texture(s, vec4(0.5, 0.5, 1.0, 0.5))");

/// The depth format of the draw.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Depth {
    /// DEPTH_COMPONENT32F, texel `i` `F32_TEXELS[i % 4]`
    F32,
    /// DEPTH32F_STENCIL8 with the same depths
    F32S8,
    /// DEPTH_COMPONENT24, GL_UNSIGNED_INT: 0 and 0xffffffff alternating
    U24,
}

/// Float depths outside [0, 1] and between 24-bit steps, as uploaded.
const F32_TEXELS: [f32; 4] = [-0.5, 0.25, 1.5, 0.5 + 1.0 / 16_777_216.0];
/// What the owned D24S8 storage holds of them (`owned::z24_of`: clamped to
/// [0, 1], rounded to the nearest 24-bit step, in bits 31..8, stencil 0):
/// -0.5 -> 0, 0.25 -> 0x400000, 1.5 -> 0xffffff, and 0.5 + 2^-24 (8388608.5
/// steps less a hair) -> 0x800000.
const F32_WORDS: [u32; 4] = [0, 0x4000_0000, 0xffff_ff00, 0x8000_0000];

/// The compare state of the draw.
#[derive(Clone, Copy, Debug)]
enum Compare {
    /// GL_COMPARE_REF_TO_TEXTURE with this function, on the texture
    Texture(GLenum),
    /// on a sampler object bound to unit 0, the texture's mode GL_NONE
    Sampler(GLenum),
}

/// What one draw wrote for slot 0 and the fragment stage's key.
struct Drawn {
    ctrl0: u32,
    config0: u32,
    config1: u32,
    texels: Vec<u32>,
    key: Wide128Planes,
}

const SIDE: i32 = 4;
const LAYERS: usize = 3;

fn draw_once(shape: Shape, depth: Depth, cmp: Compare) -> Drawn {
    let _g = serial();
    let (sampler, look) = match shape {
        Shape::D2 => LOOK_2D,
        Shape::Cube => LOOK_CUBE,
        Shape::D2Array => LOOK_ARRAY,
    };
    let mut out = None;
    on_gc7000(|| {
        let p = program(sampler, look);
        let kicks0 = with_platform(|p| p.kicks.len());
        let n = (SIDE * SIDE) as usize;
        let f32s: Vec<f32> = (0..n * 6).map(|i| F32_TEXELS[i % 4]).collect();
        /* DEPTH32F_STENCIL8's FLOAT_32_UNSIGNED_INT_24_8_REV: a float and a
         * word holding the stencil in its low 8 bits */
        let f32s8: Vec<u32> = f32s.iter().flat_map(|d| [d.to_bits(), 0x5a]).collect();
        let u24s: Vec<u32> = (0..n * 6).map(|i| if i % 2 == 0 { 0 } else { u32::MAX }).collect();
        let (internal, format, ty, data): (GLenum, GLenum, GLenum, *const c_void) = match depth {
            Depth::F32 => (GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, f32s.as_ptr().cast()),
            Depth::F32S8 => {
                (GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL, GL_FLOAT_32_UNSIGNED_INT_24_8_REV, f32s8.as_ptr().cast())
            }
            Depth::U24 => (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, u24s.as_ptr().cast()),
        };
        let target = match shape {
            Shape::D2 => GL_TEXTURE_2D,
            Shape::Cube => GL_TEXTURE_CUBE_MAP,
            Shape::D2Array => GL_TEXTURE_2D_ARRAY,
        };
        // SAFETY: plain GL calls; the images and QUAD are alive across them.
        unsafe {
            let mut t: GLuint = 0;
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glGenTextures(1, &mut t);
            glBindTexture(target, t);
            match shape {
                Shape::D2 => glTexImage2D(target, 0, internal as GLint, SIDE, SIDE, 0, format, ty, data),
                Shape::Cube => {
                    for face in 0..6 {
                        glTexImage2D(
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                            0,
                            internal as GLint,
                            SIDE,
                            SIDE,
                            0,
                            format,
                            ty,
                            data,
                        );
                    }
                }
                Shape::D2Array => {
                    glTexImage3D(target, 0, internal as GLint, SIDE, SIDE, LAYERS as GLsizei, 0, format, ty, data)
                }
            }
            no_error("upload");
            glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            match cmp {
                Compare::Texture(func) => {
                    glTexParameteri(target, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
                    glTexParameteri(target, GL_TEXTURE_COMPARE_FUNC, func as GLint);
                }
                Compare::Sampler(func) => {
                    let mut s: GLuint = 0;
                    glGenSamplers(1, &mut s);
                    glSamplerParameteri(s, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
                    glSamplerParameteri(s, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
                    glSamplerParameteri(s, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
                    glSamplerParameteri(s, GL_TEXTURE_COMPARE_FUNC, func as GLint);
                    glBindSampler(0, s);
                }
            }
            no_error("sampler state");
            glViewport(0, 0, 64, 64);
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            no_error("draw");
            glFinish();
            glBindSampler(0, 0);
        }
        let (_, last) = wide128_draw_state(p).expect("the draw asked for the per-draw key");
        let stream = with_platform(|p| (p.kicks.len() > kicks0).then(|| p.kicks.last().cloned().unwrap()));
        let stream = writes(&stream.expect("the draw produced a kick"));
        let reg = |r: u32| stream.iter().rev().find(|(x, _)| *x == r).map(|(_, v)| *v);
        let ctrl0 = reg(nte_descriptor_samp_ctrl0(0)).expect("the kick writes slot 0's SAMP_CTRL0");
        let addr = reg(nte_descriptor_addr(0)).expect("the kick writes slot 0's descriptor address");
        let desc = words_at(u64::from(addr), GC_TEXDESC_BYTES / 4);
        let lod0 = desc[texdesc_lod_addr(0) as usize / 4];
        let (layers, type_) = match shape {
            Shape::D2 => (1, GLES_TEXTYPE_2D),
            Shape::Cube => (6, GLES_TEXTYPE_CUBE),
            Shape::D2Array => (LAYERS, GLES_TEXTYPE_2D_ARRAY),
        };
        let layout = owned::layout_of(type_, GLES_TEXFMT_D24S8, SIDE as u32, SIDE as u32, layers as u32, 1)
            .expect("a depth texture is owned");
        assert_eq!(layout.pad_x, owned::SUPER_PAD, "the depth layout is SUPER_TILED");
        let stride = u64::from(layout.level[0].layer_stride);
        /* a 4x4 level is one 4x4 tile, the first 64 bytes of a layer: its
         * words are in the linear order */
        let texels = (0..layers as u64).flat_map(|l| words_at(u64::from(lod0) + l * stride, n)).collect();
        out = Some(Drawn {
            ctrl0,
            config0: desc[GC_TEXDESC_CONFIG0 as usize / 4],
            config1: desc[GC_TEXDESC_CONFIG1 as usize / 4],
            texels,
            key: last[1],
        });
    });
    out.expect("the case ran")
}

const FORMAT_FIELD: u32 = texdesc_format(0x1f);
/// SAMP_CTRL0's compare field: COMPARE_ENABLE and COMPARE_FUNC.
const COMPARE_BITS: u32 = GC_SAMP_COMPARE_ENABLE | samp_compare_func(7);

/// The float route: the fragment stage's key compares unit 0 by `op`, the
/// descriptor names D24X8 over the owned storage, whose level 0 holds the
/// depths as 24-bit words (`F32_WORDS`: -0.5 and 1.5 clamped by the store).
fn compares_in_the_shader(d: &Drawn, op: u8, what: &str) {
    assert_eq!(d.key.compare_of(0), Some(op), "{what}: the key compares unit 0 by op {op}: {:?}", d.key.cmp_mask);
    assert_eq!(d.key.mask, 0, "{what}: no 128-bit plane");
    assert_eq!(d.config1 & texdesc_format_ext(0x3f), 0, "{what}: no FORMAT_EXT");
    assert_eq!(d.config0 & FORMAT_FIELD, texdesc_format(GC_TEX_FORMAT_D24X8), "{what}: D24X8");
    assert_eq!(
        d.config1 & texdesc_halign(0x7),
        texdesc_halign(GC_TEXTURE_HALIGN_SUPER_TILED),
        "{what}: HALIGN SUPER_TILED"
    );
    let want: Vec<u32> = (0..d.texels.len()).map(|i| F32_WORDS[i % 4]).collect();
    assert_eq!(d.texels, want, "{what}: the D24S8 words of the owned storage");
    for (t, w) in F32_TEXELS.iter().zip(F32_WORDS) {
        assert_eq!(owned::z24_of(*t) << 8, w, "z24_of({t})");
    }
}

#[test]
fn a_depth_component32f_texture_compares_in_the_shader_for_every_function() {
    for (op, &func) in FUNCS.iter().enumerate() {
        let d = draw_once(Shape::D2, Depth::F32, Compare::Texture(func));
        compares_in_the_shader(&d, op as u8, &format!("sampler2DShadow, GL 0x{func:04x}"));
    }
}

#[test]
fn cube_and_2d_array_float_depth_compare_in_the_shader() {
    let d = draw_once(Shape::Cube, Depth::F32, Compare::Texture(GL_GEQUAL));
    compares_in_the_shader(&d, 6, "samplerCubeShadow");
    let d = draw_once(Shape::D2Array, Depth::F32, Compare::Texture(GL_LESS));
    compares_in_the_shader(&d, 1, "sampler2DArrayShadow");
    assert_ne!(d.config1 & GC_TEXDESC_TEXTURE_ARRAY, 0, "sampler2DArrayShadow: CONFIG1 TEXTURE_ARRAY");
}

#[test]
fn depth32f_stencil8_and_a_sampler_object_compare_in_the_shader_too() {
    let d = draw_once(Shape::D2, Depth::F32S8, Compare::Texture(GL_LEQUAL));
    compares_in_the_shader(&d, 3, "DEPTH32F_STENCIL8");
    /* the texture's mode is GL_NONE; the sampler object's REF_TO_TEXTURE
     * and GL_GREATER replace it (es3::sampler_compare) */
    let d = draw_once(Shape::D2, Depth::F32, Compare::Sampler(GL_GREATER));
    compares_in_the_shader(&d, 4, "a sampler object's GL_GREATER");
}

/// The fixed-point route is not keyed: a DEPTH_COMPONENT24 texture is
/// sampled from its owned D24S8 storage with the engine's compare bits.
#[test]
fn a_depth_component24_texture_keeps_the_engine_compare() {
    let d = draw_once(Shape::D2, Depth::U24, Compare::Texture(GL_LESS));
    assert!(d.key.is_empty(), "no key for fixed-point depth: {:?}", d.key.cmp_mask);
    assert_eq!(d.config0 & FORMAT_FIELD, texdesc_format(GC_TEX_FORMAT_D24X8), "D24X8");
    assert_eq!(d.ctrl0 & COMPARE_BITS, GC_SAMP_COMPARE_ENABLE | samp_compare_func(2), "LESS in SAMP_CTRL0");
    let want: Vec<u32> = (0..16).map(|i| if i % 2 == 0 { 0 } else { 0xffff_ff00 }).collect();
    assert_eq!(d.texels, want, "the D24S8 words of 0 and 1");
}
