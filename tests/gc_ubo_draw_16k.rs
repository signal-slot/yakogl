// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! Host draws of uniform blocks on the GC7000 build, the block members read
//! in place from the bound buffer (issue #30030, docs/notes/gc-ubo-const-limit.md
//! §9; the PowerVR's twin is tests/pvr_ubo_draw_16k.rs).
//!
//! The compiler reads each block member with `load` from the address in its
//! block's `SHC_VIV_CONST_UBO_ADDR` slot (data `k + 1` for block `k`), at the
//! member's std140 byte. Per draw the back end fills that slot with the
//! bound range itself, or for a range shorter than the block (or none) with
//! a frame-arena copy of the range followed by zeros. The GL core copies no
//! member into the stage's uniform array for such a stage.
//!
//! The draws go through the REAL GL core and GC7000 back end over a stand-in
//! OSAL (as tests/es3_gc_vout64.rs: GPU memory is host memory, every
//! submitted command stream is kept). At each draw the test keeps a copy of
//! every allocation, as the GPU would read it when the draw runs: a buffer
//! written after the draw was recorded must not change what the draw reads.
//! After the frame ends, the constant registers each draw had are read back
//! out of the streams' LOAD_STATE commands, and the draw's vertex (or
//! fragment) program runs in tests/common's interpreter of encoded GC7000
//! instructions over those registers and that memory. The interpreter
//! refuses a `load` outside every allocation. So "the reads resolve to the
//! right bytes" is what the compiled program computes, not an address
//! formula of the test's. The expected values come from the std140 rules,
//! written out in each case.
//!
//! The 16384-byte block is `vec4 a[255]; b[255]; c[255]; d[255]; e[4];`
//! (4096 dwords; reflect.rs `fit_u8` caps an array at 255 elements). Buffer
//! dword k holds 0xA5000000 | k.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ubo_draw_16k
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use core::ffi::{c_char, c_void, CStr};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, Once};

use common::{run_mem, Run};
use yakogl::backend::{self, GlesDraw, GlesUbo, YakoglBackend};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::es3::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::{glFinish, glGetError};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::{decode, isa::Instr, listing};
use yakogl::shaderc::{ShcShader, SHC_VIV_CONST_UBO_ADDR};
use yakogl::vivante::backend::{gc_init, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::{
    GC_OP_DRAW_INSTANCED, GC_OP_LOAD_STATE, GC_OP_STALL, GC_PS_UNIFORM_BASE, GC_SH_HALTI5_UNIFORMS_PS,
    GC_SH_HALTI5_UNIFORMS_VS,
};

/* ---- the stand-in OSAL: host memory, every stream kept ------------------------ */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
    streams: Vec<Vec<u32>>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        /* a fill no test value has, so a read of memory nothing wrote shows */
        let mut mem = vec![0x5A5A_5A5A_5A5A_5A5Au64; size.div_ceil(8)].into_boxed_slice();
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    /* leaked, not dropped: a static of the library may still name the block */
    with_platform(|p| p.allocs.remove(&m.gpu).map(core::mem::forget));
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC {
            return -22;
        }
        let Some((&base, a)) = p.allocs.range(..=k.stream_gpu).next_back() else { return -22 };
        let (at, n) = ((k.stream_gpu - base) as usize, k.stream_bytes as usize);
        if at + n > a.len() * 8 {
            return -22;
        }
        // SAFETY: the stand-in's own allocation, read as u32 words inside its size.
        let words = unsafe { core::slice::from_raw_parts((a.as_ptr() as *const u8).add(at) as *const u32, n / 4) };
        p.streams.push(words.to_vec());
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

/* ---- the wrapper back end: what each draw handed over ------------------------- */

/// One draw as the GC7000 back end took it: its return code, its two
/// records, the ranges handed over for the vertex stage's blocks, and every
/// allocation as it was right after the back end recorded the draw.
struct Drawn {
    rc: i32,
    vs: *const ShcShader,
    fs: *const ShcShader,
    vs_ubos: Vec<GlesUbo>,
    mem: Vec<(u64, Vec<u32>)>,
}
// SAFETY: the records are the linked programs', which the tests never
// delete; the lock serialises every use.
unsafe impl Send for Drawn {}

static DRAWN: Mutex<Vec<Drawn>> = Mutex::new(Vec::new());

unsafe extern "C" fn wrap_draw(d: *const GlesDraw) -> i32 {
    let real = yakogl_backend_vivante.draw.expect("the GC7000 back end draws");
    // SAFETY: the GL core's draw, handed on as it came.
    let rc = unsafe { real(d) };
    // SAFETY: as above; the draw lives for the call.
    let d = unsafe { &*d };
    let mem = with_platform(|p| {
        p.allocs
            .iter()
            .map(|(&gpu, a)| {
                // SAFETY: u64 backing, read as twice as many dwords.
                (gpu, unsafe { core::slice::from_raw_parts(a.as_ptr() as *const u32, a.len() * 2) }.to_vec())
            })
            .collect()
    });
    DRAWN.lock().unwrap().push(Drawn {
        rc,
        vs: d.vs,
        fs: d.fs,
        vs_ubos: d.vs_ubos[..usize::from(d.num_vs_ubos)].to_vec(),
        mem,
    });
    rc
}

/// A copy of the GC7000 table whose `draw` keeps what the draw handed over.
fn table() -> *const YakoglBackend {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        // SAFETY: the table is plain data (pointers, function pointers and
        // integers, no Drop); the copy is a second table of the same entries.
        let mut t: YakoglBackend = unsafe { core::ptr::read(&yakogl_backend_vivante) };
        t.name = c"gc-ubo-draw-16k".as_ptr() as *const c_char;
        t.draw = Some(wrap_draw);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    }) as *const YakoglBackend
}

