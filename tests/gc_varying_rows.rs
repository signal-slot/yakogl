// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GC7000's packed varying rows (issue #30241,
//! docs/notes/gc-varying-packing.md), on a map line program in MapLibre's
//! style: 14 varyings of widths 4,4,1,1,1,1,1,2,4,2,1,2,1,2 (27 components).
//!
//! The program links and draws through the GL and the real Vivante back end
//! over a stand-in OSAL, once with the vertex shader's packing on and once
//! with it off (`select::set_varying_packing`, a host-test switch). The
//! test pins the rows the hardware is told: VS_OUTPUT_COUNT,
//! PA_VS_OUTPUT_COUNT, VS_HALTI5_OUTPUT_COUNT, PA_ATTRIBUTE_ELEMENT_COUNT,
//! PS_INPUT_COUNT and PS_TEMP_REGISTER_CONTROL, and that VS_LOAD_BALANCING is
//! Mesa's word for the rows programmed.
//!
//! Then the interpreter (`tests/common`, which runs the ENCODED
//! instructions) runs both programs on the records the draw was handed: the
//! vertex program for three vertices, and the fragment program with each
//! input row filled from the vertex output register `link()` paired it
//! with, lane by lane (the mean of the three vertices, the last for a flat
//! lane). Every varying component the vertex program writes, and the pixel
//! of a fragment shader per varying that outputs it, is the same bits packed
//! and unpacked.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_varying_rows
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test gc_varying_rows
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online --test gc_varying_rows
//! ```
//!
//! HOST-ONLY: the compiler's and the back end's output, never a board result.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,vivante-imx8mn,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};

use common::{run, Run};
use yakogl::backend::{self, GlesDraw, YakoglBackend};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::{glFinish, glGetError};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribIPointer, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::{viv_lane, viv_rows, ShcShader, ShcVivIo, SHC_VIV_NO_REG};
use yakogl::vivante::backend::{gc_init, yakogl_backend_vivante};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::regs::*;

/* ---- the program ----------------------------------------------------------------- */

/// The stand-in vertex shader: a map line's, in MapLibre's style.
const VS: &str = r#"#version 300 es
precision highp float;
#define scale 0.015873016
layout(location = 0) in highp ivec2 a_pos_normal;
layout(location = 1) in highp uvec4 a_data;
layout(location = 2) in highp vec4 a_color;
layout(location = 3) in highp vec4 a_border;
layout(location = 4) in highp vec4 a_props;
uniform highp mat4 u_matrix;
uniform highp vec2 u_units_to_pixels;
uniform mediump float u_ratio;
uniform highp float u_device_pixel_ratio;
uniform highp vec2 u_dash;
uniform highp float u_tile_units;
out highp vec4 v_line_color;
out highp vec4 v_border_color;
out lowp float v_opacity;
out lowp float v_blur;
out mediump float v_floorwidth;
out mediump float v_border_width;
out lowp float v_emissive_strength;
out highp vec2 v_dash;
out highp vec4 v_width2_dilute;
out mediump vec2 v_normal;
out highp float v_gamma_scale;
out highp vec2 v_tile_pos;
out highp float v_linesofar;
out highp vec2 v_uv;
#ifdef RENDER_LINE_GRADIENT
out highp vec2 v_gradient_uv;
#endif
#ifdef RENDER_LINE_PATTERN
out highp vec4 v_pattern_from;
out highp vec4 v_pattern_to;
out highp float v_pattern_scale;
#endif
#ifdef GLOBE
out highp float v_depth;
#endif
#ifdef ELEVATED
out highp float v_height;
out highp vec3 v_pos_world;
#endif
#ifdef FOG
out highp vec3 v_fog_pos;
#endif
#ifdef SHADOWS
out highp vec4 v_pos_light0;
out highp vec4 v_pos_light1;
out highp float v_depth_shadow;
#endif
void main() {
    float ANTIALIASING = 1.0 / u_device_pixel_ratio / 2.0;
    vec2 a_extrude = vec2(ivec2(a_data.xy) - 128);
    v_linesofar = float((a_data.z >> 2u) + a_data.w * 64u) * 2.0;
    vec2 pos = vec2(a_pos_normal >> 1);
    mediump vec2 normal = vec2(a_pos_normal & 1);
    normal.y = normal.y * 2.0 - 1.0;
    v_normal = normal;
    float gapwidth = a_props.x / 2.0;
    float halfwidth = a_props.y / 2.0;
    float offset = -1.0 * a_props.z;
    float inset = gapwidth + (gapwidth > 0.0 ? ANTIALIASING : 0.0);
    float outset = gapwidth + halfwidth * (gapwidth > 0.0 ? 2.0 : 1.0) + (halfwidth == 0.0 ? 0.0 : ANTIALIASING);
    mediump vec2 dist = outset * a_extrude * scale;
    mediump vec2 offset2 = offset * a_extrude * scale * normal.y;
    vec4 p0 = u_matrix * vec4(pos + offset2 / u_ratio, 0.0, 1.0);
    vec4 p1 = u_matrix * vec4(pos + offset2 / u_ratio + dist / u_ratio, 0.0, 1.0);
    gl_Position = p1;
    float l0 = length(dist);
    float l1 = length((p1.xy - p0.xy) / p1.w * u_units_to_pixels);
    v_gamma_scale = l0 / max(l1, 1e-6);
    v_width2_dilute = vec4(outset, inset, a_props.w, halfwidth);
    v_line_color = a_color;
    v_border_color = a_border;
    v_opacity = a_props.w;
    v_blur = a_props.z * 0.5;
    v_floorwidth = floor(a_props.y);
    v_border_width = a_border.a * 4.0;
    v_emissive_strength = a_color.a * 0.25;
    v_dash = u_dash * a_props.xy;
    v_tile_pos = pos / u_tile_units;
    v_uv = vec2(v_linesofar / 1024.0, normal.y * 0.5 + 0.5);
#ifdef RENDER_LINE_GRADIENT
    v_gradient_uv = v_uv;
#endif
#ifdef RENDER_LINE_PATTERN
    v_pattern_from = a_color; v_pattern_to = a_border; v_pattern_scale = a_props.x;
#endif
#ifdef GLOBE
    v_depth = gl_Position.z / gl_Position.w;
#endif
#ifdef ELEVATED
    v_height = a_props.x; v_pos_world = p0.xyz;
#endif
#ifdef FOG
    v_fog_pos = p1.xyz;
#endif
#ifdef SHADOWS
    v_pos_light0 = p0; v_pos_light1 = p1; v_depth_shadow = p1.z;
#endif
}
"#;