/* ---- the context ---------------------------------------------------------------- */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The context, after the previous test's frame has finished, with no
/// stream and no draw kept.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = table();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(gc_init(), 0, "gc_init");
            let ctx = context::gl_context_create(64, 48);
            assert!(!ctx.is_null());
            context::gl_context_set_current(ctx);
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    DRAWN.lock().unwrap().clear();
    with_platform(|p| p.streams.clear());
    g
}

/* ---- shaders, buffers, draws ---------------------------------------------------- */

/// The 16384-byte std140 block: 4 * 255 + 4 = 1024 vec4.
const BLOCK_16K: &str =
    "layout(std140) uniform B { vec4 a[255]; vec4 b[255]; vec4 c[255]; vec4 d[255]; vec4 e[4]; };\n";
/// A 256-byte block (16 vec4).
const BLOCK_256: &str = "layout(std140) uniform B { vec4 a[16]; };\n";
/// The run-time indices, default uniforms declared before the block.
const INDICES: &str = "uniform int ia;\nuniform int ie;\n";

/// A vertex stage over `decls` (default uniforms and blocks) that puts the
/// four float expressions `reads` in gl_Position (`p` is 0 at every vertex,
/// so each output is the value read, bit for bit).
fn vs_reads(decls: &str, reads: [&str; 4]) -> String {
    let [x, y, z, w] = reads;
    format!(
        "#version 300 es\nin vec4 p;\nstruct S {{ vec3 a; float b; ivec2 c; }};\n{decls}\
         void main() {{ gl_Position = p + vec4({x}, {y}, {z}, {w}); }}\n"
    )
}

/// The first and last dword of the 16384-byte block at constant indices
/// (x, y), and at the run-time indices `a[ia].x`, `e[ie].w` (z, w).
fn vs_16k() -> String {
    vs_reads(&format!("{INDICES}{BLOCK_16K}"), ["a[0].x", "e[3].w", "a[ia].x", "e[ie].w"])
}
fn fs_16k() -> String {
    format!(
        "#version 300 es\nprecision highp float;\n{INDICES}{BLOCK_16K}out vec4 o;\n\
         void main() {{ o = vec4(a[0].x, e[3].w, a[ia].x, e[ie].w); }}\n"
    )
}

const VS_PLAIN: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS_PLAIN: &str = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";

fn pat(k: usize) -> u32 {
    0xA500_0000 | k as u32
}

/// `n` buffer dwords of the pattern: dword k holds `pat(k)`.
fn pattern(n: usize) -> Vec<u32> {
    (0..n).map(pat).collect()
}

fn f(v: f32) -> u32 {
    v.to_bits()
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = std::ffi::CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        glShaderSource(s, 1, &c.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        let mut info = [0 as c_char; 512];
        glGetShaderInfoLog(s, info.len() as GLsizei, core::ptr::null_mut(), info.as_mut_ptr());
        assert_eq!(ok, 1, "compile failed: {:?}\n{text}", CStr::from_ptr(info.as_ptr()));
        s
    }
}

fn link(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut info = [0 as c_char; 512];
        glGetProgramInfoLog(p, info.len() as GLsizei, core::ptr::null_mut(), info.as_mut_ptr());
        assert_eq!(ok, 1, "link failed: {:?}", CStr::from_ptr(info.as_ptr()));
        glUseProgram(p);
        p
    }
}

/// A uniform buffer holding `words`.
fn buffer(words: &[u32]) -> GLuint {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    // SAFETY: plain GL calls; the bytes outlive the call.
    unsafe {
        let mut ub = 0;
        glGenBuffers(1, &mut ub);
        glBindBuffer(GL_UNIFORM_BUFFER, ub);
        glBufferData(GL_UNIFORM_BUFFER, bytes.len() as GLsizeiptr, bytes.as_ptr() as *const c_void, GL_STATIC_DRAW);
        ub
    }
}