/// The stand-in fragment shader that reads every varying (issue #30237's).
const SUM_FS: &str = r#"#version 300 es
precision highp float;
uniform highp float u_device_pixel_ratio;
uniform highp float u_alpha_discard_threshold;
in highp vec4 v_line_color;
in highp vec4 v_border_color;
in lowp float v_opacity;
in lowp float v_blur;
in mediump float v_floorwidth;
in mediump float v_border_width;
in lowp float v_emissive_strength;
in highp vec2 v_dash;
in highp vec4 v_width2_dilute;
in mediump vec2 v_normal;
in highp float v_gamma_scale;
in highp vec2 v_tile_pos;
in highp float v_linesofar;
in highp vec2 v_uv;
#ifdef RENDER_LINE_GRADIENT
in highp vec2 v_gradient_uv;
#endif
#ifdef RENDER_LINE_PATTERN
in highp vec4 v_pattern_from;
in highp vec4 v_pattern_to;
in highp float v_pattern_scale;
#endif
#ifdef GLOBE
in highp float v_depth;
#endif
#ifdef ELEVATED
in highp float v_height;
in highp vec3 v_pos_world;
#endif
#ifdef FOG
in highp vec3 v_fog_pos;
#endif
#ifdef SHADOWS
in highp vec4 v_pos_light0;
in highp vec4 v_pos_light1;
in highp float v_depth_shadow;
#endif
out highp vec4 o;
void main() {
    highp float s = 0.0;
    s += dot(v_line_color, vec4(1.0));
    s += dot(v_border_color, vec4(1.0));
    s += v_opacity;
    s += v_blur;
    s += v_floorwidth;
    s += v_border_width;
    s += v_emissive_strength;
    s += dot(v_dash, vec2(1.0));
    s += dot(v_width2_dilute, vec4(1.0));
    s += dot(v_normal, vec2(1.0));
    s += v_gamma_scale;
    s += dot(v_tile_pos, vec2(1.0));
    s += v_linesofar;
    s += dot(v_uv, vec2(1.0));
    o = vec4(vec3(fract(s)), 1.0);
}
"#;

/// The varyings, with their widths, in declaration order.
const VARYINGS: [(&str, usize); 14] = [
    ("v_line_color", 4),
    ("v_border_color", 4),
    ("v_opacity", 1),
    ("v_blur", 1),
    ("v_floorwidth", 1),
    ("v_border_width", 1),
    ("v_emissive_strength", 1),
    ("v_dash", 2),
    ("v_width2_dilute", 4),
    ("v_normal", 2),
    ("v_gamma_scale", 1),
    ("v_tile_pos", 2),
    ("v_linesofar", 1),
    ("v_uv", 2),
];

/// A fragment shader that outputs varying `name` alone, padded to a vec4.
fn one_fs(name: &str, width: usize) -> String {
    let ty = if width == 1 { "float".to_string() } else { format!("vec{width}") };
    let pad = [", 0.25, 0.5, 0.75", ", 0.5, 0.75", ", 0.75", ""][width - 1];
    format!(
        "#version 300 es\nprecision highp float;\nin highp {ty} {name};\nout highp vec4 o;\nvoid main() {{\n    o = vec4({name}{pad});\n}}\n"
    )
}

/// The three vertices' attributes, as the bits the vertex shader reads.
fn attribute(name: &str, j: usize) -> [u32; 4] {
    let f = |v: [f32; 4]| v.map(f32::to_bits);
    match name {
        "a_pos_normal" => [[100u32, 201, 0, 0], [3000, 4001, 0, 0], [77, 9000, 0, 0]][j],
        "a_data" => [[120u32, 140, 9, 3], [200, 60, 17, 1], [128, 128, 255, 2]][j],
        "a_color" => f([[0.1, 0.2, 0.3, 0.9], [0.5, 0.6, 0.7, 0.8], [0.9, 0.15, 0.25, 0.35]][j]),
        "a_border" => f([[0.3, 0.1, 0.4, 0.6], [0.2, 0.7, 0.1, 0.5], [0.8, 0.3, 0.6, 0.4]][j]),
        "a_props" => f([[1.5, 3.0, 0.5, 0.25], [2.0, 5.0, 1.0, 0.5], [0.0, 2.5, 0.0, 1.0]][j]),
        _ => panic!("no attribute {name}"),
    }
}

/* ---- the stand-in OSAL: host memory, every stream kept ------------------------------ */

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
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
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

/// `(register, value)` of every LOAD_STATE write and the DRAW_INSTANCED
/// count of one stream.
fn walk(words: &[u32]) -> (Vec<(u32, u32)>, u32) {
    let (mut out, mut draws, mut i) = (Vec::new(), 0, 0usize);
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for (k, &v) in words.iter().skip(i + 1).take(count).enumerate() {
                    out.push((base + 4 * k as u32, v));
                }
                i += 1 + count;
            }
            GC_OP_DRAW_INSTANCED => {
                draws += 1;
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    (out, draws)
}

/* ---- the interpreter, on the records the draw was handed ---------------------------- */

fn io_name(io: &ShcVivIo) -> String {
    io.name().iter().map(|c| *c as u8 as char).collect()
}

/// One stage's code, decoded, and its constant file: the literals, and each
/// uniform dword `k` of the stage's array as `0.75 + k / 8` (any values do:
/// the packed and unpacked programs read the same array).
fn decoded(s: &ShcShader) -> (Vec<Instr>, Vec<[u32; 4]>) {
    // SAFETY: the record's code, `usc_dw` dwords, alive during the draw.
    let words = unsafe { core::slice::from_raw_parts(s.usc, s.usc_dw as usize) };
    let code = words.chunks(4).map(|c| decode::decode_instr(&c.try_into().unwrap()).expect("decodes")).collect();
    let mut consts = vec![[0u32; 4]; 512];
    for (k, (&kind, &data)) in s.viv.const_contents().iter().zip(s.viv.const_data()).enumerate() {
        consts[k / 4][k % 4] = match kind {
            yakogl::shaderc::SHC_VIV_CONST_LITERAL => data,
            yakogl::shaderc::SHC_VIV_CONST_UNIFORM => (0.75 + data as f32 / 8.0).to_bits(),
            _ => 0,
        };
    }
    (code, consts)
}

fn interpret(code: &[Instr], regs: &[[u32; 4]], consts: &[[u32; 4]]) -> Result<Vec<[u32; 4]>, String> {
    match run(code, regs, consts) {
        Run::Done { regs, .. } => Ok(regs),
        Run::Unsupported(why) => Err(format!("the interpreter cannot run it: {why}")),
    }
}