/// Block `name` of `prog` at binding point `binding`.
fn block_binding(prog: GLuint, name: &CStr, binding: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        let idx = glGetUniformBlockIndex(prog, name.as_ptr());
        assert_ne!(idx, GL_INVALID_INDEX, "the program has block {name:?}");
        glUniformBlockBinding(prog, idx, binding);
    }
}

fn set_int(prog: GLuint, name: &CStr, v: GLint) {
    // SAFETY: plain GL calls.
    unsafe { glUniform1i(glGetUniformLocation(prog, name.as_ptr()), v) };
}

/// The device address of buffer `ub`'s storage now.
fn buffer_gpu(ub: GLuint) -> u64 {
    context::current().expect("a current context").buffer_ref(ub).expect("a buffer").mem.gpu
}

/// One triangle with the bound program, `p` = 0 at every vertex, the frame
/// left open; checks the GL error and the back end's return code.
fn draw_triangle(prog: GLuint) {
    static ZERO: [f32; 12] = [0.0; 12];
    // SAFETY: plain GL calls; the array is static.
    let e = unsafe {
        let loc = glGetAttribLocation(prog, c"p".as_ptr());
        assert!(loc >= 0, "the program reads p");
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(loc as GLuint, 4, GL_FLOAT, 0, 0, ZERO.as_ptr() as *const c_void);
        glEnableVertexAttribArray(loc as GLuint);
        while glGetError() != GL_NO_ERROR {}
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let e = glGetError();
        glDisableVertexAttribArray(loc as GLuint);
        e
    };
    assert_eq!(e, GL_NO_ERROR);
    let rc = DRAWN.lock().unwrap().last().expect("the draw reached the back end").rc;
    assert_eq!(rc, 0, "the back end recorded the draw");
}

/* ---- reading a draw back -------------------------------------------------------- */

/// One draw, read back after the frame ended: its records and ranges, the
/// register state the streams had at its DRAW_INSTANCED, and its memory.
struct Seen {
    vs: &'static ShcShader,
    fs: &'static ShcShader,
    vs_ubos: Vec<GlesUbo>,
    regs: BTreeMap<u32, u32>,
    mem: Vec<(u64, Vec<u32>)>,
}

/// Every draw of the test so far, in order. Ends the frame first.
fn seen() -> Vec<Seen> {
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    /* the register state at each DRAW_INSTANCED, over every stream in order:
     * a state written once and not again (the back end leaves an unchanged
     * group out) is still the state */
    let mut states = Vec::new();
    let mut regs = BTreeMap::new();
    for words in with_platform(|p| p.streams.clone()) {
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            match w & 0xf800_0000 {
                GC_OP_LOAD_STATE => {
                    let count = ((w >> 16) & 0x3ff) as usize;
                    let base = (w & 0xffff) * 4;
                    for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                        regs.insert(base + 4 * k as u32, v);
                    }
                    i += 1 + count;
                }
                GC_OP_DRAW_INSTANCED => {
                    states.push(regs.clone());
                    i += 4;
                }
                GC_OP_STALL => i += 2,
                _ => i += 1,
            }
        }
    }
    let drawn = core::mem::take(&mut *DRAWN.lock().unwrap());
    assert_eq!(states.len(), drawn.len(), "one DRAW_INSTANCED for each draw");
    drawn
        .into_iter()
        .zip(states)
        .map(|(d, regs)| Seen {
            // SAFETY: the linked programs' records, which the tests never delete.
            vs: unsafe { &*d.vs },
            fs: unsafe { &*d.fs },
            vs_ubos: d.vs_ubos,
            regs,
            mem: d.mem,
        })
        .collect()
}

impl Seen {
    /// The stage's constant file as the draw programmed it.
    fn file(&self, fragment: bool) -> Vec<[u32; 4]> {
        let (sh, base) = if fragment {
            let vs_vec4 = self.regs.get(&GC_PS_UNIFORM_BASE).copied().expect("PS_UNIFORM_BASE written");
            (self.fs, GC_SH_HALTI5_UNIFORMS_PS + vs_vec4 * 16)
        } else {
            (self.vs, GC_SH_HALTI5_UNIFORMS_VS)
        };
        let n = sh.viv.const_contents().len();
        let mut file = vec![[0u32; 4]; n.div_ceil(4).max(1)];
        for (k, v) in file.iter_mut().flatten().enumerate().take(n) {
            *v = *self.regs.get(&(base + 4 * k as u32)).unwrap_or_else(|| panic!("constant {k} was never written"));
        }
        file
    }