/// What one draw handed the back end, and what the interpreter made of it.
#[derive(Clone, Debug)]
struct Seen {
    rc: i32,
    /// The vertex program's varyings of the three vertices, by name: the
    /// bits of each component, read from its register at its lanes.
    vs_out: Vec<BTreeMap<String, Vec<u32>>>,
    /// The vertex record's varying rows and its VS_LOAD_BALANCING word.
    vs_rows: usize,
    vs_load_balancing: u32,
    /// The fragment record's input rows and temporaries.
    fs_rows: usize,
    fs_temps: u16,
    /// The fragment program's colour register at the centre, as bits.
    pixel: Result<[u32; 4], String>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// The vertex varyings by name, and the pixel.
type Modelled = (Vec<BTreeMap<String, Vec<u32>>>, [u32; 4]);

fn model(vs: &ShcShader, fs: &ShcShader) -> Result<Modelled, String> {
    let (vcode, vconsts) = decoded(vs);
    let mut outs = Vec::new();
    let mut by_reg: Vec<BTreeMap<u8, [u32; 4]>> = Vec::new();
    for j in 0..3 {
        let mut regs = vec![[0u32; 4]; 128];
        for i in vs.viv.inputs() {
            regs[i.reg as usize] = attribute(&io_name(i), j);
        }
        let r = interpret(&vcode, &regs, &vconsts)?;
        let mut named = BTreeMap::new();
        let mut regs_out = BTreeMap::new();
        let outs_list = vs.viv.outputs();
        for (k, o) in outs_list.iter().enumerate() {
            let lane = viv_lane(outs_list, k) as usize;
            let bits = r[o.reg as usize][lane..lane + o.components as usize].to_vec();
            named.insert(io_name(o), bits);
            regs_out.insert(o.reg, r[o.reg as usize]);
        }
        outs.push(named);
        by_reg.push(regs_out);
    }
    /* the fragment program at the centre: r0 is gl_FragCoord, each input
     * row the VS output register link() paired it with, lane by lane */
    let (fcode, fconsts) = decoded(fs);
    let mut regs = vec![[0u32; 4]; 128];
    regs[0] = [4.5f32, 4.5, 0.5, 1.0].map(f32::to_bits);
    let ins = fs.viv.inputs();
    for row in viv_rows(ins) {
        let vr = fs.viv.vs_reg_of_in[row.first];
        if vr == SHC_VIV_NO_REG {
            return Err(format!("fragment row {} has no vertex output", row.reg));
        }
        let at = |j: usize, c: usize| f32::from_bits(by_reg[j].get(&vr).map_or(0, |v| v[c]));
        for k in row.first..row.end {
            let lane = viv_lane(ins, k) as usize;
            let n = ins[k].components as usize;
            for (c, reg) in regs[row.reg as usize].iter_mut().enumerate().skip(lane).take(n) {
                let v = if ins[k].interp == 2 { at(2, c) } else { (at(0, c) + at(1, c) + at(2, c)) / 3.0 };
                *reg = v.to_bits();
            }
        }
    }
    let r = interpret(&fcode, &regs, &fconsts)?;
    Ok((outs, r[fs.viv.ps_color_out_reg as usize]))
}

unsafe extern "C" fn t_draw(d: *const GlesDraw) -> i32 {
    let real = yakogl_backend_vivante.draw.expect("the GC7000 back end draws");
    // SAFETY: the GL core's draw, handed on as it came.
    let rc = unsafe { real(d) };
    // SAFETY: as above; the records live for the call.
    let d = unsafe { &*d };
    if d.index_count == 0 || d.vs.is_null() || d.fs.is_null() {
        return rc;
    }
    // SAFETY: non-null records of the program drawn.
    let (vs, fs) = unsafe { (&*d.vs, &*d.fs) };
    let (vs_out, pixel) = match model(vs, fs) {
        Ok((o, px)) => (o, Ok(px)),
        Err(e) => (Vec::new(), Err(e)),
    };
    SEEN.lock().unwrap().push(Seen {
        rc,
        vs_out,
        vs_rows: viv_rows(vs.viv.outputs()).count(),
        vs_load_balancing: vs.viv.vs_load_balancing,
        fs_rows: viv_rows(fs.viv.inputs()).count(),
        fs_temps: fs.temps,
        pixel,
    });
    rc
}

/// A copy of the Vivante table whose `draw` runs the interpreter as well.
fn table() -> *const YakoglBackend {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        // SAFETY: the table is plain data (pointers, function pointers and
        // integers, no Drop); the copy is a second table of the same entries.
        let mut t: YakoglBackend = unsafe { core::ptr::read(&yakogl_backend_vivante) };
        t.draw = Some(t_draw);
        Box::leak(Box::new(t)) as *const YakoglBackend as usize
    }) as *const YakoglBackend
}