    /// The address the stage's code reads block `k` from: its
    /// `SHC_VIV_CONST_UBO_ADDR` slot with data `k + 1`, as programmed.
    fn block_addr(&self, fragment: bool, k: u32) -> u64 {
        let sh = if fragment { self.fs } else { self.vs };
        let at = (sh.viv.const_contents().iter().zip(sh.viv.const_data()))
            .position(|(c, d)| *c == SHC_VIV_CONST_UBO_ADDR && *d == k + 1)
            .unwrap_or_else(|| panic!("no address slot for block {k}"));
        let file = self.file(fragment);
        u64::from(file[at / 4][at % 4])
    }

    /// The dword at device address `addr` in the draw's memory.
    fn word(&self, addr: u64) -> u32 {
        let (base, w) = self
            .mem
            .iter()
            .rev()
            .find(|(b, w)| addr >= *b && addr < b + 4 * w.len() as u64)
            .unwrap_or_else(|| panic!("0x{addr:x} is in no allocation"));
        w[((addr - base) / 4) as usize]
    }

    /// The stage's program over its constant file and the draw's memory,
    /// with `init` in its registers: the registers it leaves.
    fn run(&self, fragment: bool, init: &[[u32; 4]]) -> Vec<[u32; 4]> {
        let sh = if fragment { self.fs } else { self.vs };
        let code = decoded(sh);
        let mem: Vec<(u32, &[u32])> = self.mem.iter().map(|(b, w)| (*b as u32, w.as_slice())).collect();
        match run_mem(&code, init, &self.file(fragment), &mem) {
            Run::Done { regs, .. } => regs,
            Run::Unsupported(why) => panic!("the program does not run: {why}\n{}", listing_of(&code)),
        }
    }

    /// gl_Position of the vertex program, `p` = 0.
    fn run_vs(&self) -> [u32; 4] {
        let mut init = vec![[0u32; 4]; 128];
        let p = self.vs.viv.in_[..usize::from(self.vs.viv.num_in)]
            .iter()
            .find(|io| io.name().iter().map(|c| *c as u8 as char).collect::<String>() == "p")
            .expect("the vertex record reads p");
        init[usize::from(p.reg)] = [0; 4];
        self.run(false, &init)[usize::from(self.vs.viv.vs_pos_out_reg)]
    }

    /// The fragment program's colour, at a pixel centre.
    fn run_fs(&self) -> [u32; 4] {
        let mut init = vec![[0u32; 4]; 128];
        init[0] = [4.5f32, 4.5, 0.5, 1.0].map(f32::to_bits);
        self.run(true, &init)[usize::from(self.fs.viv.ps_color_out_reg)]
    }
}

fn decoded(sh: &ShcShader) -> Vec<Instr> {
    // SAFETY: the record's code, `usc_dw` dwords, alive while the program is.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    words.chunks(4).map(|c| decode::decode_instr(&c.try_into().unwrap()).expect("decodes")).collect()
}

fn listing_of(code: &[Instr]) -> String {
    let mut t = String::new();
    for (i, ins) in code.iter().enumerate() {
        listing::instr_text(&mut t, i, ins).unwrap();
    }
    t
}

/// The one draw of a test.
fn the_draw() -> Seen {
    let mut s = seen();
    assert_eq!(s.len(), 1, "one draw");
    s.pop().unwrap()
}

/* ---- the 16384-byte block ------------------------------------------------------- */

/// The vertex stage reads dword 0 and dword 4095 of a 16384-byte block by
/// constant and by run-time index: the block's slot is the bound buffer
/// itself, the GL core copied no block word into the stage array, and the
/// program, run over the draw's constants and memory, puts dword 0 and 4095
/// in gl_Position.
#[test]
fn vertex_stage_reads_the_first_and_last_dword_of_a_16384_byte_block() {
    let _g = context();
    let prog = link(&vs_16k(), FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 3);
    draw_triangle(prog);
    let d = the_draw();
    assert_eq!(d.vs_ubos.len(), 1, "one range, the block's");
    assert_eq!(d.block_addr(false, 0), buffer_gpu(ub), "the block's slot is the buffer's storage");
    assert_eq!(d.run_vs(), [pat(0), pat(4095), pat(0), pat(4095)], "a[0].x, e[3].w, a[ia].x, e[ie].w");
}

/// The same block in the fragment stage: its slot in the fragment stage's
/// constant window is the buffer, and the fragment program reads dword 0
/// and 4095.
#[test]
fn fragment_stage_reads_the_first_and_last_dword_of_a_16384_byte_block() {
    let _g = context();
    let prog = link(VS_PLAIN, &fs_16k());
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 3);
    draw_triangle(prog);
    let d = the_draw();
    assert_eq!(d.block_addr(true, 0), buffer_gpu(ub), "the block's slot is the buffer's storage");
    assert_eq!(d.run_fs(), [pat(0), pat(4095), pat(0), pat(4095)]);
}

/// A default uniform array read at a run-time index beside the block: it is
/// read from the draw's copy of the stage array (the slot with data 0),
/// which holds the default rows, and its index reads the block.
#[test]
fn a_default_array_at_a_run_time_index_is_read_from_the_array_copy() {
    let _g = context();
    let vs = vs_reads(
        &format!("{BLOCK_16K}uniform vec4 u[3];\nuniform int ib;\n"),
        ["a[ib].y", "e[3].w", "u[ib - 6].z", "float(ib)"],
    );
    let prog = link(&vs, FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL calls.
    unsafe {
        glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub);
        let u: [f32; 12] = core::array::from_fn(|k| 10.0 + k as f32);
        glUniform4fv(glGetUniformLocation(prog, c"u".as_ptr()), 3, u.as_ptr());
    }
    block_binding(prog, c"B", 0);
    set_int(prog, c"ib", 7);
    draw_triangle(prog);
    let d = the_draw();
    let slots: Vec<u32> = (d.vs.viv.const_contents().iter().zip(d.vs.viv.const_data()))
        .filter(|(c, _)| **c == SHC_VIV_CONST_UBO_ADDR)
        .map(|(_, v)| *v)
        .collect();
    assert!(slots.contains(&0) && slots.contains(&1), "the array copy's slot and the block's: {slots:?}");
    assert_eq!(d.block_addr(false, 0), buffer_gpu(ub));
    /* u[1].z is u's dword 6 */
    assert_eq!(d.run_vs(), [pat(4 * 7 + 1), pat(4095), f(16.0), f(7.0)]);
}

/* ---- issue #30030: the block is read where it is -------------------------------- */

/// Mapbox's line program has a 16384-byte block (`vec4 properties[1024]`).
/// Each of its draws cost 2.4 ms of CPU on the Armadillo-X2: the GL core
/// copied the block word by word from the buffer (non-cacheable there) into
/// the stage array at every draw (`program::copy_block_member`), and the
/// back end copied the array again into the frame arena (`ubo_copy`).
/// Three draws of such a program copy no block word on the CPU: the GL
/// core copies none, and each draw's slot is the buffer itself, not a copy.
#[test]
fn three_draws_of_a_16384_byte_block_copy_no_block_word_on_the_cpu() {
    let _g = context();
    let vs = "#version 300 es\nin vec4 p;\nuniform int i;\n\
              layout(std140) uniform Big { vec4 v[1024]; };\n\
              void main() { gl_Position = p + vec4(v[0].x, v[1023].w, v[i].y, 0.0); }\n";
    let prog = link(vs, FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"Big", 0);
    set_int(prog, c"i", 2);
    let before = block_words_copied();
    for _ in 0..3 {
        draw_triangle(prog);
    }
    assert_eq!(block_words_copied().wrapping_sub(before), 0, "block words the GL core copied in three draws");
    let ds = seen();
    assert_eq!(ds.len(), 3, "three draws");
    for (k, d) in ds.iter().enumerate() {
        assert_eq!(d.block_addr(false, 0), buffer_gpu(ub), "draw {k}: the slot is the buffer, not a copy");
        assert_eq!(d.run_vs(), [pat(0), pat(4095), pat(9), 0], "draw {k}");
    }
}

/// glBufferSubData between two draws of one frame: the first draw still
/// reads the old bytes, the second the new ones. The draw stamps the buffer
/// (`draw_stamp`), so the write finds a pending kick and moves the buffer
/// to new storage (`buffer::writable`); the old storage stays until the
/// frame's kick completes.
#[test]
fn a_buffer_sub_data_between_two_draws_leaves_the_first_draw_its_bytes() {
    let _g = context();
    let prog = link(&vs_16k(), FS_PLAIN);
    let ub = buffer(&pattern(4096));
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 0, ub) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 3);
    draw_triangle(prog);
    let (first, last) = (0x1111_1111u32, 0x2222_2222u32);
    // SAFETY: plain GL calls; the words outlive the calls.
    unsafe {
        glBindBuffer(GL_UNIFORM_BUFFER, ub);
        glBufferSubData(GL_UNIFORM_BUFFER, 0, 4, (&first as *const u32).cast());
        glBufferSubData(GL_UNIFORM_BUFFER, 16380, 4, (&last as *const u32).cast());
    }
    draw_triangle(prog);
    let now = buffer_gpu(ub);
    let ds = seen();
    assert_eq!(ds.len(), 2, "two draws");
    let (b1, b2) = (ds[0].block_addr(false, 0), ds[1].block_addr(false, 0));
    assert_ne!(b1, b2, "the write moved the buffer to new storage");
    assert_eq!(b2, now, "the second draw reads the buffer's new storage");
    assert_eq!(ds[0].run_vs(), [pat(0), pat(4095), pat(0), pat(4095)], "the first draw: the old bytes");
    assert_eq!(ds[1].run_vs(), [first, last, first, last], "the second draw: the new bytes");
}