/* ---- the GL ------------------------------------------------------------------------- */

/// One context for the whole file; the tests take turns on it and on the
/// compiler (one arena, not reentrant).
static COMPILING: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn context() -> MutexGuard<'static, ()> {
    let g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: the tables are statics or leaked; the lock above serialises the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = table();
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(gc_init(), 0, "gc_init");
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    SEEN.lock().unwrap().clear();
    with_platform(|p| p.streams.clear());
    g
}

fn text_of(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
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
        if ok != 1 {
            let mut log = [0 as c_char; 1024];
            glGetShaderInfoLog(s, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr());
            panic!("did not compile: {}\n{text:?}", text_of(&log));
        }
        s
    }
}

/// The program of `fs` and the stand-in vertex shader, compiled afresh with
/// the vertex shader's packing `packed`; panics with the info log when it
/// does not link.
fn program(fs: &str, packed: bool) -> GLuint {
    yakogl::shaderc::online::backend::forget_compiled();
    let was = yakogl::shaderc::online::select::set_varying_packing(packed);
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        p
    };
    yakogl::shaderc::online::select::set_varying_packing(was);
    let mut ok: GLint = 0;
    // SAFETY: plain GL call with a real output.
    unsafe { glGetProgramiv(p, GL_LINK_STATUS, &mut ok) };
    if ok != 1 {
        let mut log = [0 as c_char; 1024];
        // SAFETY: as above.
        unsafe { glGetProgramInfoLog(p, log.len() as GLsizei, core::ptr::null_mut(), log.as_mut_ptr()) };
        panic!("does not link (packed {packed}): {}", text_of(&log));
    }
    p
}

static POS_NORMAL: [i32; 6] = [100, 201, 3000, 4001, 77, 9000];
static DATA: [u32; 12] = [120, 140, 9, 3, 200, 60, 17, 1, 128, 128, 255, 2];
static FLOATS: [f32; 12] = [0.1, 0.2, 0.3, 0.9, 0.5, 0.6, 0.7, 0.8, 0.9, 0.15, 0.25, 0.35];

/// The words of the last value each register of `regs` was given.
type Words = BTreeMap<u32, u32>;

/// Draws a triangle with `p` and deletes it; gives what the back end saw
/// and the last value of every register the streams wrote.
fn draw(p: GLuint) -> (Seen, Words) {
    // SAFETY: the arrays are statics and outlive the draw.
    unsafe {
        glUseProgram(p);
        yakogl::gl::buffer::glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribIPointer(0, 2, GL_INT, 0, POS_NORMAL.as_ptr() as *const c_void);
        glVertexAttribIPointer(1, 4, GL_UNSIGNED_INT, 0, DATA.as_ptr() as *const c_void);
        for l in 2..5 {
            glVertexAttribPointer(l, 4, GL_FLOAT, 0, 0, FLOATS.as_ptr() as *const c_void);
        }
        for l in 0..5 {
            glEnableVertexAttribArray(l);
        }
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "the draw");
        glUseProgram(0);
        glDeleteProgram(p);
    }
    let mut seen = SEEN.lock().unwrap();
    assert_eq!(seen.len(), 1, "the back end saw one draw");
    let s = seen.pop().unwrap();
    let words = with_platform(|pl| {
        let mut words = Words::new();
        for st in core::mem::take(&mut pl.streams) {
            words.extend(walk(&st).0);
        }
        words
    });
    assert_eq!(s.rc, 0, "the back end refused the draw");
    (s, words)
}

/// Mesa's VS_LOAD_BALANCING for `num_out` varying rows on this part
/// (etnaviv_compiler_nir.c, transcribed in online/abi.rs).
fn load_balancing(num_out: u32) -> u32 {
    let half_out = num_out / 2 + 1;
    let b = (20480 / (1024 - 2 * half_out * 16)).div_ceil(10);
    let a = (b + 256 / (2 * half_out)) / 2;
    a.min(255) | (b.min(255) << 8) | (0x3f << 16) | (0x0f << 24)
}

/* ---- the tests ---------------------------------------------------------------------- */