/* ---- the std140 rules ----------------------------------------------------------- */

/// Reads of one block member: the member's declaration in block B after a
/// `uint mk` (byte 0), four reads, and the byte offsets the std140 rules
/// give for them.
struct Reads {
    name: &'static str,
    decl: &'static str,
    reads: [&'static str; 4],
    bytes: [u32; 4],
}

/// The std140 byte of element [c][r] of a matrix at byte `at`: a column
/// (column_major) or a row (row_major) is 16 bytes, whatever its size.
fn cm(at: u32, c: u32, r: u32) -> u32 {
    at + 16 * c + 4 * r
}
fn rm(at: u32, c: u32, r: u32) -> u32 {
    at + 16 * r + 4 * c
}

/// Draw each case with block B bound to a buffer of the pattern, `i` = 1:
/// the program reads the pattern dword at each std140 byte.
fn run_reads(cases: &[Reads]) {
    for c in cases {
        let _g = context();
        let decls = format!("uniform int i;\nlayout(std140) uniform B {{ uint mk; {} }};\n", c.decl);
        let prog = link(&vs_reads(&decls, c.reads), FS_PLAIN);
        let ub = buffer(&pattern(64));
        // SAFETY: plain GL call.
        unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 1, ub) };
        block_binding(prog, c"B", 1);
        set_int(prog, c"i", 1);
        draw_triangle(prog);
        let d = the_draw();
        assert_eq!(d.block_addr(false, 0), buffer_gpu(ub), "{}: in place", c.name);
        let want = c.bytes.map(|b| pat(b as usize / 4));
        assert_eq!(d.run_vs(), want, "{}: {:?} at bytes {:?}", c.name, c.reads, c.bytes);
    }
}

/// Matrices of both majors, square and not: a row_major matrix's element
/// [c][r] is at row r, column c of the buffer.
#[test]
fn matrices_of_both_majors_read_their_std140_bytes() {
    run_reads(&[
        Reads {
            name: "column_major mat4",
            decl: "layout(column_major) mat4 m;",
            reads: ["m[1][2]", "m[3][0]", "m[0][3]", "m[2][1]"],
            bytes: [cm(16, 1, 2), cm(16, 3, 0), cm(16, 0, 3), cm(16, 2, 1)],
        },
        Reads {
            name: "row_major mat4",
            decl: "layout(row_major) mat4 m;",
            reads: ["m[1][2]", "m[3][0]", "m[0][3]", "m[2][1]"],
            bytes: [rm(16, 1, 2), rm(16, 3, 0), rm(16, 0, 3), rm(16, 2, 1)],
        },
        Reads {
            name: "column_major mat2x3",
            decl: "layout(column_major) mat2x3 m;",
            reads: ["m[1][2]", "m[0][1]", "m[1][0]", "m[0][2]"],
            bytes: [cm(16, 1, 2), cm(16, 0, 1), cm(16, 1, 0), cm(16, 0, 2)],
        },
        Reads {
            name: "row_major mat2x3",
            decl: "layout(row_major) mat2x3 m;",
            reads: ["m[1][2]", "m[0][1]", "m[1][0]", "m[0][2]"],
            bytes: [rm(16, 1, 2), rm(16, 0, 1), rm(16, 1, 0), rm(16, 0, 2)],
        },
        Reads {
            name: "column_major mat3x2",
            decl: "layout(column_major) mat3x2 m;",
            reads: ["m[2][1]", "m[1][0]", "m[0][1]", "m[2][0]"],
            bytes: [cm(16, 2, 1), cm(16, 1, 0), cm(16, 0, 1), cm(16, 2, 0)],
        },
        Reads {
            name: "row_major mat3x2",
            decl: "layout(row_major) mat3x2 m;",
            reads: ["m[2][1]", "m[1][0]", "m[0][1]", "m[2][0]"],
            bytes: [rm(16, 2, 1), rm(16, 1, 0), rm(16, 0, 1), rm(16, 2, 0)],
        },
        Reads {
            name: "column_major mat2",
            decl: "layout(column_major) mat2 m;",
            reads: ["m[1][1]", "m[0][1]", "m[1][0]", "m[0][0]"],
            bytes: [cm(16, 1, 1), cm(16, 0, 1), cm(16, 1, 0), cm(16, 0, 0)],
        },
        Reads {
            name: "row_major mat2",
            decl: "layout(row_major) mat2 m;",
            reads: ["m[1][1]", "m[0][1]", "m[1][0]", "m[0][0]"],
            bytes: [rm(16, 1, 1), rm(16, 0, 1), rm(16, 1, 0), rm(16, 0, 0)],
        },
    ]);
}

/// A whole column of a matrix of each major, read as a vector: a
/// column_major column is one 16-byte chunk; a row_major column has one
/// lane in each row, so each lane comes from its own chunk.
#[test]
fn a_whole_matrix_column_reads_its_std140_bytes() {
    run_reads(&[
        Reads {
            name: "column_major mat4 column",
            decl: "layout(column_major) mat4 m;",
            reads: ["m[2].x", "m[2].y", "m[2].z", "m[2].w"],
            bytes: [cm(16, 2, 0), cm(16, 2, 1), cm(16, 2, 2), cm(16, 2, 3)],
        },
        Reads {
            name: "row_major mat4 column",
            decl: "layout(row_major) mat4 m;",
            reads: ["m[2].x", "m[2].y", "m[2].z", "m[2].w"],
            bytes: [rm(16, 2, 0), rm(16, 2, 1), rm(16, 2, 2), rm(16, 2, 3)],
        },
        Reads {
            name: "row_major mat3 column through a vec3",
            decl: "layout(row_major) mat3 m;",
            reads: ["vec3(m[1]).x", "vec3(m[1]).y", "vec3(m[1]).z", "m[0][0]"],
            bytes: [rm(16, 1, 0), rm(16, 1, 1), rm(16, 1, 2), rm(16, 0, 0)],
        },
    ]);
}

/// Arrays read at a run-time index (`i` = 1): a float array (stride 16), a
/// vec2 array (stride 16, the lanes at the element's start), an array of
/// mat3 of both majors (stride 48) and an array of structs
/// (`S { vec3 a; float b; ivec2 c; }`: a at 0, b at 12, c at 16, stride
/// 32), each next to a constant index.
#[test]
fn arrays_at_a_run_time_index_read_their_std140_bytes() {
    run_reads(&[
        Reads {
            name: "float[5]",
            decl: "float fa[5];",
            reads: ["fa[i]", "fa[4]", "fa[i + 2]", "fa[0]"],
            bytes: [16 + 16, 16 + 64, 16 + 48, 16],
        },
        Reads {
            name: "vec2[3]",
            decl: "vec2 va[3];",
            reads: ["va[i].y", "va[i].x", "va[i + 1].y", "va[0].y"],
            bytes: [16 + 16 + 4, 16 + 16, 16 + 32 + 4, 16 + 4],
        },
        Reads {
            name: "column_major mat3[3]",
            decl: "layout(column_major) mat3 ms[3];",
            reads: ["ms[i][2][1]", "ms[i][0][0]", "ms[2][1][2]", "ms[i][1][0]"],
            bytes: [cm(16 + 48, 2, 1), cm(16 + 48, 0, 0), cm(16 + 96, 1, 2), cm(16 + 48, 1, 0)],
        },
        Reads {
            name: "row_major mat3[3]",
            decl: "layout(row_major) mat3 ms[3];",
            reads: ["ms[i][2][1]", "ms[i][0][0]", "ms[2][1][2]", "ms[i][1][0]"],
            bytes: [rm(16 + 48, 2, 1), rm(16 + 48, 0, 0), rm(16 + 96, 1, 2), rm(16 + 48, 1, 0)],
        },
        Reads {
            name: "S[3]",
            decl: "S s[3];",
            reads: ["s[i].b", "s[i].a.y", "intBitsToFloat(s[i].c.y)", "s[2].a.z"],
            bytes: [16 + 32 + 12, 16 + 32 + 4, 16 + 32 + 20, 16 + 64 + 8],
        },
    ]);
}

/// Bools are any non-zero word in the buffer: 2, 7 and 1 read true, 0
/// false, as a condition, as a float and in a vector compare.
#[test]
fn bools_read_true_for_any_non_zero_word() {
    let _g = context();
    let decls = "layout(std140) uniform B { uint mk; bool b0; bool b1; bvec3 bv; };\n";
    let reads = ["b0 ? 1.0 : 0.5", "float(b1)", "float(bv.x)", "bv == bvec3(true, false, true) ? 1.0 : 0.5"];
    let prog = link(&vs_reads(decls, reads), FS_PLAIN);
    /* b0 at byte 4, b1 at 8, bv at 16 (a bvec3 is 16-aligned) */
    let mut w = pattern(8);
    (w[1], w[2], w[4], w[5], w[6]) = (2, 0, 7, 0, 1);
    let ub = buffer(&w);
    // SAFETY: plain GL call.
    unsafe { glBindBufferBase(GL_UNIFORM_BUFFER, 2, ub) };
    block_binding(prog, c"B", 2);
    draw_triangle(prog);
    let d = the_draw();
    assert_eq!(d.block_addr(false, 0), buffer_gpu(ub));
    assert_eq!(d.run_vs(), [f(1.0), f(0.0), f(1.0), f(1.0)]);
}