/// The fragment shader that reads all fourteen: seven rows in every count
/// the hardware is told, and nine fragment temporaries; fourteen rows and
/// sixteen without packing. A row whose default compile lowers the
/// program's `dp3`/`dp4`s in a spare register (`ChipProfile::dp_mul_mad`, no
/// row today) has one more.
#[test]
fn the_line_program_moves_seven_rows_not_fourteen() {
    let _g = context();
    let spare = u32::from(yakogl::vivante::profile::ACTIVE.dp_mul_mad);
    for (packed, rows, fs_temps) in [(true, 7u32, 9 + spare), (false, 14, 16 + spare)] {
        let (seen, w) = draw(program(SUM_FS, packed));
        let what = if packed { "packed" } else { "unpacked" };
        assert_eq!(seen.vs_rows as u32, rows, "{what}: the vertex shader's varying rows");
        assert_eq!(seen.fs_rows as u32, rows, "{what}: the fragment shader's input rows");
        assert_eq!(seen.fs_temps as u32, fs_temps, "{what}: the fragment shader's temporaries");
        /* position and the rows, in every count the hardware reads */
        assert_eq!(w[&GC_VS_OUTPUT_COUNT], rows + 1, "{what}: VS_OUTPUT_COUNT");
        assert_eq!(w[&GC_PA_VS_OUTPUT_COUNT], rows + 1, "{what}: PA_VS_OUTPUT_COUNT");
        /* the vertex-window words (src/vivante/shader.rs vs_window_words):
         * NXP's on the i.MX 8M Nano; field C a quarter of Mesa's 0x110 / count
         * on the i.MX8MP, Mesa's on the STM32MP257F */
        let (output_count, unk008a0) = if cfg!(feature = "vivante-imx8mn") {
            if packed {
                (0x4008, 0x0050_8005)
            } else {
                (0x780f, 0x0030_8005)
            }
        } else {
            let c = if cfg!(feature = "vivante-st") { 0x110 } else { 0x44 };
            ((rows + 1) | ((rows + 1) * 0x10) << 8, 0x0001_000e | (c / (rows + 1)) << 20)
        };
        assert_eq!(w[&GC_VS_HALTI5_OUTPUT_COUNT], output_count, "{what}: VS_HALTI5_OUTPUT_COUNT");
        assert_eq!(w[&GC_VS_HALTI5_UNK008A0], unk008a0, "{what}: VS_HALTI5_UNK008A0");
        assert_eq!(w[&GC_PA_ATTRIBUTE_ELEMENT_COUNT] >> 8 & 0xff, rows, "{what}: PA_ATTRIBUTE_ELEMENT_COUNT");
        assert_eq!(w[&GC_PS_INPUT_COUNT] & 0x1f, rows + 1, "{what}: PS_INPUT_COUNT");
        assert_eq!(w[&GC_PS_TEMP_REGISTER_CONTROL] & 0x3f, fs_temps, "{what}: PS_TEMP_REGISTER_CONTROL");
        /* 27 components either way, rounded up to even */
        assert_eq!(w[&GC_GL_VARYING_TOTAL_COMPONENTS], 28, "{what}: GL_VARYING_TOTAL_COMPONENTS");
        /* the word is Mesa's for the rows the hardware is told */
        assert_eq!(seen.vs_load_balancing, load_balancing(rows), "{what}: the record's VS_LOAD_BALANCING");
        assert_eq!(w[&GC_VS_LOAD_BALANCING], load_balancing(rows), "{what}: VS_LOAD_BALANCING");
    }
}

/// Packed and unpacked draw the same bits: every component of every varying
/// the vertex program writes, the sum, and each varying read alone.
#[test]
fn packed_rows_draw_what_unpacked_rows_draw_bit_for_bit() {
    let _g = context();
    let mut fragment_shaders = vec![("the sum".to_string(), SUM_FS.to_string())];
    for (name, width) in VARYINGS {
        fragment_shaders.push((name.to_string(), one_fs(name, width)));
    }
    for (what, fs) in &fragment_shaders {
        let (packed, _) = draw(program(fs, true));
        let (unpacked, _) = draw(program(fs, false));
        assert_eq!(packed.vs_out.len(), 3, "{what}: {:?}", packed.pixel);
        for (name, width) in VARYINGS {
            for j in 0..3 {
                let (a, b) = (&packed.vs_out[j][name], &unpacked.vs_out[j][name]);
                assert_eq!(a.len(), width, "{what}: {name} at vertex {j}");
                assert_eq!(a, b, "{what}: {name} at vertex {j}, packed against unpacked");
            }
        }
        let (a, b) = (packed.pixel.clone().unwrap(), unpacked.pixel.clone().unwrap());
        assert_eq!(a, b, "{what}: the pixel, packed against unpacked");
    }
}