/* ---- ranges --------------------------------------------------------------------- */

/// A range at an offset that holds the whole block is read in place: the
/// slot is the buffer's address plus the offset.
#[test]
fn a_whole_block_range_at_an_offset_is_read_in_place() {
    let _g = context();
    let prog = link(&vs_reads(&format!("{INDICES}{BLOCK_256}"), ["a[0].x", "a[15].w", "a[ia].x", "a[ie].w"]), FS_PLAIN);
    let ub = buffer(&pattern(128));
    // SAFETY: plain GL call.
    unsafe { glBindBufferRange(GL_UNIFORM_BUFFER, 0, ub, 256, 256) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ia", 0);
    set_int(prog, c"ie", 15);
    draw_triangle(prog);
    let d = the_draw();
    assert_eq!(d.block_addr(false, 0), buffer_gpu(ub) + 256, "the range itself");
    assert_eq!(d.run_vs(), [pat(64), pat(127), pat(64), pat(127)]);
}

/// A range shorter than the block: the back end reads a copy of the range
/// followed by zeros, so a read past the range reads 0 and never leaves the
/// copy. The copy is the one place a block's bytes are copied at a draw.
#[test]
fn a_short_range_reads_zero_past_its_end() {
    let _g = context();
    let prog = link(&vs_reads(&format!("{INDICES}{BLOCK_256}"), ["a[0].x", "a[3].w", "a[4].x", "a[ie].w"]), FS_PLAIN);
    let ub = buffer(&pattern(128));
    /* 64 bytes from byte 64: a[0..4] of the block's 16 elements */
    // SAFETY: plain GL call.
    unsafe { glBindBufferRange(GL_UNIFORM_BUFFER, 0, ub, 64, 64) };
    block_binding(prog, c"B", 0);
    set_int(prog, c"ie", 15);
    draw_triangle(prog);
    let buf = buffer_gpu(ub);
    let d = the_draw();
    let b = d.block_addr(false, 0);
    assert!(!(buf..buf + 512).contains(&b), "a copy, not the buffer: 0x{b:x}");
    assert_eq!((d.word(b), d.word(b + 60), d.word(b + 64), d.word(b + 252)), (pat(16), pat(31), 0, 0));
    assert_eq!(d.run_vs(), [pat(16), pat(31), 0, 0]);
}

/// A block with no buffer bound to its binding point reads zeros.
#[test]
fn an_unbound_block_reads_zero() {
    let _g = context();
    let prog = link(&vs_reads(&format!("{INDICES}{BLOCK_256}"), ["a[0].x", "a[15].w", "a[ie].y", "1.0"]), FS_PLAIN);
    block_binding(prog, c"B", 7);
    set_int(prog, c"ie", 9);
    draw_triangle(prog);
    let d = the_draw();
    let b = d.block_addr(false, 0);
    assert_eq!((d.word(b), d.word(b + 252)), (0, 0));
    assert_eq!(d.run_vs(), [0, 0, 0, f(1.0)]);
}

/// Two blocks in one stage: each slot is its own buffer, in the order of
/// the stage's block table.
#[test]
fn two_blocks_read_each_from_its_own_buffer() {
    let _g = context();
    let decls = "layout(std140) uniform P { vec4 x[4]; };\nlayout(std140) uniform Q { uint q0; float q1; };\n";
    let prog = link(&vs_reads(decls, ["x[3].z", "q1", "x[0].x", "uintBitsToFloat(q0)"]), FS_PLAIN);
    let up = buffer(&pattern(16));
    /* Q's data size is 16 bytes (a std140 block rounds up to a vec4) */
    let uq = buffer(&[0x0BAD_F00D, 0x0C0F_FEE0, 0, 0]);
    // SAFETY: plain GL calls.
    unsafe {
        glBindBufferBase(GL_UNIFORM_BUFFER, 3, up);
        glBindBufferBase(GL_UNIFORM_BUFFER, 4, uq);
    }
    block_binding(prog, c"P", 3);
    block_binding(prog, c"Q", 4);
    draw_triangle(prog);
    let d = the_draw();
    assert_eq!(d.vs_ubos.len(), 2, "a range for each block");
    let mut got = [d.block_addr(false, 0), d.block_addr(false, 1)];
    got.sort();
    let mut want = [buffer_gpu(up), buffer_gpu(uq)];
    want.sort();
    assert_eq!(got, want, "one slot per block, each its buffer");
    assert_eq!(d.run_vs(), [pat(14), 0x0C0F_FEE0, pat(0), 0x0BAD_F00D]);
}
